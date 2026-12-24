//! Contador de tiques do relógio do sistema.

use core::sync::atomic::{AtomicU64, Ordering};

/// Tiques por segundo do temporizador (configurado em cada arquitetura).
pub const TIQUES_POR_SEGUNDO: u64 = 100;

static TIQUES: AtomicU64 = AtomicU64::new(0);

/// Chamado pela interrupção do temporizador.
pub fn tique() {
    TIQUES.fetch_add(1, Ordering::Relaxed);
}

/// Tiques desde que o temporizador começou.
pub fn tiques() -> u64 {
    TIQUES.load(Ordering::Relaxed)
}
