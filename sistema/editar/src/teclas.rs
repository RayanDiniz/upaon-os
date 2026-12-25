//! Lê as teclas do console no modo cru e junta as sequências do terminal
//! (`ESC [ A` é a seta para cima, por exemplo).

use alloc::collections::VecDeque;

use libupaon::abi::descritor;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tecla {
    Letra(char),
    /// Ctrl com uma letra, em minúscula (Ctrl+S = `Ctrl(b's')`).
    Ctrl(u8),
    Enter,
    Apagar,
    Delete,
    Esc,
    Cima,
    Baixo,
    Esquerda,
    Direita,
    Inicio,
    Fim,
    /// Uma sequência que o editor não usa.
    Nada,
}

pub struct Leitor {
    bytes: VecDeque<u8>,
    ultimo_foi_cr: bool,
}

impl Leitor {
    pub fn novo() -> Self {
        Self {
            bytes: VecDeque::new(),
            ultimo_foi_cr: false,
        }
    }

    /// Espera chegar pelo menos um byte. `false` no fim da entrada.
    fn encher(&mut self) -> bool {
        let mut espaco = [0u8; 64];
        match libupaon::ler(descritor::ENTRADA, &mut espaco) {
            Ok(0) | Err(_) => false,
            Ok(n) => {
                self.bytes.extend(&espaco[..n]);
                true
            }
        }
    }

    fn byte(&mut self) -> Option<u8> {
        if self.bytes.is_empty() && !self.encher() {
            return None;
        }
        self.bytes.pop_front()
    }

    /// A próxima tecla. `None` no fim da entrada.
    pub fn proxima(&mut self) -> Option<Tecla> {
        let byte = self.byte()?;
        let era_cr = self.ultimo_foi_cr;
        self.ultimo_foi_cr = byte == b'\r';
        Some(match byte {
            b'\n' if era_cr => Tecla::Nada, // "\r\n" é um Enter só
            b'\r' | b'\n' => Tecla::Enter,
            0x08 | 0x7f => Tecla::Apagar,
            0x1b => self.sequencia(),
            0x01..=0x1a => Tecla::Ctrl(byte + b'a' - 1),
            0x20..=0x7e => Tecla::Letra(byte as char),
            0x80..=0xff => self.letra_utf8(byte),
            _ => Tecla::Nada,
        })
    }

    /// Depois de um ESC. Um ESC sozinho (sem nada logo atrás) é a tecla Esc.
    fn sequencia(&mut self) -> Tecla {
        match self.bytes.front() {
            Some(b'[') | Some(b'O') => {}
            _ => return Tecla::Esc,
        }
        self.bytes.pop_front();
        let mut numero = 0u32;
        loop {
            let Some(b) = self.byte() else {
                return Tecla::Nada;
            };
            match b {
                b'0'..=b'9' => numero = numero * 10 + (b - b'0') as u32,
                b';' => numero = 0,
                b'A' => return Tecla::Cima,
                b'B' => return Tecla::Baixo,
                b'C' => return Tecla::Direita,
                b'D' => return Tecla::Esquerda,
                b'H' => return Tecla::Inicio,
                b'F' => return Tecla::Fim,
                b'~' => {
                    return match numero {
                        1 | 7 => Tecla::Inicio,
                        4 | 8 => Tecla::Fim,
                        3 => Tecla::Delete,
                        _ => Tecla::Nada,
                    };
                }
                _ => return Tecla::Nada,
            }
        }
    }

    /// Junta os bytes de uma letra com acento (UTF-8).
    fn letra_utf8(&mut self, primeiro: u8) -> Tecla {
        let tamanho = match primeiro {
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return Tecla::Nada,
        };
        let mut bytes = [primeiro, 0, 0, 0];
        for b in bytes.iter_mut().take(tamanho).skip(1) {
            match self.byte() {
                Some(x) => *b = x,
                None => return Tecla::Nada,
            }
        }
        match core::str::from_utf8(&bytes[..tamanho]) {
            Ok(s) => s.chars().next().map_or(Tecla::Nada, Tecla::Letra),
            Err(_) => Tecla::Nada,
        }
    }
}
