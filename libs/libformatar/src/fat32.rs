//! A partição de boot em FAT32, já com os arquivos (o gerenciador de boot,
//! o núcleo, o initrd e as assinaturas). Os arquivos ficam em clusters
//! seguidos, e as pastas, com os nomes longos (LFN) quando o nome não cabe
//! no 8.3.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::{Destino, SETOR, u16_em, u32_em};

/// Um arquivo para gravar: caminho com `/` e tamanho.
pub struct Arquivo<'a> {
    pub caminho: &'a str,
    pub tamanho: u64,
}

const RESERVADOS: u64 = 32;
const FATS: u64 = 2;
/// 1/1/2026, a data dos arquivos.
const DATA: u16 = ((2026 - 1980) << 9) | (1 << 5) | 1;
const FIM_DA_CORRENTE: u32 = 0x0FFF_FFFF;

/// O tamanho dos clusters e das tabelas.
#[derive(Debug, Clone, Copy)]
struct Medidas {
    setores_por_cluster: u64,
    setores_fat: u64,
    clusters: u64,
}

impl Medidas {
    fn calcular(setores: u64) -> Result<Medidas, String> {
        // O FAT32 pede pelo menos 65525 clusters: o maior cluster (até
        // 4 KiB) que ainda dá isso.
        for spc in [8u64, 4, 2, 1] {
            let estimados = setores.saturating_sub(RESERVADOS) / spc + 2;
            let setores_fat = (estimados * 4).div_ceil(SETOR as u64);
            let dados = setores.saturating_sub(RESERVADOS + FATS * setores_fat);
            let clusters = dados / spc;
            if clusters >= 65_600 {
                return Ok(Medidas {
                    setores_por_cluster: spc,
                    setores_fat,
                    clusters,
                });
            }
        }
        Err(String::from("partição pequena demais para FAT32"))
    }

    fn bytes_cluster(&self) -> u64 {
        self.setores_por_cluster * SETOR as u64
    }

    /// Byte (dentro da partição) onde começa o cluster `c`.
    fn posicao(&self, c: u32) -> u64 {
        (RESERVADOS + FATS * self.setores_fat + (c as u64 - 2) * self.setores_por_cluster)
            * SETOR as u64
    }
}

#[derive(Default)]
struct Pasta {
    pastas: BTreeMap<String, Pasta>,
    /// Nome e índice em `arquivos`.
    arquivos: BTreeMap<String, usize>,
    cluster: u32,
    clusters: u32,
}

