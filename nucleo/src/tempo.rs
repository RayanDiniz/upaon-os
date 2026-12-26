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

/// Os segundos desde 1/1/1970 de uma data e hora em UTC.
pub fn segundos_desde_1970(
    ano: u64,
    mes: u64,
    dia: u64,
    hora: u64,
    minuto: u64,
    segundo: u64,
) -> Option<u64> {
    if !(1970..=2199).contains(&ano) || !(1..=12).contains(&mes) || !(1..=31).contains(&dia) {
        return None;
    }
    // Dias desde 1970 pelo algoritmo de Howard Hinnant (days_from_civil).
    let (a, m) = if mes <= 2 {
        (ano - 1, mes + 9)
    } else {
        (ano, mes - 3)
    };
    let era = a / 400;
    let ano_da_era = a - era * 400;
    let dia_do_ano = (153 * m + 2) / 5 + dia - 1;
    let dia_da_era = ano_da_era * 365 + ano_da_era / 4 - ano_da_era / 100 + dia_do_ano;
    let dias = era * 146_097 + dia_da_era - 719_468;
    Some(dias * 86_400 + hora * 3600 + minuto * 60 + segundo)
}

/// A hora do relógio do aparelho, em segundos desde 1/1/1970 (UTC), lida
/// no boot e contada pelos tiques depois. Zero se o aparelho não tem
/// relógio.
pub fn agora() -> u64 {
    let base = INICIO_RELOGIO.load(Ordering::Relaxed);
    if base == 0 {
        return 0;
    }
    base + (tiques() - TIQUE_DO_RELOGIO.load(Ordering::Relaxed)) / TIQUES_POR_SEGUNDO
}

static INICIO_RELOGIO: AtomicU64 = AtomicU64::new(0);
static TIQUE_DO_RELOGIO: AtomicU64 = AtomicU64::new(0);

/// Lê o relógio do aparelho uma vez, no boot.
pub fn ler_relogio() {
    if let Some(s) = crate::arq::relogio() {
        INICIO_RELOGIO.store(s, Ordering::Relaxed);
        TIQUE_DO_RELOGIO.store(tiques(), Ordering::Relaxed);
    }
}

/// A data e a hora (UTC) de um número de segundos desde 1/1/1970:
/// (ano, mês, dia, hora, minuto, segundo).
pub fn data(segundos: u64) -> (u64, u64, u64, u64, u64, u64) {
    // civil_from_days, de Howard Hinnant.
    let dias = segundos / 86_400;
    let resto = segundos % 86_400;
    let z = dias + 719_468;
    let era = z / 146_097;
    let dia_da_era = z - era * 146_097;
    let ano_da_era =
        (dia_da_era - dia_da_era / 1460 + dia_da_era / 36_524 - dia_da_era / 146_096) / 365;
    let dia_do_ano = dia_da_era - (365 * ano_da_era + ano_da_era / 4 - ano_da_era / 100);
    let mp = (5 * dia_do_ano + 2) / 153;
    let dia = dia_do_ano - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = ano_da_era + era * 400 + (mes <= 2) as u64;
    (ano, mes, dia, resto / 3600, resto % 3600 / 60, resto % 60)
}
