//! Fonte de 8x8 pontos (crate `font8x8`, domínio público), com o latim
//! básico e os acentos do português.

use font8x8::legacy::{BASIC_LEGACY, LATIN_LEGACY};

/// Desenho de 8 linhas de uma letra; cada bit é um ponto, o bit 0 à esquerda.
pub fn desenho(c: char) -> [u8; 8] {
    let codigo = c as u32;
    match codigo {
        0x20..=0x7E => BASIC_LEGACY[codigo as usize],
        0xA0..=0xFF => LATIN_LEGACY[(codigo - 0xA0) as usize],
        _ => BASIC_LEGACY[b'?' as usize],
    }
}