/// O nome curto (8.3) e se precisa do nome longo.
fn nome_curto(nome: &str, usados: &mut Vec<[u8; 11]>) -> ([u8; 11], bool) {
    let valido =
        |c: u8| c.is_ascii_uppercase() || c.is_ascii_digit() || b"_-$~!#%&'(){}^@`".contains(&c);
    let maiusculo = nome.to_ascii_uppercase();
    let (base, ext) = match maiusculo.rsplit_once('.') {
        Some((b, e)) => (b, e),
        None => (maiusculo.as_str(), ""),
    };
    if nome.is_ascii()
        && (1..=8).contains(&base.len())
        && ext.len() <= 3
        && base.bytes().all(valido)
        && ext.bytes().all(valido)
    {
        let mut curto = [b' '; 11];
        curto[..base.len()].copy_from_slice(base.as_bytes());
        curto[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
        if !usados.contains(&curto) {
            usados.push(curto);
            return (curto, maiusculo != nome);
        }
    }
    let limpar =
        |t: &str, n: usize| -> Vec<u8> { t.bytes().filter(|c| valido(*c)).take(n).collect() };
    let base = limpar(base, 6);
    let ext = limpar(ext, 3);
    for numero in 1..100_000u32 {
        let sufixo = alloc::format!("~{numero}");
        let corte = base.len().min(8 - sufixo.len());
        let mut curto = [b' '; 11];
        curto[..corte].copy_from_slice(&base[..corte]);
        curto[corte..corte + sufixo.len()].copy_from_slice(sufixo.as_bytes());
        curto[8..8 + ext.len()].copy_from_slice(&ext);
        if !usados.contains(&curto) {
            usados.push(curto);
            return (curto, true);
        }
    }
    ([b'_'; 11], true)
}

fn soma_do_nome(curto: &[u8; 11]) -> u8 {
    curto.iter().fold(0u8, |s, &c| {
        ((s & 1) << 7).wrapping_add(s >> 1).wrapping_add(c)
    })
}

/// Entradas de pasta de um nome: as do nome longo (se precisar) e a curta.
fn entradas(
    nome: &str,
    curto: [u8; 11],
    longo: bool,
    atributo: u8,
    cluster: u32,
    tamanho: u32,
) -> Vec<u8> {
    let mut saida = Vec::new();
    if longo {
        let mut letras: Vec<u16> = nome.encode_utf16().collect();
        letras.push(0);
        while !letras.len().is_multiple_of(13) {
            letras.push(0xFFFF);
        }
        let pedacos: Vec<&[u16]> = letras.chunks(13).collect();
        let soma = soma_do_nome(&curto);
        for (i, pedaco) in pedacos.iter().enumerate().rev() {
            let mut e = [0u8; 32];
            e[0] = (i as u8 + 1) | if i == pedacos.len() - 1 { 0x40 } else { 0 };
            e[11] = 0x0F;
            e[13] = soma;
            let posicoes = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
            for (c, p) in pedaco.iter().zip(posicoes) {
                e[p..p + 2].copy_from_slice(&c.to_le_bytes());
            }
            saida.extend_from_slice(&e);
        }
    }
    saida.extend_from_slice(&entrada_curta(curto, atributo, cluster, tamanho));
    saida
}

fn entrada_curta(curto: [u8; 11], atributo: u8, cluster: u32, tamanho: u32) -> [u8; 32] {
    let mut e = [0u8; 32];
    e[..11].copy_from_slice(&curto);
    e[11] = atributo;
    u16_em(&mut e, 16, DATA);
    u16_em(&mut e, 18, DATA);
    u16_em(&mut e, 20, (cluster >> 16) as u16);
    u16_em(&mut e, 24, DATA);
    u16_em(&mut e, 26, cluster as u16);
    u32_em(&mut e, 28, tamanho);
    e
}

/// Quantas entradas de 32 bytes um nome ocupa.
fn tamanho_nome(nome: &str, curto: bool) -> u64 {
    if curto {
        1
    } else {
        (nome.encode_utf16().count() as u64 + 1).div_ceil(13) + 1
    }
}

fn precisa_longo(nome: &str) -> bool {
    let mut usados = Vec::new();
    nome_curto(nome, &mut usados).1
}

/// Distribui os clusters das pastas e dos arquivos, em profundidade.
fn distribuir(
    pasta: &mut Pasta,
    raiz: bool,
    arquivos: &[Arquivo],
    proximo: &mut u32,
    clusters_arquivo: &mut [u32],
    m: &Medidas,
) {
    let mut quantas = if raiz { 1 } else { 2 }; // rótulo, ou "." e ".."
    for nome in pasta.pastas.keys().chain(pasta.arquivos.keys()) {
        quantas += tamanho_nome(nome, !precisa_longo(nome)) + 2; // folga para um ~N
    }
    pasta.clusters = (quantas * 32).div_ceil(m.bytes_cluster()).max(1) as u32;
    pasta.cluster = *proximo;
    *proximo += pasta.clusters;
    for &i in pasta.arquivos.values() {
        let n = arquivos[i].tamanho.div_ceil(m.bytes_cluster()) as u32;
        if n > 0 {
            clusters_arquivo[i] = *proximo;
            *proximo += n;
        }
    }
    for filha in pasta.pastas.values_mut() {
        distribuir(filha, false, arquivos, proximo, clusters_arquivo, m);
    }
}

/// O que `conteudos` precisa além da pasta.
struct Contexto<'a> {
    rotulo: &'a [u8; 11],
    arquivos: &'a [Arquivo<'a>],
    clusters_arquivo: &'a [u32],
    medidas: Medidas,
}

/// Monta o conteúdo de cada pasta (cluster, bytes).
fn conteudos(pasta: &Pasta, pai: u32, raiz: bool, c: &Contexto, saida: &mut Vec<(u32, Vec<u8>)>) {
    let mut bytes = Vec::new();
    let mut usados = Vec::new();
    if raiz {
        bytes.extend_from_slice(&entrada_curta(*c.rotulo, 0x08, 0, 0));
    } else {
        let mut ponto = [b' '; 11];
        ponto[0] = b'.';
        bytes.extend_from_slice(&entrada_curta(ponto, 0x10, pasta.cluster, 0));
        ponto[1] = b'.';
        bytes.extend_from_slice(&entrada_curta(ponto, 0x10, pai, 0));
    }
    for (nome, filha) in &pasta.pastas {
        let (curto, longo) = nome_curto(nome, &mut usados);
        bytes.extend(entradas(nome, curto, longo, 0x10, filha.cluster, 0));
    }
    for (nome, &i) in &pasta.arquivos {
        let (curto, longo) = nome_curto(nome, &mut usados);
        bytes.extend(entradas(
            nome,
            curto,
            longo,
            0x20,
            c.clusters_arquivo[i],
            c.arquivos[i].tamanho as u32,
        ));
    }
    bytes.resize(
        (pasta.clusters as u64 * c.medidas.bytes_cluster()) as usize,
        0,
    );
    saida.push((pasta.cluster, bytes));
    let eu = if raiz { 0 } else { pasta.cluster };
    for filha in pasta.pastas.values() {
        conteudos(filha, eu, false, c, saida);
    }
}

