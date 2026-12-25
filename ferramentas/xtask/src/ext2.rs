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

/// Monta a imagem do disco de dados, vazia, com `mib` MiB (de 1 a 128).
pub fn criar(mib: usize) -> Result<Vec<u8>, String> {
    criar_com(mib, ROTULO, &[])
}

/// Um arquivo ou pasta da imagem, enquanto ela é montada.
enum No {
    Arquivo(Vec<u8>),
    Pasta(std::collections::BTreeMap<String, No>),
}

/// Monta a imagem com `mib` MiB (de 1 a 128), o nome de volume `rotulo` e
/// os arquivos (caminho com `/`, dados). As pastas saem dos caminhos.
/// Arquivos com até 1 GiB (ponteiros diretos, indireto e duplo indireto) e
/// pastas de um bloco (umas 100 entradas) bastam
/// para o repositório local de pacotes.
pub fn criar_com(
    mib: usize,
    rotulo: &str,
    arquivos: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    if !(1..=128).contains(&mib) {
        return Err(format!("o disco tem de ter de 1 a 128 MiB, não {mib}"));
    }
    if rotulo.len() > 16 {
        return Err(format!("nome de volume longo demais: {rotulo}"));
    }
    let blocos = mib * 1024 * 1024 / BLOCO;
    let inodes = (blocos / 4).next_multiple_of(8).min(BLOCO * 8);
    let blocos_tabela = (inodes * TAMANHO_INODE).div_ceil(BLOCO);
    // Bloco 0: superbloco. 1: descritores de grupo. 2 e 3: mapas de bits.
    let tabela = 4;
    let mut d = Disco {
        img: vec![0u8; blocos * BLOCO],
        tabela,
        proximo_bloco: tabela + blocos_tabela,
        proximo_inode: PRIMEIRO_INODE + 1,
        blocos,
        inodes,
        pastas: 0,
    };

    let mut raiz = std::collections::BTreeMap::new();
    for (caminho, dados) in arquivos {
        let partes: Vec<&str> = caminho.split('/').collect();
        if partes.iter().any(|p| p.is_empty() || p.len() > 255) {
            return Err(format!("caminho inválido para o disco: {caminho}"));
        }
        let mut pasta = &mut raiz;
        for parte in &partes[..partes.len() - 1] {
            let no = pasta
                .entry(parte.to_string())
                .or_insert_with(|| No::Pasta(Default::default()));
            pasta = match no {
                No::Pasta(p) => p,
                No::Arquivo(_) => return Err(format!("{parte} é arquivo e pasta em {caminho}")),
            };
        }
        pasta.insert(
            partes[partes.len() - 1].to_string(),
            No::Arquivo(dados.clone()),
        );
    }

    // lost+found primeiro, como o mke2fs; depois a raiz com o resto.
    d.pasta(INODE_PERDIDOS, INODE_RAIZ, 0o40700, &[])?;
    let mut entradas = vec![(INODE_PERDIDOS, "lost+found".to_string(), 2u8)];
    let mut subpastas = 1;
    for (nome, no) in &raiz {
        let (inode, tipo) = d.gravar(no, INODE_RAIZ)?;
        subpastas += (tipo == 2) as u16;
        entradas.push((inode, nome.clone(), tipo));
    }
    let entradas: Vec<(u32, &str, u8)> = entradas
        .iter()
        .map(|(i, n, t)| (*i, n.as_str(), *t))
        .collect();
    d.pasta_com_ligacoes(INODE_RAIZ, INODE_RAIZ, 0o40755, &entradas, 2 + subpastas)?;

    let usados = d.proximo_bloco;
    let inodes_usados = d.proximo_inode as usize - 1;
    let pastas = d.pastas;
    let mut img = d.img;

    // Superbloco, a 1024 bytes do início.
    let s = &mut img[1024..2048];
    u32_em(s, 0, inodes as u32);
    u32_em(s, 4, blocos as u32);
    u32_em(s, 12, (blocos - usados) as u32);
    u32_em(s, 16, (inodes - inodes_usados) as u32);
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
    s[120..120 + rotulo.len()].copy_from_slice(rotulo.as_bytes());

    // Descritor do único grupo.
    let g = &mut img[BLOCO..BLOCO + 32];
    u32_em(g, 0, 2);
    u32_em(g, 4, 3);
    u32_em(g, 8, tabela as u32);
    u16_em(g, 12, (blocos - usados) as u16);
    u16_em(g, 14, (inodes - inodes_usados) as u16);
    u16_em(g, 16, pastas);

    // Mapas de bits. Os bits depois do fim do disco ficam marcados.
    marcar(&mut img[2 * BLOCO..3 * BLOCO], 0, usados);
    marcar(&mut img[2 * BLOCO..3 * BLOCO], blocos, BLOCO * 8);
    marcar(&mut img[3 * BLOCO..4 * BLOCO], 0, inodes_usados);
    marcar(&mut img[3 * BLOCO..4 * BLOCO], inodes, BLOCO * 8);
    Ok(img)
}

