//! Temporizador genérico do ARM (o virtual, CNTV).

use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

/// Interrupção do temporizador virtual (PPI 11 = INTID 27).
pub const INTID: u32 = 27;

static INTERVALO: AtomicU64 = AtomicU64::new(0);

pub fn iniciar(tiques_por_segundo: u64) {
    let frequencia: u64;
    // SEGURANÇA: só lê a frequência do contador do sistema.
    unsafe { asm!("mrs {}, cntfrq_el0", out(reg) frequencia, options(nomem, nostack)) };
    INTERVALO.store(frequencia / tiques_por_segundo, Ordering::Relaxed);
    rearmar();
    // SEGURANÇA: liga o temporizador virtual sem máscara (ENABLE = 1, IMASK = 0).
    unsafe { asm!("msr cntv_ctl_el0, {}", in(reg) 1u64, options(nomem, nostack)) };
}

/// Programa o próximo tique.
pub fn rearmar() {
    let intervalo = INTERVALO.load(Ordering::Relaxed);
    // SEGURANÇA: só programa quando o temporizador virtual dispara de novo.
    unsafe { asm!("msr cntv_tval_el0, {}", in(reg) intervalo, options(nomem, nostack)) };
}