/// Correntes de clusters de cada pasta (as que começam em `cluster`).
fn correntes_das_pastas(pasta: &Pasta, saida: &mut Vec<(u32, u32)>) {
    saida.push((pasta.cluster, pasta.clusters));
    for filha in pasta.pastas.values() {
        correntes_das_pastas(filha, saida);
    }
}

/// Enche o espaço com os bytes do arquivo `i` a partir de uma posição.
pub type Leitor<'a> = dyn FnMut(usize, u64, &mut [u8]) -> Result<(), String> + 'a;

/// Formata uma partição de `setores` setores, que começa no setor
/// `oculto` do disco, com os `arquivos`. `ler(i, posicao, espaco)` enche
/// `espaco` com os bytes do arquivo `i` a partir de `posicao`.
pub fn formatar(
    destino: &mut dyn Destino,
    setores: u64,
    oculto: u64,
    rotulo: &[u8; 11],
    volume: u32,
    arquivos: &[Arquivo],
    ler: &mut Leitor,
) -> Result<(), String> {
    let m = Medidas::calcular(setores)?;

    // A árvore de pastas.
    let mut raiz = Pasta::default();
    for (i, a) in arquivos.iter().enumerate() {
        let partes: Vec<&str> = a.caminho.split('/').collect();
        if partes
            .iter()
            .any(|p| p.is_empty() || p.chars().count() > 255)
            || a.tamanho > u32::MAX as u64
        {
            return Err(alloc::format!("caminho inválido para o FAT: {}", a.caminho));
        }
        let mut pasta = &mut raiz;
        for parte in &partes[..partes.len() - 1] {
            pasta = pasta.pastas.entry(parte.to_string()).or_default();
        }
        pasta
            .arquivos
            .insert(partes[partes.len() - 1].to_string(), i);
    }
    let mut proximo = 2u32;
    let mut clusters_arquivo = vec![0u32; arquivos.len()];
    distribuir(
        &mut raiz,
        true,
        arquivos,
        &mut proximo,
        &mut clusters_arquivo,
        &m,
    );
    if proximo as u64 - 2 > m.clusters {
        return Err(String::from("os arquivos não cabem na partição de boot"));
    }

    // A tabela de alocação: cada corrente em clusters seguidos.
    let mut fat = vec![0u32; proximo as usize];
    fat[0] = 0x0FFF_FFF8;
    fat[1] = FIM_DA_CORRENTE;
    let mut correntes = Vec::new();
    correntes_das_pastas(&raiz, &mut correntes);
    for (i, a) in arquivos.iter().enumerate() {
        if clusters_arquivo[i] != 0 {
            correntes.push((
                clusters_arquivo[i],
                a.tamanho.div_ceil(m.bytes_cluster()) as u32,
            ));
        }
    }
    for (inicio, quantos) in correntes {
        for c in inicio..inicio + quantos {
            fat[c as usize] = if c == inicio + quantos - 1 {
                FIM_DA_CORRENTE
            } else {
                c + 1
            };
        }
    }
    let mut fat_bytes: Vec<u8> = fat.iter().flat_map(|c| c.to_le_bytes()).collect();
    fat_bytes.resize(fat_bytes.len().next_multiple_of(SETOR), 0);

    // Setor de boot, FSInfo e as cópias (setores 6 e 7).
    let mut boot = [0u8; SETOR];
    boot[..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    boot[3..11].copy_from_slice(b"UPAON   ");
    u16_em(&mut boot, 11, SETOR as u16);
    boot[13] = m.setores_por_cluster as u8;
    u16_em(&mut boot, 14, RESERVADOS as u16);
    boot[16] = FATS as u8;
    boot[21] = 0xF8;
    u16_em(&mut boot, 24, 63);
    u16_em(&mut boot, 26, 255);
    u32_em(&mut boot, 28, oculto as u32);
    u32_em(&mut boot, 32, setores as u32);
    u32_em(&mut boot, 36, m.setores_fat as u32);
    u32_em(&mut boot, 44, raiz.cluster);
    u16_em(&mut boot, 48, 1);
    u16_em(&mut boot, 50, 6);
    boot[64] = 0x80;
    boot[66] = 0x29;
    u32_em(&mut boot, 67, volume);
    boot[71..82].copy_from_slice(rotulo);
    boot[82..90].copy_from_slice(b"FAT32   ");
    boot[510] = 0x55;
    boot[511] = 0xAA;
    let mut info = [0u8; SETOR];
    u32_em(&mut info, 0, 0x4161_5252);
    u32_em(&mut info, 484, 0x6141_7272);
    u32_em(&mut info, 488, (m.clusters - (proximo as u64 - 2)) as u32);
    u32_em(&mut info, 492, proximo);
    u32_em(&mut info, 508, 0xAA55_0000);
    let mut reservados = vec![0u8; RESERVADOS as usize * SETOR];
    for base in [0, 6 * SETOR] {
        reservados[base..base + SETOR].copy_from_slice(&boot);
        reservados[base + SETOR..base + 2 * SETOR].copy_from_slice(&info);
    }
    destino.escrever(0, &reservados)?;

    // As duas tabelas: a parte usada e o resto em zeros.
    for copia in 0..FATS {
        let inicio = (RESERVADOS + copia * m.setores_fat) * SETOR as u64;
        destino.escrever(inicio, &fat_bytes)?;
        crate::zerar(
            destino,
            inicio + fat_bytes.len() as u64,
            inicio + m.setores_fat * SETOR as u64,
        )?;
    }

    // As pastas e os arquivos.
    let mut pastas = Vec::new();
    let contexto = Contexto {
        rotulo,
        arquivos,
        clusters_arquivo: &clusters_arquivo,
        medidas: m,
    };
    conteudos(&raiz, 0, true, &contexto, &mut pastas);
    for (cluster, bytes) in pastas {
        destino.escrever(m.posicao(cluster), &bytes)?;
    }
    let mut espaco = vec![0u8; 64 * 1024];
    for (i, a) in arquivos.iter().enumerate() {
        let mut feito = 0u64;
        while feito < a.tamanho {
            let n = (a.tamanho - feito).min(espaco.len() as u64) as usize;
            ler(i, feito, &mut espaco[..n])?;
            let completo = n.next_multiple_of(SETOR);
            espaco[n..completo].fill(0);
            destino.escrever(m.posicao(clusters_arquivo[i]) + feito, &espaco[..completo])?;
            feito += n as u64;
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::{Cursor, Read};

    #[test]
    fn os_arquivos_voltam_iguais() {
        let setores = 256 * 2048u64;
        let conteudos: Vec<(&str, Vec<u8>)> = vec![
            (
                "EFI/BOOT/BOOTX64.EFI",
                (0..300_000u32).map(|i| i as u8).collect(),
            ),
            ("boot/arranque.toml", b"espera = 3\n".to_vec()),
            (
                "boot/nucleo.elf",
                (0..5_000_000u32).map(|i| (i * 7) as u8).collect(),
            ),
            ("boot/limine/limine.conf", b"timeout: 0\n".to_vec()),
            ("boot/um nome bem comprido de arquivo.txt", b"ok".to_vec()),
            ("boot/vazio", Vec::new()),
        ];
        let arquivos: Vec<Arquivo> = conteudos
            .iter()
            .map(|(c, d)| Arquivo {
                caminho: c,
                tamanho: d.len() as u64,
            })
            .collect();
        let mut imagem = vec![0u8; setores as usize * SETOR];
        formatar(
            &mut imagem,
            setores,
            2048,
            b"UPAON EFI  ",
            0x1234_5678,
            &arquivos,
            &mut |i, posicao, espaco| {
                let d = &conteudos[i].1;
                espaco.copy_from_slice(&d[posicao as usize..posicao as usize + espaco.len()]);
                Ok(())
            },
        )
        .unwrap();
        let fs = fatfs::FileSystem::new(Cursor::new(imagem), fatfs::FsOptions::new()).unwrap();
        assert_eq!(fs.fat_type(), fatfs::FatType::Fat32);
        assert_eq!(fs.volume_label().trim(), "UPAON EFI");
        for (caminho, dados) in &conteudos {
            let mut lido = Vec::new();
            fs.root_dir()
                .open_file(caminho)
                .unwrap()
                .read_to_end(&mut lido)
                .unwrap();
            assert_eq!(&lido, dados, "{caminho}");
        }
        let boot = fs.root_dir().open_dir("boot").unwrap();
        let nomes: Vec<String> = boot.iter().map(|e| e.unwrap().file_name()).collect();
        assert!(nomes.contains(&"arranque.toml".to_string()), "{nomes:?}");
        assert!(nomes.contains(&"limine".to_string()), "{nomes:?}");
    }

    #[test]
    fn nomes_curtos() {
        let mut usados = Vec::new();
        assert_eq!(
            nome_curto("BOOTX64.EFI", &mut usados),
            (*b"BOOTX64 EFI", false)
        );
        assert_eq!(nome_curto("boot", &mut usados), (*b"BOOT       ", true));
        assert_eq!(
            nome_curto("arranque.toml", &mut usados),
            (*b"ARRANQ~1TOM", true)
        );
        assert_eq!(
            nome_curto("arranque.tomb", &mut usados),
            (*b"ARRANQ~2TOM", true)
        );
    }
}