struct Disco {
    img: Vec<u8>,
    tabela: usize,
    proximo_bloco: usize,
    proximo_inode: u32,
    blocos: usize,
    inodes: usize,
    pastas: u16,
}

impl Disco {
    fn bloco(&mut self) -> Result<usize, String> {
        if self.proximo_bloco >= self.blocos {
            return Err("os arquivos não cabem no disco".into());
        }
        self.proximo_bloco += 1;
        Ok(self.proximo_bloco - 1)
    }

    fn inode(&mut self) -> Result<u32, String> {
        if self.proximo_inode as usize > self.inodes {
            return Err("arquivos demais para o disco".into());
        }
        self.proximo_inode += 1;
        Ok(self.proximo_inode - 1)
    }

    fn em_tabela(&self, inode: u32) -> usize {
        self.tabela * BLOCO + (inode as usize - 1) * TAMANHO_INODE
    }

    /// Grava um arquivo ou uma pasta (com o que tem dentro) e devolve o
    /// inode e o tipo da entrada de pasta (1 arquivo, 2 pasta).
    fn gravar(&mut self, no: &No, pai: u32) -> Result<(u32, u8), String> {
        let inode = self.inode()?;
        match no {
            No::Arquivo(dados) => {
                self.arquivo(inode, dados)?;
                Ok((inode, 1))
            }
            No::Pasta(filhos) => {
                let mut entradas = Vec::new();
                let mut subpastas = 0;
                for (nome, filho) in filhos {
                    let (i, t) = self.gravar(filho, inode)?;
                    subpastas += (t == 2) as u16;
                    entradas.push((i, nome.as_str(), t));
                }
                self.pasta_com_ligacoes(inode, pai, 0o40755, &entradas, 2 + subpastas)?;
                Ok((inode, 2))
            }
        }
    }

    fn arquivo(&mut self, inode: u32, dados: &[u8]) -> Result<(), String> {
        let n = dados.len().div_ceil(BLOCO);
        let por_bloco = BLOCO / 4;
        if n > 12 + por_bloco + por_bloco * por_bloco {
            return Err(format!(
                "arquivo grande demais para o disco: {} bytes",
                dados.len()
            ));
        }
        let mut lista = Vec::with_capacity(n);
        for pedaco in dados.chunks(BLOCO) {
            let b = self.bloco()?;
            self.img[b * BLOCO..b * BLOCO + pedaco.len()].copy_from_slice(pedaco);
            lista.push(b as u32);
        }
        let mut setores = n * (BLOCO / 512);
        let i = self.em_tabela(inode);
        u16_em(&mut self.img, i, 0o100644);
        u32_em(&mut self.img, i + 4, dados.len() as u32);
        u16_em(&mut self.img, i + 26, 1);
        for (k, b) in lista.iter().take(12).enumerate() {
            u32_em(&mut self.img, i + 40 + 4 * k, *b);
        }
        if n > 12 {
            let indireto = self.bloco()?;
            for (k, b) in lista[12..].iter().take(por_bloco).enumerate() {
                u32_em(&mut self.img, indireto * BLOCO + 4 * k, *b);
            }
            u32_em(&mut self.img, i + 40 + 4 * 12, indireto as u32);
            setores += BLOCO / 512;
        }
        if n > 12 + por_bloco {
            let duplo = self.bloco()?;
            setores += BLOCO / 512;
            for (k, grupo) in lista[12 + por_bloco..].chunks(por_bloco).enumerate() {
                let indireto = self.bloco()?;
                setores += BLOCO / 512;
                for (j, b) in grupo.iter().enumerate() {
                    u32_em(&mut self.img, indireto * BLOCO + 4 * j, *b);
                }
                u32_em(&mut self.img, duplo * BLOCO + 4 * k, indireto as u32);
            }
            u32_em(&mut self.img, i + 40 + 4 * 13, duplo as u32);
        }
        u32_em(&mut self.img, i + 28, setores as u32);
        Ok(())
    }

