//! Teclado PS/2 (o do QEMU e de muitos PCs), com o conjunto de códigos 1
//! e o mapa de teclas americano. O layout ABNT2 entra depois.
//!
//! Ctrl com uma letra vira o código de controle (Ctrl+S = 0x13), e as
//! setas, Home, End e Delete viram as mesmas sequências que um terminal
//! manda pela serial (`ESC [ A`...), para os programas tratarem igual.

use core::sync::atomic::{AtomicBool, Ordering};

use super::porta::ler_u8;

static SHIFT: AtomicBool = AtomicBool::new(false);
static CTRL: AtomicBool = AtomicBool::new(false);
/// O último código foi 0xE0 (tecla estendida: setas, Ctrl da direita...).
static ESTENDIDA: AtomicBool = AtomicBool::new(false);

pub fn iniciar() {
    // Esvazia o que tiver sobrado no controlador.
    // SEGURANÇA: 0x64 é o estado e 0x60 os dados do controlador de teclado.
    unsafe {
        while ler_u8(0x64) & 0x01 != 0 {
            let _ = ler_u8(0x60);
        }
    }
}

/// Lê o código da tecla e põe o caractere na fila de entrada.
pub fn ao_receber() {
    // SEGURANÇA: porta de dados do controlador de teclado.
    let codigo = unsafe { ler_u8(0x60) };
    if codigo == 0xE0 {
        ESTENDIDA.store(true, Ordering::Relaxed);
        return;
    }
    let estendida = ESTENDIDA.swap(false, Ordering::Relaxed);
    match codigo {
        0x2A | 0x36 if !estendida => SHIFT.store(true, Ordering::Relaxed),
        0xAA | 0xB6 if !estendida => SHIFT.store(false, Ordering::Relaxed),
        0x1D => CTRL.store(true, Ordering::Relaxed),
        0x9D => CTRL.store(false, Ordering::Relaxed),
        c if estendida && c & 0x80 == 0 => {
            let sequencia: &[u8] = match c {
                0x48 => b"\x1b[A",
                0x50 => b"\x1b[B",
                0x4D => b"\x1b[C",
                0x4B => b"\x1b[D",
                0x47 => b"\x1b[H",
                0x4F => b"\x1b[F",
                0x53 => b"\x1b[3~",
                _ => b"",
            };
            for &byte in sequencia {
                crate::entrada::colocar(byte);
            }
        }
        c if c & 0x80 == 0 => {
            if let Some(mut byte) = traduzir(c, SHIFT.load(Ordering::Relaxed)) {
                if CTRL.load(Ordering::Relaxed) && byte.is_ascii_alphabetic() {
                    byte &= 0x1f;
                }
                crate::entrada::colocar(byte);
            }
        }
        _ => {}
    }
}

fn traduzir(codigo: u8, shift: bool) -> Option<u8> {
    const NORMAL: &[u8; 58] =
        b"\x00\x1b1234567890-=\x08\tqwertyuiop[]\n\x00asdfghjkl;'`\x00\\zxcvbnm,./\x00*\x00 ";
    const COM_SHIFT: &[u8; 58] =
        b"\x00\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\x00ASDFGHJKL:\"~\x00|ZXCVBNM<>?\x00*\x00 ";
    let tabela = if shift { COM_SHIFT } else { NORMAL };
    match tabela.get(codigo as usize) {
        Some(0) | None => None,
        Some(&b) => Some(b),
    }
}
