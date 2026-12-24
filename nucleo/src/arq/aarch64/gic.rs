//! Controlador de interrupções GIC versão 2 (o do QEMU `virt` e do
//! Raspberry Pi 4).

use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

static DISTRIBUIDOR: AtomicUsize = AtomicUsize::new(0);
static CPU: AtomicUsize = AtomicUsize::new(0);

// Distribuidor
const GICD_CTLR: usize = 0x000;
const GICD_ISENABLER: usize = 0x100;
const GICD_IPRIORITYR: usize = 0x400;
const GICD_ITARGETSR: usize = 0x800;
// Interface do processador
const GICC_CTLR: usize = 0x00;
const GICC_PMR: usize = 0x04;
const GICC_IAR: usize = 0x0C;
const GICC_EOIR: usize = 0x10;
/// Número que o GIC devolve quando não há interrupção pendente.
const NENHUMA: u32 = 1023;

fn escrever32(base: &AtomicUsize, registro: usize, valor: u32) {
    // SEGURANÇA: registros do GIC, mapeados no início do núcleo.
    unsafe { ptr::write_volatile((base.load(Ordering::Relaxed) + registro) as *mut u32, valor) }
}

fn escrever8(base: &AtomicUsize, registro: usize, valor: u8) {
    // SEGURANÇA: a mesma de `escrever32`; estes registros aceitam acesso por byte.
    unsafe { ptr::write_volatile((base.load(Ordering::Relaxed) + registro) as *mut u8, valor) }
}

fn ler32(base: &AtomicUsize, registro: usize) -> u32 {
    // SEGURANÇA: a mesma de `escrever32`.
    unsafe { ptr::read_volatile((base.load(Ordering::Relaxed) + registro) as *const u32) }
}

pub fn iniciar(distribuidor: usize, cpu: usize) {
    DISTRIBUIDOR.store(distribuidor, Ordering::Relaxed);
    CPU.store(cpu, Ordering::Relaxed);
    escrever32(&DISTRIBUIDOR, GICD_CTLR, 1);
    escrever32(&CPU, GICC_PMR, 0xFF); // aceita todas as prioridades
    escrever32(&CPU, GICC_CTLR, 1);
}

/// Liga uma interrupção e manda para o processador 0.
pub fn ligar(intid: u32) {
    let i = intid as usize;
    escrever8(&DISTRIBUIDOR, GICD_IPRIORITYR + i, 0xA0);
    if intid >= 32 {
        escrever8(&DISTRIBUIDOR, GICD_ITARGETSR + i, 0x01);
    }
    escrever32(&DISTRIBUIDOR, GICD_ISENABLER + (i / 32) * 4, 1 << (i % 32));
}

/// Pega a próxima interrupção pendente, se houver.
pub fn reconhecer() -> Option<u32> {
    let iar = ler32(&CPU, GICC_IAR);
    let intid = iar & 0x3FF;
    (intid != NENHUMA).then_some(intid)
}

/// Avisa que a interrupção foi atendida.
pub fn fim(intid: u32) {
    escrever32(&CPU, GICC_EOIR, intid);
}
