//! Armazenamento: discos de blocos (virtio-blk, SATA, NVMe; cartão SD e
//! eMMC nos aparelhos reais). Cada disco ganha um nome, `disco0`,
//! `disco1`... na ordem em que foi achado, e cada partição de uma tabela
//! GPT vira um disco também, com o número da partição: `disco1p2` (Etapa
//! 11, para o instalador e os discos de PCs).

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use crate::trava::Trava;

pub const TAMANHO_SETOR: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDisco {
    /// O tamanho não é múltiplo de um setor.
    TamanhoInvalido,
    /// Passa do fim do disco.
    ForaDoDisco,
    SoLeitura,
    /// O disco não respondeu a tempo.
    SemResposta,
    /// O disco respondeu que deu erro.
    Falhou,
}

pub trait Disco: Send + Sync {
    /// Tamanho em setores de 512 bytes.
    fn setores(&self) -> u64;
    fn so_leitura(&self) -> bool;
    /// Lê a partir do `setor`; o tamanho de `destino` é múltiplo de 512.
    fn ler(&self, setor: u64, destino: &mut [u8]) -> Result<(), ErroDisco>;
    fn escrever(&self, setor: u64, origem: &[u8]) -> Result<(), ErroDisco>;
    /// Pede ao disco para gravar o que guardou em cache.
    fn descarregar(&self) -> Result<(), ErroDisco>;
}

/// Uma partição: um pedaço de um disco, visto como um disco inteiro.
struct Particao {
    disco: Arc<dyn Disco>,
    inicio: u64,
    setores: u64,
}

impl Particao {
    fn conferir(&self, setor: u64, bytes: usize) -> Result<u64, ErroDisco> {
        if !bytes.is_multiple_of(TAMANHO_SETOR) {
            return Err(ErroDisco::TamanhoInvalido);
        }
        let quantos = (bytes / TAMANHO_SETOR) as u64;
        if setor
            .checked_add(quantos)
            .is_none_or(|fim| fim > self.setores)
        {
            return Err(ErroDisco::ForaDoDisco);
        }
        Ok(self.inicio + setor)
    }
}

impl Disco for Particao {
    fn setores(&self) -> u64 {
        self.setores
    }
    fn so_leitura(&self) -> bool {
        self.disco.so_leitura()
    }
    fn ler(&self, setor: u64, destino: &mut [u8]) -> Result<(), ErroDisco> {
        let setor = self.conferir(setor, destino.len())?;
        self.disco.ler(setor, destino)
    }
    fn escrever(&self, setor: u64, origem: &[u8]) -> Result<(), ErroDisco> {
        let setor = self.conferir(setor, origem.len())?;
        self.disco.escrever(setor, origem)
    }
    fn descarregar(&self) -> Result<(), ErroDisco> {
        self.disco.descarregar()
    }
}

struct Registro {
    nome: String,
    disco: Arc<dyn Disco>,
    /// O nome do disco inteiro, numa partição.
    de: Option<String>,
}

static DISCOS: Trava<Vec<Registro>> = Trava::new(Vec::new());

/// Guarda um disco novo, com as partições dele, e devolve o nome.
pub fn registrar(disco: Arc<dyn Disco>) -> String {
    let nome = {
        let mut discos = DISCOS.pegar();
        let inteiros = discos.iter().filter(|r| r.de.is_none()).count();
        let nome = format!("disco{inteiros}");
        discos.push(Registro {
            nome: nome.clone(),
            disco: disco.clone(),
            de: None,
        });
        nome
    };
    registrar_particoes(&nome, &disco);
    nome
}

/// Lê a tabela GPT do disco e guarda as partições.
fn registrar_particoes(nome: &str, disco: &Arc<dyn Disco>) {
    let particoes = ler_gpt(disco.as_ref());
    if particoes.is_empty() {
        return;
    }
    let mut discos = DISCOS.pegar();
    for (numero, inicio, setores) in particoes {
        discos.push(Registro {
            nome: format!("{nome}p{numero}"),
            disco: Arc::new(Particao {
                disco: disco.clone(),
                inicio,
                setores,
            }),
            de: Some(String::from(nome)),
        });
    }
}