    fn pasta(
        &mut self,
        inode: u32,
        pai: u32,
        modo: u16,
        entradas: &[(u32, &str, u8)],
    ) -> Result<(), String> {
        self.pasta_com_ligacoes(inode, pai, modo, entradas, 2)
    }

    /// Uma pasta de um bloco, com "." e "..".
    fn pasta_com_ligacoes(
        &mut self,
        inode: u32,
        pai: u32,
        modo: u16,
        entradas: &[(u32, &str, u8)],
        ligacoes: u16,
    ) -> Result<(), String> {
        let b = self.bloco()?;
        let mut todas = vec![(inode, ".", 2u8), (pai, "..", 2u8)];
        todas.extend_from_slice(entradas);
        let mut pos = 0;
        for (k, (numero, nome, tipo)) in todas.iter().enumerate() {
            let tamanho = (8 + nome.len()).next_multiple_of(4);
            let registro = if k == todas.len() - 1 {
                BLOCO - pos
            } else {
                tamanho
            };
            if pos + tamanho > BLOCO {
                return Err("uma pasta do disco tem entradas demais".into());
            }
            let r = &mut self.img[b * BLOCO..(b + 1) * BLOCO];
            u32_em(r, pos, *numero);
            u16_em(r, pos + 4, registro as u16);
            r[pos + 6] = nome.len() as u8;
            r[pos + 7] = *tipo;
            r[pos + 8..pos + 8 + nome.len()].copy_from_slice(nome.as_bytes());
            pos += registro;
        }
        let i = self.em_tabela(inode);
        u16_em(&mut self.img, i, modo);
        u32_em(&mut self.img, i + 4, BLOCO as u32);
        u16_em(&mut self.img, i + 26, ligacoes);
        u32_em(&mut self.img, i + 28, (BLOCO / 512) as u32);
        u32_em(&mut self.img, i + 40, b as u32);
        self.pastas += 1;
        Ok(())
    }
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
    fn com_arquivos_e2fsck_aceita() {
        let arquivos = vec![
            ("x86_64/indice.toml".to_string(), b"versao = 1\n".to_vec()),
            (
                "x86_64/grande.upa".to_string(),
                (0..200_000u32).map(|i| i as u8).collect(),
            ),
            ("leia.txt".to_string(), Vec::new()),
        ];
        let img = criar_com(8, "upaon-pacotes", &arquivos).unwrap();
        conferir_com_e2fsck(&img);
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
        conferir_com_e2fsck(&criar(32).unwrap());
        // Um arquivo de 6 MiB usa o ponteiro duplo indireto.
        let grande: Vec<u8> = (0..6 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        conferir_com_e2fsck(&criar_com(32, ROTULO, &[("pasta/grande".into(), grande)]).unwrap());
    }

    fn conferir_com_e2fsck(img: &[u8]) {
        let Ok(saida) = std::process::Command::new("e2fsck").arg("-V").output() else {
            return;
        };
        if !saida.status.success() {
            return;
        }
        let caminho = std::env::temp_dir().join(format!(
            "upaon-ext2-{}-{}.img",
            std::process::id(),
            img.len()
        ));
        std::fs::write(&caminho, img).unwrap();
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
