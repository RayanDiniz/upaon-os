//! `ext2`: o sistema de arquivos dos discos do Upaon (seção 2.2). Lê e
//! escreve arquivos e pastas, com blocos diretos, indiretos e duplamente
//! indiretos (arquivos de até uns 4 GiB com blocos de 4 KiB).
//!
//! Cada operação vai direto ao disco, sem cache: é simples e o que está
//! gravado no disco está sempre certo. Especificação:
//! <https://www.nongnu.org/ext2-doc/ext2.html>
//!
//! O Upaon monta o disco só para leitura se ele usa recursos que o Upaon
//! não sabe escrever, e recusa os que nem sabe ler (como os do ext3/ext4).

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use upaon_abi::{erro, tipo};

use super::caminho::partes;
use crate::hal::armazenamento::{Disco, TAMANHO_SETOR};
use crate::trava::Trava;

const MAGICO: u16 = 0xef53;
const INODE_RAIZ: u32 = 2;

/// Recursos "incompatíveis" que o Upaon entende: entradas com o tipo.
const INCOMPAT_TIPO_NAS_ENTRADAS: u32 = 0x2;
/// Recursos "compatíveis só para leitura" que o Upaon sabe manter:
/// superblocos de reserva espalhados e arquivos grandes.
const RO_COMPAT_CONHECIDOS: u32 = 0x1 | 0x2;

/// 1 de janeiro de 2025, em segundos desde 1970.
const HORA_DE_APAGAR: u32 = 1_735_689_600;

const MODO_PASTA: u16 = 0x4000;
const MODO_ARQUIVO: u16 = 0x8000;
const MODO_TIPO: u16 = 0xf000;
/// Pasta com índice em árvore (dir_index): o Upaon tira a marca ao mudar a
/// pasta, porque não mantém o índice.
const MARCA_INDICE: u32 = 0x1000;

/// Por que um disco não monta.
#[derive(Debug)]
pub enum ErroMontar {
    NaoE,
    Recursos(u32),
    Disco,
}

impl core::fmt::Display for ErroMontar {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ErroMontar::NaoE => write!(f, "o disco não tem um ext2"),
            ErroMontar::Recursos(r) => {
                write!(f, "o ext2 usa recursos que o Upaon não lê (0x{r:x})")
            }
            ErroMontar::Disco => write!(f, "erro ao ler o disco"),
        }
    }
}

