//! Um `ext2` vazio, do tamanho que for: blocos de 4 KiB, grupos de 128 MiB,
//! inodes de 128 bytes, entradas de pasta com o tipo e cópias do
//! superbloco só em alguns grupos (`sparse_super`), como o `mke2fs` faz.
//! Só a raiz e o `lost+found`; o resto o núcleo do Upaon escreve depois.

use alloc::string::String;
use alloc::vec;

use crate::{Destino, u16_em, u32_em};

const BLOCO: u64 = 4096;
const BLOCOS_POR_GRUPO: u64 = BLOCO * 8;
const TAMANHO_INODE: u64 = 128;
const INODE_RAIZ: u32 = 2;
const INODE_PERDIDOS: u32 = 11;
/// Um inode para cada 32 KiB.
const BYTES_POR_INODE: u64 = 32 * 1024;

/// Se o grupo guarda uma cópia do superbloco: o 0, o 1 e as potências de
/// 3, 5 e 7.
fn tem_superbloco(g: u64) -> bool {
    if g <= 1 {
        return true;
    }
    [3u64, 5, 7].iter().any(|&base| {
        let mut p = base;
        while p < g {
            p *= base;
        }
        p == g
    })
}

struct Plano {
    blocos: u64,
    grupos: u64,
    inodes_por_grupo: u64,
    blocos_tabela: u64,
    blocos_descritores: u64,
}

impl Plano {
    fn calcular(bytes: u64) -> Result<Plano, String> {
        let mut blocos = (bytes / BLOCO).min(u32::MAX as u64);
        let mut grupos = blocos.div_ceil(BLOCOS_POR_GRUPO);
        if grupos == 0 {
            return Err(String::from("partição pequena demais para ext2"));
        }
        let inodes = (blocos * BLOCO / BYTES_POR_INODE).max(64);
        // Múltiplo de 32: a tabela de inodes fecha em blocos inteiros.
        let inodes_por_grupo = inodes.div_ceil(grupos).next_multiple_of(32).min(BLOCO * 8);
        let blocos_tabela = inodes_por_grupo * TAMANHO_INODE / BLOCO;
        let blocos_descritores = (grupos * 32).div_ceil(BLOCO);
        let gasto = 1 + blocos_descritores + 2 + blocos_tabela;
        // Um último grupo curto demais sai.
        let resto = blocos - (grupos - 1) * BLOCOS_POR_GRUPO;
        if resto < gasto + 64 {
            if grupos == 1 {
                return Err(String::from("partição pequena demais para ext2"));
            }
            blocos -= resto;
            grupos -= 1;
        }
        Ok(Plano {
            blocos,
            grupos,
            inodes_por_grupo,
            blocos_tabela,
            blocos_descritores,
        })
    }

    fn inicio(&self, g: u64) -> u64 {
        g * BLOCOS_POR_GRUPO
    }

    fn blocos_do_grupo(&self, g: u64) -> u64 {
        (self.blocos - self.inicio(g)).min(BLOCOS_POR_GRUPO)
    }

    /// Mapa de blocos, mapa de inodes e tabela de inodes do grupo.
    fn metadados(&self, g: u64) -> (u64, u64, u64) {
        let mut b = self.inicio(g);
        if tem_superbloco(g) {
            b += 1 + self.blocos_descritores;
        }
        (b, b + 1, b + 2)
    }

    /// Blocos usados pelo próprio sistema de arquivos no grupo.
    fn usados(&self, g: u64) -> u64 {
        let (_, _, tabela) = self.metadados(g);
        let mut n = tabela + self.blocos_tabela - self.inicio(g);
        if g == 0 {
            n += 2; // as pastas raiz e lost+found
        }
        n
    }
}

fn inode_pasta(modo: u16, ligacoes: u16, bloco: u32) -> [u8; TAMANHO_INODE as usize] {
    let mut i = [0u8; TAMANHO_INODE as usize];
    u16_em(&mut i, 0, modo);
    u32_em(&mut i, 4, BLOCO as u32);
    u16_em(&mut i, 26, ligacoes);
    u32_em(&mut i, 28, (BLOCO / 512) as u32);
    u32_em(&mut i, 40, bloco);
    i
}

