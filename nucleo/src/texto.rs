//! Textos de tamanho fixo, que não precisam do heap. Servem para guardar
//! nomes lidos do hardware e para montar a mensagem da tela de erro mesmo
//! quando o heap é o que falhou.

use core::fmt;

/// Texto curto guardado por valor (até 64 bytes).
#[derive(Clone, Copy)]
pub struct Rotulo {
    bytes: [u8; 64],
    tamanho: usize,
}

impl Rotulo {
    pub const fn vazio() -> Self {
        Self {
            bytes: [0; 64],
            tamanho: 0,
        }
    }

    /// Copia o texto, cortando no fim de uma letra se não couber.
    pub fn de(texto: &str) -> Self {
        let mut rotulo = Self::vazio();
        let mut fim = texto.len().min(rotulo.bytes.len());
        while !texto.is_char_boundary(fim) {
            fim -= 1;
        }
        rotulo.bytes[..fim].copy_from_slice(&texto.as_bytes()[..fim]);
        rotulo.tamanho = fim;
        rotulo
    }

    pub fn como_str(&self) -> &str {
        // SEGURANÇA: `de` só copia texto UTF-8 cortado no fim de uma letra.
        unsafe { core::str::from_utf8_unchecked(&self.bytes[..self.tamanho]) }
    }
}

impl fmt::Display for Rotulo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.como_str())
    }
}

/// Destino de `write!` com espaço fixo. O que não cabe é descartado.
pub struct TextoFixo<const N: usize> {
    bytes: [u8; N],
    tamanho: usize,
}

impl<const N: usize> TextoFixo<N> {
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            tamanho: 0,
        }
    }

    pub fn como_str(&self) -> &str {
        // SEGURANÇA: `write_str` só copia texto UTF-8 cortado no fim de uma letra.
        unsafe { core::str::from_utf8_unchecked(&self.bytes[..self.tamanho]) }
    }
}

impl<const N: usize> fmt::Write for TextoFixo<N> {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        let espaco = N - self.tamanho;
        let mut fim = texto.len().min(espaco);
        while !texto.is_char_boundary(fim) {
            fim -= 1;
        }
        self.bytes[self.tamanho..self.tamanho + fim].copy_from_slice(&texto.as_bytes()[..fim]);
        self.tamanho += fim;
        Ok(())
    }
}
