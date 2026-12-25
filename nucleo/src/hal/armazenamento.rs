//! Armazenamento: discos de blocos (virtio-blk hoje; cartão SD e eMMC nos
//! aparelhos reais). Cada disco ganha um nome, `disco0`, `disco1`... na
//! ordem em que foi achado.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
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

static DISCOS: Trava<Vec<(String, Arc<dyn Disco>)>> = Trava::new(Vec::new());

/// Guarda um disco novo e devolve o nome dele.
pub fn registrar(disco: Arc<dyn Disco>) -> String {
    let mut discos = DISCOS.pegar();
    let nome = format!("disco{}", discos.len());
    discos.push((nome.clone(), disco));
    nome
}

pub fn achar(nome: &str) -> Option<Arc<dyn Disco>> {
    DISCOS
        .pegar()
        .iter()
        .find(|(n, _)| n == nome)
        .map(|(_, d)| d.clone())
}

/// Os discos, com o nome de cada um.
pub fn listar() -> Vec<(String, Arc<dyn Disco>)> {
    DISCOS.pegar().clone()
}

/// Pede a todos os discos para gravar o cache (antes de desligar).
pub fn descarregar_todos() {
    for (_, disco) in listar() {
        let _ = disco.descarregar();
    }
}