fn entrada(bloco: &mut [u8], posicao: usize, inode: u32, nome: &str, ate: usize) -> usize {
    let tamanho = (8 + nome.len()).next_multiple_of(4);
    let fim = if ate == 0 { posicao + tamanho } else { ate };
    u32_em(bloco, posicao, inode);
    u16_em(bloco, posicao + 4, (fim - posicao) as u16);
    bloco[posicao + 6] = nome.len() as u8;
    bloco[posicao + 7] = 2; // pasta
    bloco[posicao + 8..posicao + 8 + nome.len()].copy_from_slice(nome.as_bytes());
    fim
}

/// Formata `bytes` bytes do destino como `ext2`, com o nome de volume
/// `rotulo` e o identificador `uuid`.
pub fn formatar(
    destino: &mut dyn Destino,
    bytes: u64,
    rotulo: &str,
    uuid: [u8; 16],
) -> Result<(), String> {
    if rotulo.len() > 16 {
        return Err(alloc::format!("nome de volume longo demais: {rotulo}"));
    }
    let p = Plano::calcular(bytes)?;
    let raiz_bloco = {
        let (_, _, tabela) = p.metadados(0);
        tabela + p.blocos_tabela
    };
    let perdidos_bloco = raiz_bloco + 1;

    // Descritores dos grupos.
    let mut descritores = vec![0u8; (p.blocos_descritores * BLOCO) as usize];
    let (mut livres_blocos, mut livres_inodes) = (0u64, 0u64);
    for g in 0..p.grupos {
        let (mapa_blocos, mapa_inodes, tabela) = p.metadados(g);
        let livres_b = p.blocos_do_grupo(g) - p.usados(g);
        let livres_i = p.inodes_por_grupo - if g == 0 { INODE_PERDIDOS as u64 } else { 0 };
        livres_blocos += livres_b;
        livres_inodes += livres_i;
        let d = &mut descritores[(g * 32) as usize..(g * 32 + 32) as usize];
        u32_em(d, 0, mapa_blocos as u32);
        u32_em(d, 4, mapa_inodes as u32);
        u32_em(d, 8, tabela as u32);
        u16_em(d, 12, livres_b as u16);
        u16_em(d, 14, livres_i as u16);
        u16_em(d, 16, if g == 0 { 2 } else { 0 });
    }

    let mut superbloco = [0u8; 1024];
    let s = &mut superbloco;
    u32_em(s, 0, (p.inodes_por_grupo * p.grupos) as u32);
    u32_em(s, 4, p.blocos as u32);
    u32_em(s, 12, livres_blocos as u32);
    u32_em(s, 16, livres_inodes as u32);
    u32_em(s, 20, 0); // primeiro bloco de dados (0 com blocos de 4 KiB)
    u32_em(s, 24, 2); // 1024 << 2 = 4096
    u32_em(s, 28, 2);
    u32_em(s, 32, BLOCOS_POR_GRUPO as u32);
    u32_em(s, 36, BLOCOS_POR_GRUPO as u32);
    u32_em(s, 40, p.inodes_por_grupo as u32);
    u16_em(s, 54, 0xffff); // sem limite de montagens
    u16_em(s, 56, 0xef53);
    u16_em(s, 58, 1); // limpo
    u16_em(s, 60, 1); // em erro, continua
    u32_em(s, 76, 1); // revisão dinâmica
    u32_em(s, 84, INODE_PERDIDOS);
    u16_em(s, 88, TAMANHO_INODE as u16);
    u32_em(s, 96, 0x2); // entradas de pasta com o tipo
    u32_em(s, 100, 0x1); // sparse_super
    s[104..120].copy_from_slice(&uuid);
    s[120..120 + rotulo.len()].copy_from_slice(rotulo.as_bytes());

    for g in 0..p.grupos {
        let inicio = p.inicio(g) * BLOCO;
        // Superbloco (no grupo 0, a 1024 bytes do início) e descritores.
        if tem_superbloco(g) {
            let mut bloco = vec![0u8; BLOCO as usize];
            let onde = if g == 0 { 1024 } else { 0 };
            bloco[onde..onde + 1024].copy_from_slice(&superbloco);
            u16_em(&mut bloco, onde + 90, g as u16);
            bloco.extend_from_slice(&descritores);
            destino.escrever(inicio, &bloco)?;
        }
        // Mapas de bits.
        let (mapa_blocos, _, tabela) = p.metadados(g);
        let mut mapas = vec![0u8; 2 * BLOCO as usize];
        let (blocos, inodes) = mapas.split_at_mut(BLOCO as usize);
        let marcar = |mapa: &mut [u8], de: u64, ate: u64| {
            for bit in de..ate {
                mapa[(bit / 8) as usize] |= 1 << (bit % 8);
            }
        };
        marcar(blocos, 0, p.usados(g));
        marcar(blocos, p.blocos_do_grupo(g), BLOCOS_POR_GRUPO);
        if g == 0 {
            marcar(inodes, 0, INODE_PERDIDOS as u64);
        }
        marcar(inodes, p.inodes_por_grupo, BLOCO * 8);
        destino.escrever(mapa_blocos * BLOCO, &mapas)?;
        // Tabela de inodes: zeros, com a raiz e o lost+found no grupo 0.
        let inicio_tabela = tabela * BLOCO;
        let mut primeiro = vec![0u8; BLOCO as usize];
        if g == 0 {
            let raiz = inode_pasta(0o40755, 3, raiz_bloco as u32);
            let perdidos = inode_pasta(0o40700, 2, perdidos_bloco as u32);
            let posicao = |n: u32| ((n - 1) as u64 * TAMANHO_INODE) as usize;
            primeiro[posicao(INODE_RAIZ)..][..TAMANHO_INODE as usize].copy_from_slice(&raiz);
            primeiro[posicao(INODE_PERDIDOS)..][..TAMANHO_INODE as usize]
                .copy_from_slice(&perdidos);
        }
        destino.escrever(inicio_tabela, &primeiro)?;
        crate::zerar(
            destino,
            inicio_tabela + BLOCO,
            inicio_tabela + p.blocos_tabela * BLOCO,
        )?;
    }

    // As pastas raiz e lost+found.
    let mut pastas = vec![0u8; 2 * BLOCO as usize];
    let (raiz, perdidos) = pastas.split_at_mut(BLOCO as usize);
    let i = entrada(raiz, 0, INODE_RAIZ, ".", 0);
    let i = entrada(raiz, i, INODE_RAIZ, "..", 0);
    entrada(raiz, i, INODE_PERDIDOS, "lost+found", BLOCO as usize);
    let i = entrada(perdidos, 0, INODE_PERDIDOS, ".", 0);
    entrada(perdidos, i, INODE_RAIZ, "..", BLOCO as usize);
    destino.escrever(raiz_bloco * BLOCO, &pastas)
}

