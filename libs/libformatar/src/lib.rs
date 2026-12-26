//! O que o instalador do Upaon grava num disco vazio (Etapa 11):
//!
//! - [`gpt`]: a tabela de partições GPT (com o MBR de proteção);
//! - [`fat32`]: a partição de boot, em FAT32, que o UEFI lê;
//! - [`ext2`]: um `ext2` vazio, do tamanho que for, para os discos de
//!   dados e de pacotes.
//!
//! Não depende do Upaon (nem de `std`): quem chama entrega um [`Destino`]
//! (no Upaon, um disco de `/disp`), e os testes rodam no computador, com o
//! `e2fsck` e o crate `fatfs` conferindo o resultado.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;

pub mod ext2;
pub mod fat32;
pub mod gpt;

pub const SETOR: usize = 512;

/// Onde o que é formatado vai parar: um disco, uma partição ou, nos
/// testes, um `Vec`.
pub trait Destino {
    /// Escreve `dados` a partir do byte `posicao`. Os dois são múltiplos
    /// de [`SETOR`].
    fn escrever(&mut self, posicao: u64, dados: &[u8]) -> Result<(), String>;
}

impl Destino for Vec<u8> {
    fn escrever(&mut self, posicao: u64, dados: &[u8]) -> Result<(), String> {
        let inicio = posicao as usize;
        let fim = inicio + dados.len();
        if fim > self.len() {
            return Err(String::from("passou do fim da imagem"));
        }
        self[inicio..fim].copy_from_slice(dados);
        Ok(())
    }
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

fn u16_em(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}

fn u32_em(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

fn u64_em(b: &mut [u8], i: usize, v: u64) {
    b[i..i + 8].copy_from_slice(&v.to_le_bytes());
}

/// Escreve zeros de `inicio` até `fim` (bytes, múltiplos de [`SETOR`]),
/// em pedaços de 64 KiB.
pub fn zerar(destino: &mut dyn Destino, inicio: u64, fim: u64) -> Result<(), String> {
    let zeros = alloc::vec![0u8; 64 * 1024];
    let mut posicao = inicio;
    while posicao < fim {
        let n = (fim - posicao).min(zeros.len() as u64) as usize;
        destino.escrever(posicao, &zeros[..n])?;
        posicao += n as u64;
    }
    Ok(())
}
