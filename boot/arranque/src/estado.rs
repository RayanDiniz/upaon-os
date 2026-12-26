//! A contagem das tentativas de boot, numa variável UEFI (`UpaonPartida`),
//! para voltar sozinho para a geração anterior quando uma geração não liga.
//!
//! A cada boot de uma geração, o gerenciador grava qual foi, quantas vezes
//! seguidas ela foi tentada e um número sorteado (o id do boot), que vai
//! na linha de comando do núcleo (`partida=<id>`). Quando o sistema chega
//! ao `farol`, ele grava o id em `/sistema/partida-ok` no disco. No boot
//! seguinte, se o id bate, o último boot deu certo e a contagem zera.

use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::{cstr16, guid};

const FORNECEDOR: VariableVendor = VariableVendor(guid!("6f75a1e2-7a1b-4d3c-9e5f-5550414f4e01"));

/// Quantos boots seguidos sem chegar ao `farol` antes de voltar.
pub const MAXIMO_TENTATIVAS: u32 = 3;

#[derive(Clone, Copy, Default)]
pub struct Estado {
    /// A geração ligada da última vez (0: a imagem de boot).
    pub ultima: u32,
    /// Quantos boots seguidos dela não chegaram ao `farol`.
    pub tentativas: u32,
    pub id: u64,
    /// A geração que não ligou `MAXIMO_TENTATIVAS` vezes (0: nenhuma).
    pub defeito: u32,
}

impl Estado {
    pub fn ler() -> Estado {
        let mut bytes = [0u8; 20];
        match runtime::get_variable(cstr16!("UpaonPartida"), &FORNECEDOR, &mut bytes) {
            Ok((lidos, _)) if lidos.len() == 20 => Estado {
                ultima: u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
                tentativas: u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
                id: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
                defeito: u32::from_le_bytes(bytes[16..20].try_into().unwrap()),
            },
            _ => Estado::default(),
        }
    }

    pub fn gravar(&self) {
        let mut bytes = [0u8; 20];
        bytes[0..4].copy_from_slice(&self.ultima.to_le_bytes());
        bytes[4..8].copy_from_slice(&self.tentativas.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.id.to_le_bytes());
        bytes[16..20].copy_from_slice(&self.defeito.to_le_bytes());
        let _ = runtime::set_variable(
            cstr16!("UpaonPartida"),
            &FORNECEDOR,
            VariableAttributes::NON_VOLATILE | VariableAttributes::BOOTSERVICE_ACCESS,
            &bytes,
        );
    }
}
