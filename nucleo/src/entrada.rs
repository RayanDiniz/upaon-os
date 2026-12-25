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
    // Quem espera uma linha do console pode continuar.
    crate::proc::acordar(crate::proc::Evento::Entrada);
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

/// Põe de volta, na frente do que chegar depois, bytes que já foram tirados
/// (o monitor guarda o que foi digitado enquanto esperava um programa).
pub fn devolver(bytes: &[u8]) {
    // Sem interrupções, quem põe na fila é só este código. Os bytes que já
    // estão na fila chegaram depois dos devolvidos: são tirados e postos de
    // novo no fim.
    let interrupcoes = crate::arq::desligar_interrupcoes_salvando();
    let mut depois = [0u8; TAMANHO];
    let mut n = 0;
    while let Some(byte) = tirar() {
        depois[n] = byte;
        n += 1;
    }
    for &byte in bytes.iter().chain(&depois[..n]) {
        colocar(byte);
    }
    crate::arq::restaurar_interrupcoes(interrupcoes);
}