/// Lê a tabela de partições de novo (o instalador acabou de gravar uma).
/// As partições antigas saem da lista; quem já abriu uma continua com ela.
pub fn reler_particoes(nome: &str) {
    let Some(disco) = achar(nome) else {
        return;
    };
    DISCOS.pegar().retain(|r| r.de.as_deref() != Some(nome));
    registrar_particoes(nome, &disco);
}

/// CRC-32 (o do zip e da GPT).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn u32_de(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

fn u64_de(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

/// As partições da GPT (número, primeiro setor, tamanho em setores). Vazio
/// se o disco não tem GPT ou se o cabeçalho não confere.
fn ler_gpt(disco: &dyn Disco) -> Vec<(u32, u64, u64)> {
    let mut cabecalho = [0u8; TAMANHO_SETOR];
    if disco.setores() < 34 || disco.ler(1, &mut cabecalho).is_err() {
        return Vec::new();
    }
    if &cabecalho[..8] != b"EFI PART" {
        return Vec::new();
    }
    let tamanho = u32_de(&cabecalho, 12) as usize;
    if !(92..=TAMANHO_SETOR).contains(&tamanho) {
        return Vec::new();
    }
    let mut conferir = cabecalho;
    conferir[16..20].fill(0);
    if crc32(&conferir[..tamanho]) != u32_de(&cabecalho, 16) {
        return Vec::new();
    }
    let lba = u64_de(&cabecalho, 72);
    let quantas = u32_de(&cabecalho, 80) as usize;
    let tamanho_entrada = u32_de(&cabecalho, 84) as usize;
    if !(128..=1024).contains(&tamanho_entrada) || quantas == 0 || quantas > 1024 {
        return Vec::new();
    }
    let bytes = (quantas * tamanho_entrada).next_multiple_of(TAMANHO_SETOR);
    let mut tabela = vec![0u8; bytes];
    if disco.ler(lba, &mut tabela).is_err() {
        return Vec::new();
    }
    if crc32(&tabela[..quantas * tamanho_entrada]) != u32_de(&cabecalho, 88) {
        return Vec::new();
    }
    let mut particoes = Vec::new();
    for (i, entrada) in tabela.chunks(tamanho_entrada).take(quantas).enumerate() {
        if entrada[..16].iter().all(|&b| b == 0) {
            continue;
        }
        let (primeiro, ultimo) = (u64_de(entrada, 32), u64_de(entrada, 40));
        if primeiro == 0 || ultimo < primeiro || ultimo >= disco.setores() {
            continue;
        }
        particoes.push((i as u32 + 1, primeiro, ultimo - primeiro + 1));
    }
    particoes
}

pub fn achar(nome: &str) -> Option<Arc<dyn Disco>> {
    DISCOS
        .pegar()
        .iter()
        .find(|r| r.nome == nome)
        .map(|r| r.disco.clone())
}

/// Os discos e as partições, com o nome de cada um.
pub fn listar() -> Vec<(String, Arc<dyn Disco>)> {
    DISCOS
        .pegar()
        .iter()
        .map(|r| (r.nome.clone(), r.disco.clone()))
        .collect()
}

/// Se o nome é de um disco inteiro (não de uma partição).
pub fn e_inteiro(nome: &str) -> bool {
    DISCOS
        .pegar()
        .iter()
        .any(|r| r.nome == nome && r.de.is_none())
}

/// Pede a todos os discos para gravar o cache (antes de desligar).
pub fn descarregar_todos() {
    let inteiros: Vec<Arc<dyn Disco>> = DISCOS
        .pegar()
        .iter()
        .filter(|r| r.de.is_none())
        .map(|r| r.disco.clone())
        .collect();
    for disco in inteiros {
        let _ = disco.descarregar();
    }
}
