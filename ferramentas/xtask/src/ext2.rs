//! Cria a imagem de um disco ext2 vazio, para o QEMU usar como disco de
//! dados do Upaon. É um ext2 simples, que o `e2fsck` do Linux aceita:
//! blocos de 4 KiB, um grupo só (até 128 MiB), inodes de 128 bytes e as
//! entradas de pasta com o tipo (`filetype`).

const BLOCO: usize = 4096;
const TAMANHO_INODE: usize = 128;
/// Primeiro inode livre (os de 1 a 10 são reservados; o 11 é `lost+found`).
const PRIMEIRO_INODE: u32 = 11;
const INODE_RAIZ: u32 = 2;
const INODE_PERDIDOS: u32 = 11;

/// Nome do volume, que o Upaon usa para achar o disco de dados.
pub const ROTULO: &str = "upaon-dados";

fn u16_em(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}

fn u32_em(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

/// Marca os bits `de..ate` de um mapa de bits.
fn marcar(mapa: &mut [u8], de: usize, ate: usize) {
    for bit in de..ate {
        mapa[bit / 8] |= 1 << (bit % 8);
    }
}

/// Uma entrada de pasta: inode, tamanho do registro, nome e tipo (2 = pasta).
fn entrada(b: &mut [u8], i: usize, inode: u32, registro: u16, nome: &str) {
    u32_em(b, i, inode);
    u16_em(b, i + 4, registro);
    b[i + 6] = nome.len() as u8;
    b[i + 7] = 2;
    b[i + 8..i + 8 + nome.len()].copy_from_slice(nome.as_bytes());
}

/// Uma pasta de um bloco.
fn inode_pasta(b: &mut [u8], i: usize, modo: u16, ligacoes: u16, bloco: u32) {
    u16_em(b, i, modo);
    u32_em(b, i + 4, BLOCO as u32);
    u16_em(b, i + 26, ligacoes);
    u32_em(b, i + 28, (BLOCO / 512) as u32);
    u32_em(b, i + 40, bloco);
}

/// Monta a imagem com `mib` MiB (de 1 a 128).
pub fn criar(mib: usize) -> Result<Vec<u8>, String> {
    if !(1..=128).contains(&mib) {
        return Err(format!(
            "o disco de dados tem de ter de 1 a 128 MiB, não {mib}"
        ));
    }
    let blocos = mib * 1024 * 1024 / BLOCO;
    let inodes = (blocos / 4).next_multiple_of(8).min(BLOCO * 8);
    let blocos_tabela = (inodes * TAMANHO_INODE).div_ceil(BLOCO);
    // Bloco 0: superbloco. 1: descritores de grupo. 2 e 3: mapas de bits.
    let tabela = 4;
    let bloco_raiz = tabela + blocos_tabela;
    let bloco_perdidos = bloco_raiz + 1;
    let usados = bloco_perdidos + 1;
    let mut img = vec![0u8; blocos * BLOCO];

    // Superbloco, a 1024 bytes do início.
    let s = &mut img[1024..2048];
    u32_em(s, 0, inodes as u32);
    u32_em(s, 4, blocos as u32);
    u32_em(s, 12, (blocos - usados) as u32);
    u32_em(s, 16, inodes as u32 - PRIMEIRO_INODE);
    u32_em(s, 20, 0); // primeiro bloco de dados (0 com blocos de 4 KiB)
    u32_em(s, 24, 2); // 1024 << 2 = 4096
    u32_em(s, 28, 2);
    u32_em(s, 32, (BLOCO * 8) as u32);
    u32_em(s, 36, (BLOCO * 8) as u32);
    u32_em(s, 40, inodes as u32);
    u16_em(s, 54, 0xffff); // sem limite de montagens
    u16_em(s, 56, 0xef53);
    u16_em(s, 58, 1); // limpo
    u16_em(s, 60, 1); // em erro, continua
    u32_em(s, 76, 1); // revisão dinâmica
    u32_em(s, 84, PRIMEIRO_INODE);
    u16_em(s, 88, TAMANHO_INODE as u16);
    u32_em(s, 96, 0x2); // entradas de pasta com o tipo
    // Identificador fixo, para a imagem sair sempre igual.
    s[104..120].copy_from_slice(b"Upaon-ZinidTech!");
    s[120..120 + ROTULO.len()].copy_from_slice(ROTULO.as_bytes());

    // Descritor do único grupo.
    let g = &mut img[BLOCO..BLOCO + 32];
    u32_em(g, 0, 2);
    u32_em(g, 4, 3);
    u32_em(g, 8, tabela as u32);
    u16_em(g, 12, (blocos - usados) as u16);
    u16_em(g, 14, (inodes - PRIMEIRO_INODE as usize) as u16);
    u16_em(g, 16, 2); // pastas: a raiz e lost+found

    // Mapas de bits. Os bits depois do fim do disco ficam marcados.
    marcar(&mut img[2 * BLOCO..3 * BLOCO], 0, usados);
    marcar(&mut img[2 * BLOCO..3 * BLOCO], blocos, BLOCO * 8);
    marcar(&mut img[3 * BLOCO..4 * BLOCO], 0, PRIMEIRO_INODE as usize);
    marcar(&mut img[3 * BLOCO..4 * BLOCO], inodes, BLOCO * 8);

    // Inodes da raiz e de lost+found.
    let em_tabela = |inode: u32| tabela * BLOCO + (inode as usize - 1) * TAMANHO_INODE;
    inode_pasta(
        &mut img,
        em_tabela(INODE_RAIZ),
        0o40755,
        3,
        bloco_raiz as u32,
    );
    inode_pasta(
        &mut img,
        em_tabela(INODE_PERDIDOS),
        0o40700,
        2,
        bloco_perdidos as u32,
    );

    let r = &mut img[bloco_raiz * BLOCO..(bloco_raiz + 1) * BLOCO];
    entrada(r, 0, INODE_RAIZ, 12, ".");
    entrada(r, 12, INODE_RAIZ, 12, "..");
    entrada(r, 24, INODE_PERDIDOS, (BLOCO - 24) as u16, "lost+found");
    let p = &mut img[bloco_perdidos * BLOCO..(bloco_perdidos + 1) * BLOCO];
    entrada(p, 0, INODE_PERDIDOS, 12, ".");
    entrada(p, 12, INODE_RAIZ, (BLOCO - 12) as u16, "..");
    Ok(img)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn superbloco_e_raiz() {
        let img = criar(32).unwrap();
        assert_eq!(img.len(), 32 << 20);
        assert_eq!(&img[1024 + 56..1024 + 58], &[0x53, 0xef]);
        assert_eq!(&img[1024 + 120..1024 + 131], ROTULO.as_bytes());
        // A raiz começa com "." apontando para o inode 2.
        let tabela = u32::from_le_bytes(img[BLOCO + 8..BLOCO + 12].try_into().unwrap()) as usize;
        let raiz = tabela * BLOCO + TAMANHO_INODE;
        let bloco = u32::from_le_bytes(img[raiz + 40..raiz + 44].try_into().unwrap()) as usize;
        assert_eq!(&img[bloco * BLOCO..bloco * BLOCO + 4], &2u32.to_le_bytes());
        assert_eq!(img[bloco * BLOCO + 8], b'.');
    }

    #[test]
    fn recusa_tamanho_errado() {
        assert!(criar(0).is_err());
        assert!(criar(200).is_err());
    }

    /// Confere com o `e2fsck` do Linux, se ele estiver instalado.
    #[test]
    fn e2fsck_aceita() {
        let Ok(saida) = std::process::Command::new("e2fsck").arg("-V").output() else {
            return;
        };
        if !saida.status.success() {
            return;
        }
        let caminho = std::env::temp_dir().join(format!("upaon-ext2-{}.img", std::process::id()));
        std::fs::write(&caminho, criar(32).unwrap()).unwrap();
        let resultado = std::process::Command::new("e2fsck")
            .args(["-f", "-n"])
            .arg(&caminho)
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&caminho);
        assert!(
            resultado.status.success(),
            "e2fsck recusou a imagem:\n{}{}",
            String::from_utf8_lossy(&resultado.stdout),
            String::from_utf8_lossy(&resultado.stderr)
        );
    }
}