fn u16_de(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_de(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn u16_em(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}
fn u32_em(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

/// O nome do volume de um disco, se ele tiver um ext2.
pub fn rotulo(disco: &dyn Disco) -> Option<String> {
    let mut sb = [0u8; 1024];
    disco.ler(2, &mut sb).ok()?;
    (u16_de(&sb, 56) == MAGICO).then(|| {
        let nome = &sb[120..136];
        let fim = nome.iter().position(|&b| b == 0).unwrap_or(16);
        String::from_utf8_lossy(&nome[..fim]).into_owned()
    })
}

struct Grupo {
    mapa_blocos: u32,
    mapa_inodes: u32,
    tabela: u32,
    livres_blocos: u16,
    livres_inodes: u16,
    pastas: u16,
}

/// Um inode lido do disco (os primeiros 128 bytes).
#[derive(Clone)]
struct Inode {
    numero: u32,
    bytes: [u8; 128],
}

impl Inode {
    fn modo(&self) -> u16 {
        u16_de(&self.bytes, 0)
    }
    fn e_pasta(&self) -> bool {
        self.modo() & MODO_TIPO == MODO_PASTA
    }
    /// O dono: 16 bits no começo e 16 no fim do inode (campo do Linux).
    fn dono(&self) -> u32 {
        u16_de(&self.bytes, 2) as u32 | (u16_de(&self.bytes, 120) as u32) << 16
    }
    fn grupo(&self) -> u32 {
        u16_de(&self.bytes, 24) as u32 | (u16_de(&self.bytes, 122) as u32) << 16
    }
    fn definir_dono(&mut self, permissoes: u32, dono: u32, grupo: u32) {
        let tipo = self.modo() & MODO_TIPO;
        u16_em(&mut self.bytes, 0, tipo | (permissoes & 0o7777) as u16);
        u16_em(&mut self.bytes, 2, dono as u16);
        u16_em(&mut self.bytes, 120, (dono >> 16) as u16);
        u16_em(&mut self.bytes, 24, grupo as u16);
        u16_em(&mut self.bytes, 122, (grupo >> 16) as u16);
    }
    fn tamanho(&self) -> u64 {
        let alto = if self.e_pasta() {
            0
        } else {
            u32_de(&self.bytes, 108) as u64
        };
        alto << 32 | u32_de(&self.bytes, 4) as u64
    }
    fn definir_tamanho(&mut self, tamanho: u64) {
        u32_em(&mut self.bytes, 4, tamanho as u32);
        if !self.e_pasta() {
            u32_em(&mut self.bytes, 108, (tamanho >> 32) as u32);
        }
    }
    fn ligacoes(&self) -> u16 {
        u16_de(&self.bytes, 26)
    }
    fn definir_ligacoes(&mut self, n: u16) {
        u16_em(&mut self.bytes, 26, n);
    }
    fn setores(&self) -> u32 {
        u32_de(&self.bytes, 28)
    }
    fn definir_setores(&mut self, n: u32) {
        u32_em(&mut self.bytes, 28, n);
    }
    fn marcas(&self) -> u32 {
        u32_de(&self.bytes, 32)
    }
    fn bloco(&self, i: usize) -> u32 {
        u32_de(&self.bytes, 40 + 4 * i)
    }
    fn definir_bloco(&mut self, i: usize, b: u32) {
        u32_em(&mut self.bytes, 40 + 4 * i, b);
    }
    fn tipo(&self) -> u8 {
        if self.e_pasta() {
            tipo::PASTA
        } else {
            tipo::ARQUIVO
        }
    }
}

struct Estado {
    disco: Arc<dyn Disco>,
    so_leitura: bool,
    bloco: usize,
    blocos: u32,
    primeiro_bloco: u32,
    blocos_por_grupo: u32,
    inodes_por_grupo: u32,
    tamanho_inode: usize,
    tipo_nas_entradas: bool,
    grupos: Vec<Grupo>,
    superbloco: [u8; 1024],
}

pub struct Ext2 {
    estado: Trava<Estado>,
    pub rotulo: String,
    pub so_leitura: bool,
}

type R<T> = Result<T, isize>;

impl Ext2 {
    /// Lê o superbloco e os grupos.
    pub fn montar(disco: Arc<dyn Disco>) -> Result<Arc<Ext2>, ErroMontar> {
        let mut sb = [0u8; 1024];
        disco.ler(2, &mut sb).map_err(|_| ErroMontar::Disco)?;
        if u16_de(&sb, 56) != MAGICO {
            return Err(ErroMontar::NaoE);
        }
        let revisao = u32_de(&sb, 76);
        let (incompat, ro_compat, tamanho_inode) = if revisao >= 1 {
            (u32_de(&sb, 96), u32_de(&sb, 100), u16_de(&sb, 88) as usize)
        } else {
            (0, 0, 128)
        };
        if incompat & !INCOMPAT_TIPO_NAS_ENTRADAS != 0 {
            return Err(ErroMontar::Recursos(incompat & !INCOMPAT_TIPO_NAS_ENTRADAS));
        }
        let bloco = 1024usize << u32_de(&sb, 24);
        if !(1024..=65536).contains(&bloco) || tamanho_inode < 128 {
            return Err(ErroMontar::NaoE);
        }
        let blocos = u32_de(&sb, 4);
        let primeiro_bloco = u32_de(&sb, 20);
        let blocos_por_grupo = u32_de(&sb, 32);
        let inodes_por_grupo = u32_de(&sb, 40);
        if blocos_por_grupo == 0 || inodes_por_grupo == 0 {
            return Err(ErroMontar::NaoE);
        }
        let quantos = (blocos - primeiro_bloco).div_ceil(blocos_por_grupo) as usize;
        let so_leitura = disco.so_leitura() || ro_compat & !RO_COMPAT_CONHECIDOS != 0;
        let mut estado = Estado {
            disco,
            so_leitura,
            bloco,
            blocos,
            primeiro_bloco,
            blocos_por_grupo,
            inodes_por_grupo,
            tamanho_inode,
            tipo_nas_entradas: incompat & INCOMPAT_TIPO_NAS_ENTRADAS != 0,
            grupos: Vec::with_capacity(quantos),
            superbloco: sb,
        };
        let tabela = estado
            .ler_bytes((primeiro_bloco as u64 + 1) * bloco as u64, quantos * 32)
            .map_err(|_| ErroMontar::Disco)?;
        for g in tabela.chunks(32) {
            estado.grupos.push(Grupo {
                mapa_blocos: u32_de(g, 0),
                mapa_inodes: u32_de(g, 4),
                tabela: u32_de(g, 8),
                livres_blocos: u16_de(g, 12),
                livres_inodes: u16_de(g, 14),
                pastas: u16_de(g, 16),
            });
        }
        let nome = &sb[120..136];
        let fim = nome.iter().position(|&b| b == 0).unwrap_or(16);
        Ok(Arc::new(Ext2 {
            rotulo: String::from_utf8_lossy(&nome[..fim]).into_owned(),
            so_leitura,
            estado: Trava::new(estado),
        }))
    }

    /// Tipo, tamanho e número do inode de um caminho relativo ao disco.
    pub fn info(&self, relativo: &str) -> R<(u8, u64, u32)> {
        let mut e = self.estado.pegar();
        let inode = e.resolver(relativo)?;
        Ok((inode.tipo(), inode.tamanho(), inode.numero))
    }

    /// Permissões, dono e grupo de um caminho relativo ao disco.
    pub fn dono(&self, relativo: &str) -> R<(u32, u32, u32)> {
        let mut e = self.estado.pegar();
        let inode = e.resolver(relativo)?;
        Ok((inode.modo() as u32 & 0o7777, inode.dono(), inode.grupo()))
    }

    /// Muda as permissões, o dono e o grupo.
    pub fn mudar_dono(&self, relativo: &str, permissoes: u32, dono: u32, grupo: u32) -> R<()> {
        let mut e = self.estado.pegar();
        e.conferir_escrita()?;
        let mut inode = e.resolver(relativo)?;
        inode.definir_dono(permissoes, dono, grupo);
        e.escrever_inode(&inode)
    }

    pub fn listar(&self, relativo: &str) -> R<Vec<(u8, String)>> {
        let mut e = self.estado.pegar();
        let pasta = e.resolver(relativo)?;
        if !pasta.e_pasta() {
            return Err(erro::NAO_E_PASTA);
        }
        let mut lista = Vec::new();
        for (numero, nome, _) in e.entradas(&pasta)? {
            if nome == "." || nome == ".." {
                continue;
            }
            let t = e.ler_inode(numero)?.tipo();
            lista.push((t, nome));
        }
        lista.sort_by(|a, b| a.1.cmp(&b.1));
        Ok(lista)
    }

    /// Abre um arquivo e devolve o número do inode; cria ou apaga o
    /// conteúdo se pedido.
    pub fn abrir(&self, relativo: &str, criar: bool, truncar: bool) -> R<u32> {
        let mut e = self.estado.pegar();
        let mut inode = match e.resolver(relativo) {
            Ok(i) => i,
            Err(erro::NAO_ENCONTRADO) if criar => {
                e.conferir_escrita()?;
                e.criar(relativo, false)?
            }
            Err(x) => return Err(x),
        };
        if inode.e_pasta() {
            return Err(erro::E_PASTA);
        }
        if truncar && inode.tamanho() > 0 {
            e.conferir_escrita()?;
            e.liberar_blocos(&mut inode)?;
            inode.definir_tamanho(0);
            e.escrever_inode(&inode)?;
        }
        Ok(inode.numero)
    }

    pub fn tamanho(&self, inode: u32) -> R<u64> {
        Ok(self.estado.pegar().ler_inode(inode)?.tamanho())
    }

    pub fn ler(&self, inode: u32, posicao: u64, destino: &mut [u8]) -> R<usize> {
        let mut e = self.estado.pegar();
        let inode = e.ler_inode(inode)?;
        e.ler_arquivo(&inode, posicao, destino)
    }

    pub fn escrever(&self, inode: u32, posicao: u64, origem: &[u8]) -> R<usize> {
        let mut e = self.estado.pegar();
        e.conferir_escrita()?;
        let mut inode = e.ler_inode(inode)?;
        e.escrever_arquivo(&mut inode, posicao, origem)
    }

    pub fn criar_pasta(&self, relativo: &str) -> R<()> {
        let mut e = self.estado.pegar();
        e.conferir_escrita()?;
        if e.resolver(relativo).is_ok() {
            return Err(erro::JA_EXISTE);
        }
        e.criar(relativo, true).map(|_| ())
    }

    pub fn remover(&self, relativo: &str) -> R<()> {
        let mut e = self.estado.pegar();
        e.conferir_escrita()?;
        e.remover(relativo)
    }

    /// Cria `para` como outro nome do arquivo `de` (uma ligação).
    pub fn ligar(&self, de: &str, para: &str) -> R<()> {
        let mut e = self.estado.pegar();
        e.conferir_escrita()?;
        e.ligar(de, para)
    }

    pub fn renomear(&self, de: &str, para: &str) -> R<()> {
        let mut e = self.estado.pegar();
        e.conferir_escrita()?;
        e.renomear(de, para)
    }

    /// Pede ao disco para gravar o que tiver em cache.
    pub fn descarregar(&self) {
        let e = self.estado.pegar();
        let _ = e.disco.descarregar();
    }

    /// Blocos livres e o tamanho do bloco, para o `discos`.
    pub fn espaco(&self) -> (u64, u64, usize) {
        let e = self.estado.pegar();
        let livres: u64 = e.grupos.iter().map(|g| g.livres_blocos as u64).sum();
        (e.blocos as u64, livres, e.bloco)
    }
}

/// Separa um caminho relativo em pasta e nome.
fn pasta_e_nome(relativo: &str) -> R<(&str, &str)> {
    let limpo = relativo.trim_end_matches('/');
    let (pasta, nome) = match limpo.rfind('/') {
        Some(i) => (&limpo[..i], &limpo[i + 1..]),
        None => ("", limpo),
    };
    if nome.is_empty() || nome == "." || nome == ".." {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    if nome.len() > 255 {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    Ok((pasta, nome))
}

impl Estado {
    fn conferir_escrita(&self) -> R<()> {
        if self.so_leitura {
            Err(erro::SO_LEITURA)
        } else {
            Ok(())
        }
    }

    // ---- Blocos e bytes no disco ----

    fn ler_bytes(&self, byte: u64, tamanho: usize) -> R<Vec<u8>> {
        let inicio = byte / TAMANHO_SETOR as u64;
        let antes = (byte % TAMANHO_SETOR as u64) as usize;
        let total = (antes + tamanho).next_multiple_of(TAMANHO_SETOR);
        let mut espaco = vec![0u8; total];
        self.disco
            .ler(inicio, &mut espaco)
            .map_err(|_| erro::ARGUMENTO_INVALIDO)?;
        espaco.drain(..antes);
        espaco.truncate(tamanho);
        Ok(espaco)
    }

    fn escrever_bytes(&self, byte: u64, bytes: &[u8]) -> R<()> {
        let inicio = byte / TAMANHO_SETOR as u64;
        let antes = (byte % TAMANHO_SETOR as u64) as usize;
        let total = (antes + bytes.len()).next_multiple_of(TAMANHO_SETOR);
        let espaco = if antes == 0 && bytes.len() == total {
            bytes.to_vec()
        } else {
            let mut e = vec![0u8; total];
            self.disco
                .ler(inicio, &mut e)
                .map_err(|_| erro::ARGUMENTO_INVALIDO)?;
            e[antes..antes + bytes.len()].copy_from_slice(bytes);
            e
        };
        self.disco
            .escrever(inicio, &espaco)
            .map_err(|_| erro::SO_LEITURA)
    }

    fn ler_bloco(&self, n: u32) -> R<Vec<u8>> {
        if n == 0 || n >= self.blocos {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        self.ler_bytes(n as u64 * self.bloco as u64, self.bloco)
    }

    fn escrever_bloco(&self, n: u32, bytes: &[u8]) -> R<()> {
        if n == 0 || n >= self.blocos {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        self.escrever_bytes(n as u64 * self.bloco as u64, bytes)
    }

    // ---- Inodes ----

    fn posicao_inode(&self, n: u32) -> R<u64> {
        if n == 0 {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        let grupo = ((n - 1) / self.inodes_por_grupo) as usize;
        let indice = ((n - 1) % self.inodes_por_grupo) as u64;
        let g = self.grupos.get(grupo).ok_or(erro::ARGUMENTO_INVALIDO)?;
        Ok(g.tabela as u64 * self.bloco as u64 + indice * self.tamanho_inode as u64)
    }

    fn ler_inode(&self, n: u32) -> R<Inode> {
        let bytes = self.ler_bytes(self.posicao_inode(n)?, 128)?;
        let mut inode = Inode {
            numero: n,
            bytes: [0; 128],
        };
        inode.bytes.copy_from_slice(&bytes);
        Ok(inode)
    }

    fn escrever_inode(&self, inode: &Inode) -> R<()> {
        self.escrever_bytes(self.posicao_inode(inode.numero)?, &inode.bytes)
    }

    // ---- Mapas de bits ----

    /// Grava o superbloco e a tabela de grupos com as contas novas.
    fn gravar_contas(&mut self) -> R<()> {
        let livres_blocos: u32 = self.grupos.iter().map(|g| g.livres_blocos as u32).sum();
        let livres_inodes: u32 = self.grupos.iter().map(|g| g.livres_inodes as u32).sum();
        u32_em(&mut self.superbloco, 12, livres_blocos);
        u32_em(&mut self.superbloco, 16, livres_inodes);
        let sb = self.superbloco;
        self.escrever_bytes(1024, &sb)?;
        let mut tabela = vec![0u8; self.grupos.len() * 32];
        for (g, b) in self.grupos.iter().zip(tabela.chunks_mut(32)) {
            u32_em(b, 0, g.mapa_blocos);
            u32_em(b, 4, g.mapa_inodes);
            u32_em(b, 8, g.tabela);
            u16_em(b, 12, g.livres_blocos);
            u16_em(b, 14, g.livres_inodes);
            u16_em(b, 16, g.pastas);
        }
        // Lê os 32 bytes de cada grupo de novo para não apagar campos que o
        // Upaon não usa (a parte reservada).
        let posicao = (self.primeiro_bloco as u64 + 1) * self.bloco as u64;
        let antigo = self.ler_bytes(posicao, tabela.len())?;
        for (novo, velho) in tabela.chunks_mut(32).zip(antigo.chunks(32)) {
            novo[18..].copy_from_slice(&velho[18..]);
        }
        self.escrever_bytes(posicao, &tabela)
    }

    /// Acha um bit livre num mapa, marca e devolve a posição.
    fn tomar_bit(&self, mapa: u32, limite: u32) -> R<Option<u32>> {
        let mut bytes = self.ler_bloco(mapa)?;
        for i in 0..limite as usize {
            if bytes[i / 8] & (1 << (i % 8)) == 0 {
                bytes[i / 8] |= 1 << (i % 8);
                self.escrever_bloco(mapa, &bytes)?;
                return Ok(Some(i as u32));
            }
        }
        Ok(None)
    }

    fn soltar_bit(&self, mapa: u32, i: u32) -> R<()> {
        let mut bytes = self.ler_bloco(mapa)?;
        bytes[i as usize / 8] &= !(1 << (i % 8));
        self.escrever_bloco(mapa, &bytes)
    }

    /// Reserva um bloco e devolve o número dele, já zerado no disco.
    fn alocar_bloco(&mut self) -> R<u32> {
        for g in 0..self.grupos.len() {
            if self.grupos[g].livres_blocos == 0 {
                continue;
            }
            let inicio = self.primeiro_bloco + g as u32 * self.blocos_por_grupo;
            let limite = self.blocos_por_grupo.min(self.blocos - inicio);
            if let Some(bit) = self.tomar_bit(self.grupos[g].mapa_blocos, limite)? {
                self.grupos[g].livres_blocos -= 1;
                self.gravar_contas()?;
                let bloco = inicio + bit;
                self.escrever_bloco(bloco, &vec![0u8; self.bloco])?;
                return Ok(bloco);
            }
        }
        Err(erro::SEM_ESPACO)
    }

    fn liberar_bloco(&mut self, bloco: u32) -> R<()> {
        if bloco < self.primeiro_bloco || bloco >= self.blocos {
            return Ok(());
        }
        let g = ((bloco - self.primeiro_bloco) / self.blocos_por_grupo) as usize;
        let bit = (bloco - self.primeiro_bloco) % self.blocos_por_grupo;
        self.soltar_bit(self.grupos[g].mapa_blocos, bit)?;
        self.grupos[g].livres_blocos += 1;
        self.gravar_contas()
    }

    fn alocar_inode(&mut self, pasta: bool) -> R<u32> {
        let primeiro_livre = if u32_de(&self.superbloco, 76) >= 1 {
            u32_de(&self.superbloco, 84)
        } else {
            11
        };
        for g in 0..self.grupos.len() {
            if self.grupos[g].livres_inodes == 0 {
                continue;
            }
            let mut bytes = self.ler_bloco(self.grupos[g].mapa_inodes)?;
            for i in 0..self.inodes_por_grupo {
                let numero = g as u32 * self.inodes_por_grupo + i + 1;
                if numero < primeiro_livre || bytes[i as usize / 8] & (1 << (i % 8)) != 0 {
                    continue;
                }
                bytes[i as usize / 8] |= 1 << (i % 8);
                self.escrever_bloco(self.grupos[g].mapa_inodes, &bytes)?;
                self.grupos[g].livres_inodes -= 1;
                if pasta {
                    self.grupos[g].pastas += 1;
                }
                self.gravar_contas()?;
                return Ok(numero);
            }
        }
        Err(erro::SEM_ESPACO)
    }

    fn liberar_inode(&mut self, inode: &mut Inode) -> R<()> {
        let pasta = inode.e_pasta();
        // Apagado: sem ligações e com a hora de apagar preenchida. O Upaon
        // ainda não tem relógio de data, então vai uma data fixa; um número
        // pequeno aqui o e2fsck lê como lista de órfãos.
        inode.definir_ligacoes(0);
        u32_em(&mut inode.bytes, 20, HORA_DE_APAGAR);
        self.escrever_inode(inode)?;
        let g = ((inode.numero - 1) / self.inodes_por_grupo) as usize;
        let bit = (inode.numero - 1) % self.inodes_por_grupo;
        self.soltar_bit(self.grupos[g].mapa_inodes, bit)?;
        self.grupos[g].livres_inodes += 1;
        if pasta {
            self.grupos[g].pastas = self.grupos[g].pastas.saturating_sub(1);
        }
        self.gravar_contas()
    }

    // ---- Blocos de um arquivo ----

    fn por_bloco(&self) -> usize {
        self.bloco / 4
    }

    /// Bloco no disco do bloco `indice` do arquivo. Com `alocar`, cria os
    /// que faltarem (e os indiretos). 0 quer dizer buraco (lê zeros).
    fn bloco_do_arquivo(&mut self, inode: &mut Inode, indice: u64, alocar: bool) -> R<u32> {
        let n = self.por_bloco() as u64;
        let setores_por_bloco = (self.bloco / TAMANHO_SETOR) as u32;
        if indice < 12 {
            let mut b = inode.bloco(indice as usize);
            if b == 0 && alocar {
                b = self.alocar_bloco()?;
                inode.definir_bloco(indice as usize, b);
                inode.definir_setores(inode.setores() + setores_por_bloco);
            }
            return Ok(b);
        }
        // Caminho pelos indiretos: (posição no inode, índices em cada nível).
        let (raiz, niveis): (usize, Vec<u64>) = if indice < 12 + n {
            (12, vec![indice - 12])
        } else if indice < 12 + n + n * n {
            let i = indice - 12 - n;
            (13, vec![i / n, i % n])
        } else {
            return Err(erro::SEM_ESPACO); // grande demais para o Upaon
        };
        let mut atual = inode.bloco(raiz);
        if atual == 0 {
            if !alocar {
                return Ok(0);
            }
            atual = self.alocar_bloco()?;
            inode.definir_bloco(raiz, atual);
            inode.definir_setores(inode.setores() + setores_por_bloco);
        }
        for posicao in niveis {
            let mut tabela = self.ler_bloco(atual)?;
            let mut proximo = u32_de(&tabela, 4 * posicao as usize);
            if proximo == 0 {
                if !alocar {
                    return Ok(0);
                }
                proximo = self.alocar_bloco()?;
                u32_em(&mut tabela, 4 * posicao as usize, proximo);
                self.escrever_bloco(atual, &tabela)?;
                inode.definir_setores(inode.setores() + setores_por_bloco);
            }
            atual = proximo;
        }
        Ok(atual)
    }

    /// Libera todos os blocos do arquivo (para apagar ou zerar).
    fn liberar_blocos(&mut self, inode: &mut Inode) -> R<()> {
        for i in 0..12 {
            let b = inode.bloco(i);
            if b != 0 {
                self.liberar_bloco(b)?;
                inode.definir_bloco(i, 0);
            }
        }
        for (posicao, profundidade) in [(12, 1), (13, 2), (14, 3)] {
            let b = inode.bloco(posicao);
            if b != 0 {
                self.liberar_arvore(b, profundidade)?;
                inode.definir_bloco(posicao, 0);
            }
        }
        inode.definir_setores(0);
        Ok(())
    }

    fn liberar_arvore(&mut self, bloco: u32, profundidade: u32) -> R<()> {
        if profundidade > 0 {
            let tabela = self.ler_bloco(bloco)?;
            for i in 0..self.por_bloco() {
                let filho = u32_de(&tabela, 4 * i);
                if filho != 0 {
                    self.liberar_arvore(filho, profundidade - 1)?;
                }
            }
        }
        self.liberar_bloco(bloco)
    }

    fn ler_arquivo(&mut self, inode: &Inode, posicao: u64, destino: &mut [u8]) -> R<usize> {
        let tamanho = inode.tamanho();
        if posicao >= tamanho {
            return Ok(0);
        }
        let total = destino.len().min((tamanho - posicao) as usize);
        let mut feito = 0;
        let mut inode = inode.clone();
        while feito < total {
            let byte = posicao + feito as u64;
            let indice = byte / self.bloco as u64;
            let dentro = (byte % self.bloco as u64) as usize;
            let n = (self.bloco - dentro).min(total - feito);
            let b = self.bloco_do_arquivo(&mut inode, indice, false)?;
            if b == 0 {
                destino[feito..feito + n].fill(0);
            } else {
                let dados = self.ler_bytes(b as u64 * self.bloco as u64 + dentro as u64, n)?;
                destino[feito..feito + n].copy_from_slice(&dados);
            }
            feito += n;
        }
        Ok(total)
    }

    fn escrever_arquivo(&mut self, inode: &mut Inode, posicao: u64, origem: &[u8]) -> R<usize> {
        let mut feito = 0;
        while feito < origem.len() {
            let byte = posicao + feito as u64;
            let indice = byte / self.bloco as u64;
            let dentro = (byte % self.bloco as u64) as usize;
            let n = (self.bloco - dentro).min(origem.len() - feito);
            let b = match self.bloco_do_arquivo(inode, indice, true) {
                Ok(b) => b,
                Err(e) if feito > 0 => {
                    // Disco cheio no meio: fica o que deu para escrever.
                    let _ = e;
                    break;
                }
                Err(e) => {
                    self.escrever_inode(inode)?;
                    return Err(e);
                }
            };
            self.escrever_bytes(
                b as u64 * self.bloco as u64 + dentro as u64,
                &origem[feito..feito + n],
            )?;
            feito += n;
        }
        let fim = posicao + feito as u64;
        if fim > inode.tamanho() {
            inode.definir_tamanho(fim);
        }
        self.escrever_inode(inode)?;
        Ok(feito)
    }

    // ---- Pastas ----

    /// As entradas de uma pasta: (inode, nome, posição no arquivo).
    fn entradas(&mut self, pasta: &Inode) -> R<Vec<(u32, String, u64)>> {
        let mut lista = Vec::new();
        let tamanho = pasta.tamanho();
        let mut pasta = pasta.clone();
        let mut bloco = 0u64;
        while bloco * (self.bloco as u64) < tamanho {
            let b = self.bloco_do_arquivo(&mut pasta, bloco, false)?;
            if b != 0 {
                let dados = self.ler_bloco(b)?;
                let mut i = 0;
                while i + 8 <= self.bloco {
                    let inode = u32_de(&dados, i);
                    let registro = u16_de(&dados, i + 4) as usize;
                    let tamanho_nome = dados[i + 6] as usize;
                    if registro < 8 || i + registro > self.bloco {
                        break;
                    }
                    if inode != 0 && i + 8 + tamanho_nome <= self.bloco {
                        let nome = String::from_utf8_lossy(&dados[i + 8..i + 8 + tamanho_nome]);
                        lista.push((
                            inode,
                            nome.into_owned(),
                            bloco * self.bloco as u64 + i as u64,
                        ));
                    }
                    i += registro;
                }
            }
            bloco += 1;
        }
        Ok(lista)
    }

    fn procurar(&mut self, pasta: &Inode, nome: &str) -> R<Option<u32>> {
        Ok(self
            .entradas(pasta)?
            .into_iter()
            .find(|(_, n, _)| n == nome)
            .map(|(i, _, _)| i))
    }

    fn resolver(&mut self, relativo: &str) -> R<Inode> {
        let mut atual = self.ler_inode(INODE_RAIZ)?;
        for parte in partes(relativo) {
            if !atual.e_pasta() {
                return Err(erro::NAO_E_PASTA);
            }
            let numero = self.procurar(&atual, parte)?.ok_or(erro::NAO_ENCONTRADO)?;
            atual = self.ler_inode(numero)?;
        }
        Ok(atual)
    }

    fn tamanho_entrada(nome: usize) -> usize {
        (8 + nome).next_multiple_of(4)
    }

    /// Põe uma entrada `nome` → `inode` na pasta.
    fn juntar_entrada(&mut self, pasta: &mut Inode, nome: &str, inode: u32, t: u8) -> R<()> {
        let preciso = Self::tamanho_entrada(nome.len());
        let tipo_disco = match (self.tipo_nas_entradas, t) {
            (false, _) => 0,
            (true, tipo::PASTA) => 2,
            (true, _) => 1,
        };
        let escrever = |dados: &mut [u8], i: usize, registro: usize| {
            u32_em(dados, i, inode);
            u16_em(dados, i + 4, registro as u16);
            dados[i + 6] = nome.len() as u8;
            dados[i + 7] = tipo_disco;
            dados[i + 8..i + 8 + nome.len()].copy_from_slice(nome.as_bytes());
        };
        let blocos = pasta.tamanho().div_ceil(self.bloco as u64);
        for bloco in 0..blocos {
            let b = self.bloco_do_arquivo(pasta, bloco, false)?;
            if b == 0 {
                continue;
            }
            let mut dados = self.ler_bloco(b)?;
            let mut i = 0;
            while i + 8 <= self.bloco {
                let ocupado = u32_de(&dados, i);
                let registro = u16_de(&dados, i + 4) as usize;
                if registro < 8 || i + registro > self.bloco {
                    break;
                }
                let usado = if ocupado == 0 {
                    0
                } else {
                    Self::tamanho_entrada(dados[i + 6] as usize)
                };
                if registro - usado >= preciso {
                    if ocupado == 0 {
                        escrever(&mut dados, i, registro);
                    } else {
                        u16_em(&mut dados, i + 4, usado as u16);
                        escrever(&mut dados, i + usado, registro - usado);
                    }
                    self.escrever_bloco(b, &dados)?;
                    return self.tirar_indice(pasta);
                }
                i += registro;
            }
        }
        // Não coube: um bloco novo no fim da pasta.
        let b = self.bloco_do_arquivo(pasta, blocos, true)?;
        let mut dados = vec![0u8; self.bloco];
        escrever(&mut dados, 0, self.bloco);
        self.escrever_bloco(b, &dados)?;
        pasta.definir_tamanho((blocos + 1) * self.bloco as u64);
        self.tirar_indice(pasta)
    }

    /// Tira a marca de índice em árvore (o Upaon não mantém o índice) e
    /// grava o inode da pasta.
    fn tirar_indice(&mut self, pasta: &mut Inode) -> R<()> {
        let marcas = pasta.marcas();
        if marcas & MARCA_INDICE != 0 {
            u32_em(&mut pasta.bytes, 32, marcas & !MARCA_INDICE);
        }
        self.escrever_inode(pasta)
    }

    /// Tira a entrada que está na posição `posicao` da pasta.
    fn tirar_entrada(&mut self, pasta: &mut Inode, posicao: u64) -> R<()> {
        let bloco = posicao / self.bloco as u64;
        let alvo = (posicao % self.bloco as u64) as usize;
        let b = self.bloco_do_arquivo(pasta, bloco, false)?;
        let mut dados = self.ler_bloco(b)?;
        let mut anterior: Option<usize> = None;
        let mut i = 0;
        while i < alvo {
            let registro = u16_de(&dados, i + 4) as usize;
            if registro < 8 {
                return Err(erro::ARGUMENTO_INVALIDO);
            }
            anterior = Some(i);
            i += registro;
        }
        match anterior {
            Some(a) => {
                let junto = u16_de(&dados, a + 4) + u16_de(&dados, alvo + 4);
                u16_em(&mut dados, a + 4, junto);
            }
            None => u32_em(&mut dados, alvo, 0),
        }
        self.escrever_bloco(b, &dados)?;
        self.tirar_indice(pasta)
    }

    /// Cria um arquivo vazio ou uma pasta em `relativo` (o pai já existe).
    fn criar(&mut self, relativo: &str, pasta: bool) -> R<Inode> {
        let (pai, nome) = pasta_e_nome(relativo)?;
        let mut pai = self.resolver(pai)?;
        if !pai.e_pasta() {
            return Err(erro::NAO_E_PASTA);
        }
        let numero = self.alocar_inode(pasta)?;
        let mut inode = Inode {
            numero,
            bytes: [0; 128],
        };
        u16_em(
            &mut inode.bytes,
            0,
            if pasta {
                MODO_PASTA | 0o755
            } else {
                MODO_ARQUIVO | 0o644
            },
        );
        inode.definir_ligacoes(if pasta { 2 } else { 1 });
        if pasta {
            let b = self.bloco_do_arquivo(&mut inode, 0, true)?;
            let mut dados = vec![0u8; self.bloco];
            let tipo_pasta = if self.tipo_nas_entradas { 2 } else { 0 };
            u32_em(&mut dados, 0, numero);
            u16_em(&mut dados, 4, 12);
            dados[6] = 1;
            dados[7] = tipo_pasta;
            dados[8] = b'.';
            u32_em(&mut dados, 12, pai.numero);
            u16_em(&mut dados, 16, (self.bloco - 12) as u16);
            dados[18] = 2;
            dados[19] = tipo_pasta;
            dados[20..22].copy_from_slice(b"..");
            self.escrever_bloco(b, &dados)?;
            inode.definir_tamanho(self.bloco as u64);
        }
        self.escrever_inode(&inode)?;
        let t = inode.tipo();
        self.juntar_entrada(&mut pai, nome, numero, t)?;
        if pasta {
            let mut pai = self.ler_inode(pai.numero)?;
            pai.definir_ligacoes(pai.ligacoes() + 1);
            self.escrever_inode(&pai)?;
        }
        Ok(inode)
    }

    fn remover(&mut self, relativo: &str) -> R<()> {
        let (pai, nome) = pasta_e_nome(relativo)?;
        let mut pai = self.resolver(pai)?;
        let (numero, _, posicao) = self
            .entradas(&pai)?
            .into_iter()
            .find(|(_, n, _)| n == nome)
            .ok_or(erro::NAO_ENCONTRADO)?;
        let mut inode = self.ler_inode(numero)?;
        if inode.e_pasta() {
            let vazia = self
                .entradas(&inode)?
                .iter()
                .all(|(_, n, _)| n == "." || n == "..");
            if !vazia {
                return Err(erro::PASTA_NAO_VAZIA);
            }
        }
        self.tirar_entrada(&mut pai, posicao)?;
        if inode.e_pasta() {
            let mut pai = self.ler_inode(pai.numero)?;
            pai.definir_ligacoes(pai.ligacoes().saturating_sub(1));
            self.escrever_inode(&pai)?;
            self.liberar_blocos(&mut inode)?;
            return self.liberar_inode(&mut inode);
        }
        let ligacoes = inode.ligacoes().saturating_sub(1);
        if ligacoes == 0 {
            self.liberar_blocos(&mut inode)?;
            self.liberar_inode(&mut inode)
        } else {
            inode.definir_ligacoes(ligacoes);
            self.escrever_inode(&inode)
        }
    }

    fn ligar(&mut self, de: &str, para: &str) -> R<()> {
        let mut inode = self.resolver(de)?;
        if inode.e_pasta() {
            return Err(erro::E_PASTA);
        }
        let (pai, nome) = pasta_e_nome(para)?;
        let mut pai = self.resolver(pai)?;
        if !pai.e_pasta() {
            return Err(erro::NAO_E_PASTA);
        }
        if self.procurar(&pai, nome)?.is_some() {
            return Err(erro::JA_EXISTE);
        }
        if inode.ligacoes() == u16::MAX {
            return Err(erro::SEM_ESPACO);
        }
        let t = inode.tipo();
        self.juntar_entrada(&mut pai, nome, inode.numero, t)?;
        inode.definir_ligacoes(inode.ligacoes() + 1);
        self.escrever_inode(&inode)
    }

    /// Muda o nome ou a pasta. Se `para` já é um arquivo, ele é trocado
    /// (como no Unix): é assim que o `upa` troca a geração em uso de uma vez.
    fn renomear(&mut self, de: &str, para: &str) -> R<()> {
        if let Some(existente) = {
            let (pai_para, nome_para) = pasta_e_nome(para)?;
            let destino = self.resolver(pai_para)?;
            self.procurar(&destino, nome_para)?
        } {
            let alvo = self.ler_inode(existente)?;
            if alvo.e_pasta() {
                return Err(erro::JA_EXISTE);
            }
            if self.resolver(de)?.numero == existente {
                return Ok(());
            }
            self.remover(para)?;
        }
        let (pai_de, nome_de) = pasta_e_nome(de)?;
        let (pai_para, nome_para) = pasta_e_nome(para)?;
        let mut origem = self.resolver(pai_de)?;
        let (numero, _, posicao) = self
            .entradas(&origem)?
            .into_iter()
            .find(|(_, n, _)| n == nome_de)
            .ok_or(erro::NAO_ENCONTRADO)?;
        let inode = self.ler_inode(numero)?;
        let mut destino = self.resolver(pai_para)?;
        if !destino.e_pasta() {
            return Err(erro::NAO_E_PASTA);
        }
        if self.procurar(&destino, nome_para)?.is_some() {
            return Err(erro::JA_EXISTE);
        }
        // Uma pasta não pode ir para dentro dela mesma.
        if inode.e_pasta() {
            let mut atual = destino.clone();
            loop {
                if atual.numero == inode.numero {
                    return Err(erro::ARGUMENTO_INVALIDO);
                }
                if atual.numero == INODE_RAIZ {
                    break;
                }
                let pai = self
                    .procurar(&atual, "..")?
                    .ok_or(erro::ARGUMENTO_INVALIDO)?;
                atual = self.ler_inode(pai)?;
            }
        }
        self.juntar_entrada(&mut destino, nome_para, numero, inode.tipo())?;
        let mut origem_nova = self.ler_inode(origem.numero)?;
        self.tirar_entrada(&mut origem_nova, posicao)?;
        origem = origem_nova;
        if inode.e_pasta() && origem.numero != destino.numero {
            // Muda o ".." da pasta e as ligações dos dois pais.
            let mut pasta = self.ler_inode(numero)?;
            let b = self.bloco_do_arquivo(&mut pasta, 0, false)?;
            let mut dados = self.ler_bloco(b)?;
            let registro = u16_de(&dados, 4) as usize;
            u32_em(&mut dados, registro, destino.numero);
            self.escrever_bloco(b, &dados)?;
            let mut o = self.ler_inode(origem.numero)?;
            o.definir_ligacoes(o.ligacoes().saturating_sub(1));
            self.escrever_inode(&o)?;
            let mut d = self.ler_inode(destino.numero)?;
            d.definir_ligacoes(d.ligacoes() + 1);
            self.escrever_inode(&d)?;
        }
        Ok(())
    }
}
