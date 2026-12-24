//! APIC local: só o necessário para as interrupções do 8259 chegarem ao
//! processador.
//!
//! Na revisão 6 do protocolo, o Limine deixa o APIC local num estado
//! conhecido, com as entradas LINT mascaradas. Sem destravar a LINT0 (modo
//! ExtINT), as interrupções do 8259 nunca chegam. O APIC completo, com
//! temporizador próprio e I/O APIC, entra na Etapa 3.

use core::arch::asm;
use core::ptr;

/// Registro de "vetor espúrio": o bit 8 liga o APIC.
const SVR: usize = 0x0F0;
/// Prioridade de tarefa: 0 aceita tudo.
const TPR: usize = 0x080;
const LVT_LINT0: usize = 0x350;
const LVT_LINT1: usize = 0x360;
const MODO_EXTINT: u32 = 0b111 << 8;
const MODO_NMI: u32 = 0b100 << 8;

/// Endereço físico do APIC local, lido do MSR IA32_APIC_BASE.
pub fn endereco_fisico() -> u64 {
    let (baixo, alto): (u32, u32);
    // SEGURANÇA: só lê o MSR 0x1B (IA32_APIC_BASE).
    unsafe {
        asm!("rdmsr", in("ecx") 0x1Bu32, out("eax") baixo, out("edx") alto, options(nomem, nostack))
    };
    ((alto as u64) << 32 | baixo as u64) & 0x000F_FFFF_FFFF_F000
}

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
