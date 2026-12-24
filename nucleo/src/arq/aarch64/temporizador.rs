//! Temporizador genérico do ARM (o virtual, CNTV).

use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

static INTERVALO: AtomicU64 = AtomicU64::new(0);

/// CNTKCTL_EL1.EL0VCTEN: os programas (EL0) podem ler o contador virtual.
const PROGRAMA_LE_CONTADOR: u64 = 1 << 1;

pub fn iniciar(tiques_por_segundo: u64) {
    // Os programas só leem o contador; não mexem nos temporizadores (o
    // agendador depende do virtual) nem leem o físico.
    // SEGURANÇA: só define o que o EL0 acessa dos temporizadores.
    unsafe {
        asm!("msr cntkctl_el1, {}", "isb", in(reg) PROGRAMA_LE_CONTADOR, options(nomem, nostack))
    };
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