/// Quantos bytes o `ext2` usa de fato (o resto do fim fica de fora).
pub fn bytes_usados(bytes: u64) -> Result<u64, String> {
    Ok(Plano::calcular(bytes)?.blocos * BLOCO)
}

#[cfg(test)]
mod testes {
    use super::*;
    use alloc::vec::Vec;

    fn e2fsck(imagem: &[u8], nome: &str) {
        let Ok(saida) = std::process::Command::new("e2fsck").arg("-V").output() else {
            std::eprintln!("sem e2fsck; pulando a conferência");
            return;
        };
        let _ = saida;
        let caminho = std::env::temp_dir().join(std::format!(
            "libformatar-{nome}-{}.img",
            std::process::id()
        ));
        std::fs::write(&caminho, imagem).unwrap();
        let resultado = std::process::Command::new("e2fsck")
            .args(["-f", "-n"])
            .arg(&caminho)
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&caminho);
        assert!(
            resultado.status.success(),
            "e2fsck reclamou de {nome}:\n{}\n{}",
            String::from_utf8_lossy(&resultado.stdout),
            String::from_utf8_lossy(&resultado.stderr)
        );
    }

    #[test]
    fn o_e2fsck_aceita() {
        // Um grupo; vários grupos com um último grupo curto; e um último
        // grupo curto demais, que sai.
        for (mib, nome) in [(64u64, "um-grupo"), (700, "varios"), (513, "corte")] {
            let bytes = mib * 1024 * 1024;
            let mut imagem = vec![0u8; bytes as usize];
            formatar(&mut imagem, bytes, "upaon-dados", [7; 16]).unwrap();
            assert_eq!(&imagem[1024 + 120..1024 + 131], b"upaon-dados");
            e2fsck(&imagem, nome);
        }
    }

    #[test]
    fn copias_do_superbloco() {
        let com: Vec<u64> = (0..30).filter(|&g| tem_superbloco(g)).collect();
        assert_eq!(com, [0, 1, 3, 5, 7, 9, 25, 27]);
    }
}
