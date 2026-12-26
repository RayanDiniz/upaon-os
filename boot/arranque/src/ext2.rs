//! Leitura (só leitura) do ext2 do disco de dados (`upaon-dados`), para
//! achar as gerações e o núcleo de cada uma. Escrever no disco fica com o
//! sistema; o gerenciador de boot só lê.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use uefi::Handle;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams, ScopedProtocol};
use uefi::proto::media::block::BlockIO;
use uefi::proto::media::disk::DiskIo;

const ROTULO: &str = "upaon-dados";

pub struct Disco {
    io: ScopedProtocol<DiskIo>,
    midia: u32,
    bloco: u64,
    inodes_por_grupo: u64,
    tamanho_inode: u64,
    descritores: u64,
}

fn u16_em(d: &[u8], em: usize) -> u16 {
    u16::from_le_bytes([d[em], d[em + 1]])
}
fn u32_em(d: &[u8], em: usize) -> u32 {
    u32::from_le_bytes(d[em..em + 4].try_into().unwrap())
}

fn abrir<P: uefi::proto::ProtocolPointer + ?Sized>(h: Handle) -> Option<ScopedProtocol<P>> {
    // SEGURANÇA: só lemos pelo protocolo; outros donos (os drivers do UEFI)
    // continuam com ele.
    unsafe {
        boot::open_protocol::<P>(
            OpenProtocolParams {
                handle: h,
                agent: boot::image_handle(),
                controller: None,
            },
            OpenProtocolAttributes::GetProtocol,
        )
    }
    .ok()
}

impl Disco {
    /// Procura o disco ext2 com o rótulo `upaon-dados`.
    pub fn achar() -> Option<Disco> {
        for h in boot::find_handles::<DiskIo>().ok()? {
            let Some(bloco) = abrir::<BlockIO>(h) else {
                continue;
            };
            let midia = bloco.media().media_id();
            let Some(io) = abrir::<DiskIo>(h) else {
                continue;
            };
            let mut sb = [0u8; 1024];
            if io.read_disk(midia, 1024, &mut sb).is_err() || u16_em(&sb, 56) != 0xEF53 {
                continue;
            }
            let nome = &sb[120..136];
            let fim = nome.iter().position(|b| *b == 0).unwrap_or(16);
            if &nome[..fim] != ROTULO.as_bytes() {
                continue;
            }
            let bloco_bytes = 1024u64 << u32_em(&sb, 24);
            let tamanho_inode = if u32_em(&sb, 76) >= 1 {
                u16_em(&sb, 88) as u64
            } else {
                128
            };
            let primeiro = u32_em(&sb, 20) as u64;
            return Some(Disco {
                io,
                midia,
                bloco: bloco_bytes,
                inodes_por_grupo: u32_em(&sb, 40) as u64,
                tamanho_inode,
                descritores: (primeiro + 1) * bloco_bytes,
            });
        }
        None
    }

    fn ler(&self, em: u64, destino: &mut [u8]) -> Option<()> {
        self.io.read_disk(self.midia, em, destino).ok()
    }

    fn ler_bloco(&self, numero: u64) -> Option<Vec<u8>> {
        let mut d = vec![0u8; self.bloco as usize];
        if numero != 0 {
            self.ler(numero * self.bloco, &mut d)?;
        }
        Some(d)
    }

    /// O inode `n`: (modo, tamanho, os 15 ponteiros de blocos).
    fn inode(&self, n: u32) -> Option<(u16, u64, [u32; 15])> {
        let indice = (n - 1) as u64;
        let grupo = indice / self.inodes_por_grupo;
        let mut desc = [0u8; 32];
        self.ler(self.descritores + grupo * 32, &mut desc)?;
        let tabela = u32_em(&desc, 8) as u64;
        let mut i = vec![0u8; self.tamanho_inode as usize];
        self.ler(
            tabela * self.bloco + (indice % self.inodes_por_grupo) * self.tamanho_inode,
            &mut i,
        )?;
        let mut blocos = [0u32; 15];
        for (k, b) in blocos.iter_mut().enumerate() {
            *b = u32_em(&i, 40 + 4 * k);
        }
        Some((u16_em(&i, 0), u32_em(&i, 4) as u64, blocos))
    }

    /// Os blocos de dados de um arquivo, em ordem.
    fn blocos(&self, ponteiros: &[u32; 15], quantos: u64) -> Option<Vec<u64>> {
        let mut lista: Vec<u64> = ponteiros[..12].iter().map(|b| *b as u64).collect();
        let por_bloco = self.bloco / 4;
        let indireto = |b: u32, lista: &mut Vec<u64>| -> Option<()> {
            let d = self.ler_bloco(b as u64)?;
            lista.extend((0..por_bloco as usize).map(|k| u32_em(&d, 4 * k) as u64));
            Some(())
        };
        if quantos > 12 {
            indireto(ponteiros[12], &mut lista)?;
        }
        if quantos > 12 + por_bloco {
            let d = self.ler_bloco(ponteiros[13] as u64)?;
            for k in 0..por_bloco as usize {
                if lista.len() as u64 >= quantos {
                    break;
                }
                indireto(u32_em(&d, 4 * k), &mut lista)?;
            }
        }
        lista.truncate(quantos as usize);
        Some(lista)
    }

    fn conteudo(&self, n: u32) -> Option<Vec<u8>> {
        let (_, tamanho, ponteiros) = self.inode(n)?;
        let quantos = tamanho.div_ceil(self.bloco);
        let mut dados = Vec::with_capacity(tamanho as usize);
        for b in self.blocos(&ponteiros, quantos)? {
            dados.extend_from_slice(&self.ler_bloco(b)?);
        }
        dados.truncate(tamanho as usize);
        Some(dados)
    }

    /// As entradas de uma pasta: (nome, inode).
    fn pasta(&self, n: u32) -> Option<Vec<(String, u32)>> {
        let d = self.conteudo(n)?;
        let mut entradas = Vec::new();
        let mut em = 0;
        while em + 8 <= d.len() {
            let inode = u32_em(&d, em);
            let tamanho = u16_em(&d, em + 4) as usize;
            let nome_tam = d[em + 6] as usize;
            if tamanho < 8 {
                break;
            }
            if inode != 0 && em + 8 + nome_tam <= d.len() {
                let nome = String::from_utf8_lossy(&d[em + 8..em + 8 + nome_tam]).into_owned();
                entradas.push((nome, inode));
            }
            em += tamanho;
        }
        Some(entradas)
    }

    fn achar_inode(&self, caminho: &str) -> Option<u32> {
        let mut atual = 2;
        for parte in caminho.split('/').filter(|p| !p.is_empty()) {
            atual = self
                .pasta(atual)?
                .into_iter()
                .find(|(nome, _)| nome == parte)?
                .1;
        }
        Some(atual)
    }

    /// O conteúdo do arquivo em `caminho` (a partir da raiz do disco).
    pub fn ler_arquivo(&self, caminho: &str) -> Option<Vec<u8>> {
        let n = self.achar_inode(caminho)?;
        let (modo, _, _) = self.inode(n)?;
        if modo & 0xF000 != 0x8000 {
            return None;
        }
        self.conteudo(n)
    }

    /// Os nomes numa pasta.
    pub fn listar(&self, caminho: &str) -> Option<Vec<String>> {
        let n = self.achar_inode(caminho)?;
        Some(
            self.pasta(n)?
                .into_iter()
                .map(|(nome, _)| nome)
                .filter(|n| n != "." && n != "..")
                .collect(),
        )
    }
}
