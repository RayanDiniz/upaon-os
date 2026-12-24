//! Teclado PS/2 (o do QEMU e de muitos PCs), com o conjunto de códigos 1
//! e o mapa de teclas americano. O layout ABNT2 entra depois.

use core::sync::atomic::{AtomicBool, Ordering};

use super::porta::ler_u8;

static SHIFT: AtomicBool = AtomicBool::new(false);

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
    match codigo {
        0x2A | 0x36 => SHIFT.store(true, Ordering::Relaxed),
        0xAA | 0xB6 => SHIFT.store(false, Ordering::Relaxed),
        c if c & 0x80 == 0 => {
            if let Some(byte) = traduzir(c, SHIFT.load(Ordering::Relaxed)) {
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
