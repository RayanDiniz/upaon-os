//! APIC local: só o necessário para as interrupções do 8259 chegarem ao
//! processador.
//!
//! Na revisão 6 do protocolo, o Limine deixa o APIC local num estado
//! conhecido, com as entradas LINT mascaradas. Sem destravar a LINT0 (modo
//! ExtINT), as interrupções do 8259 nunca chegam. O APIC completo, com
//! temporizador próprio e I/O APIC, entra junto com os vários processadores
//! (ver a Etapa 3 em docs/06-etapas.md).

use core::ptr;

/// Registro de "vetor espúrio": o bit 8 liga o APIC.
const SVR: usize = 0x0F0;
/// Prioridade de tarefa: 0 aceita tudo.
const TPR: usize = 0x080;
const LVT_LINT0: usize = 0x350;
const LVT_LINT1: usize = 0x360;
const MODO_EXTINT: u32 = 0b111 << 8;
const MODO_NMI: u32 = 0b100 << 8;

fn escrever(base: u64, registro: usize, valor: u32) {
    // SEGURANÇA: `base` é o APIC local, mapeado como memória de dispositivo.
    unsafe { ptr::write_volatile((base as usize + registro) as *mut u32, valor) }
}

/// Liga o APIC local e passa as interrupções do 8259 pela LINT0.
pub fn passar_8259(base: u64) {
    escrever(base, SVR, 0x1FF);
    escrever(base, TPR, 0);
    escrever(base, LVT_LINT0, MODO_EXTINT);
    escrever(base, LVT_LINT1, MODO_NMI);
}
