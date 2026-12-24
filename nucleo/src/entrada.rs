//! Fila de teclas. As interrupções do teclado e da serial colocam bytes
//! aqui, e o monitor tira. Um produtor (interrupção) e um consumidor (laço
//! principal), sem trava.

use core::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

const TAMANHO: usize = 256;

static FILA: [AtomicU8; TAMANHO] = [const { AtomicU8::new(0) }; TAMANHO];
static INICIO: AtomicUsize = AtomicUsize::new(0);
static FIM: AtomicUsize = AtomicUsize::new(0);

/// Põe um byte na fila. Se estiver cheia, o byte é descartado.
pub fn colocar(byte: u8) {
    let fim = FIM.load(Ordering::Relaxed);
    let proximo = (fim + 1) % TAMANHO;
    if proximo == INICIO.load(Ordering::Acquire) {
        return;
    }
    FILA[fim].store(byte, Ordering::Relaxed);
    FIM.store(proximo, Ordering::Release);
}

/// Tira o próximo byte da fila, se houver.
pub fn tirar() -> Option<u8> {
    let inicio = INICIO.load(Ordering::Relaxed);
    if inicio == FIM.load(Ordering::Acquire) {
        return None;
    }
    let byte = FILA[inicio].load(Ordering::Relaxed);
    INICIO.store((inicio + 1) % TAMANHO, Ordering::Release);
    Some(byte)
}
