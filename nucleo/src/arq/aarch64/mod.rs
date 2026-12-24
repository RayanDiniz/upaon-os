//! Suporte a ARM64 (aarch64).

pub mod dispositivos;
pub mod serial;

pub const NOME: &str = "aarch64";

/// Mascara todas as interrupções e deixa o processador parado para sempre.
pub fn parar() -> ! {
    // SEGURANÇA: só mascara interrupções (DAIF); não toca memória.
    unsafe { core::arch::asm!("msr daifset, #0xf", options(nomem, nostack)) };
    loop {
        // SEGURANÇA: `wfi` só espera um evento; não lê nem escreve memória.
        unsafe { core::arch::asm!("wfi", options(nomem, nostack)) };
    }
}
