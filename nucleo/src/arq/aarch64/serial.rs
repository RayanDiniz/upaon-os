//! UART PL011, a serial do QEMU `virt` e do Raspberry Pi.

use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

const DR: usize = 0x00;
const FR: usize = 0x18;
const FR_RXFE: u32 = 1 << 4;
const FR_TXFF: u32 = 1 << 5;
/// Máscara de interrupções.
const IMSC: usize = 0x38;
/// Limpa interrupções.
const ICR: usize = 0x44;
const INT_RX: u32 = 1 << 4;
const INT_RX_TEMPO: u32 = 1 << 6;

/// Endereço da PL011, ou 0 enquanto não foi configurada.
static BASE: AtomicUsize = AtomicUsize::new(0);

fn ler(registro: usize) -> u32 {
    let base = BASE.load(Ordering::Relaxed);
    // SEGURANÇA: `base` aponta para os registros da PL011, mapeados no
    // início do núcleo; registros de hardware usam acesso volátil.
    unsafe { ptr::read_volatile((base + registro) as *const u32) }
}

fn escrever(registro: usize, valor: u32) {
    let base = BASE.load(Ordering::Relaxed);
    // SEGURANÇA: a mesma de `ler`.
    unsafe { ptr::write_volatile((base + registro) as *mut u32, valor) }
}

/// Guarda onde a PL011 está (já mapeada). A PL011 do QEMU já vem ligada
/// pelo firmware.
pub fn iniciar(base: usize) {
    BASE.store(base, Ordering::Relaxed);
}

/// Envia um byte, esperando a fila de envio ter espaço.
pub fn escrever_byte(byte: u8) {
    if BASE.load(Ordering::Relaxed) == 0 {
        return;
    }
    while ler(FR) & FR_TXFF != 0 {
        core::hint::spin_loop();
    }
    escrever(DR, byte as u32);
}

/// Liga as interrupções de "byte recebido" e de "tempo sem receber".
pub fn ligar_recepcao() {
    escrever(ICR, 0x7FF);
    escrever(IMSC, INT_RX | INT_RX_TEMPO);
}

/// Lê os bytes que chegaram e põe na fila de entrada.
pub fn ao_receber() {
    // Limpa o aviso antes de ler, não depois: um byte que chegue entre a
    // última leitura e a limpeza ficaria parado na fila da PL011, sem
    // interrupção, até o próximo byte (o Enter de um comando sumia).
    escrever(ICR, INT_RX | INT_RX_TEMPO);
    while ler(FR) & FR_RXFE == 0 {
        crate::entrada::colocar((ler(DR) & 0xFF) as u8);
    }
}
