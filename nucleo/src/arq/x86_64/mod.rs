//! Suporte a x86_64.

pub mod porta;
pub mod serial;

pub const NOME: &str = "x86_64";

/// Desliga as interrupções e deixa o processador parado para sempre.
pub fn parar() -> ! {
    loop {
        // SEGURANÇA: `cli` e `hlt` só param o processador; não leem nem
        // escrevem memória.
        unsafe { core::arch::asm!("cli", "hlt", options(nomem, nostack)) };
    }
}
