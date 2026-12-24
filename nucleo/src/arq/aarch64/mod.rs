//! Suporte a ARM64 (aarch64).

mod dispositivos;
mod gic;
pub mod serial;
mod temporizador;
mod vetores;

use core::arch::{asm, global_asm};

pub const NOME: &str = "aarch64";

// Ponto de entrada real no ARM. O Limine (revisão 6) entra com PSTATE.SPSel
// = 0, ou seja, usando o SP_EL0. As exceções sempre trocam para o SP_EL1,
// então o núcleo passa a usar o SP_EL1 com a pilha que o Limine deu, antes
// de qualquer código Rust rodar.
global_asm!(
    ".global upaon_entrada_aarch64",
    "upaon_entrada_aarch64:",
    "mov x9, sp",
    "msr spsel, #1",
    "mov sp, x9",
    "b inicio",
);

/// Endereços físicos dos registros de dispositivos no QEMU `virt`. Na
/// próxima etapa eles passam a vir da árvore de dispositivos.
mod qemu_virt {
    pub const GIC_DISTRIBUIDOR: u64 = 0x0800_0000;
    pub const GIC_CPU: u64 = 0x0801_0000;
    pub const PL011: u64 = 0x0900_0000;
}

/// Primeiros passos: mapeia os registros de dispositivos e liga a serial.
pub fn iniciar(virtual_para_fisico: impl Fn(u64) -> u64, _deslocamento_hhdm: u64) {
    // SEGURANÇA: chamada uma vez, no início do núcleo.
    unsafe {
        dispositivos::mapear_identidade(
            &[qemu_virt::GIC_DISTRIBUIDOR, qemu_virt::PL011],
            virtual_para_fisico,
        )
    };
    serial::iniciar(qemu_virt::PL011 as usize);
}

/// Liga a tabela de exceções, o GIC, o temporizador e a recepção da serial.
pub fn ligar_interrupcoes() {
    vetores::carregar();
    gic::iniciar(
        qemu_virt::GIC_DISTRIBUIDOR as usize,
        qemu_virt::GIC_CPU as usize,
    );
    gic::ligar(temporizador::INTID);
    gic::ligar(serial::INTID);
    temporizador::iniciar(crate::tempo::TIQUES_POR_SEGUNDO);
    serial::ligar_recepcao();
    // SEGURANÇA: tabela de exceções e GIC prontos; libera as IRQs (bit I do DAIF).
    unsafe { asm!("msr daifclr, #2", options(nomem, nostack)) };
}

/// Chamado pela tabela de exceções a cada IRQ.
pub(super) fn tratar_irq() {
    while let Some(intid) = gic::reconhecer() {
        match intid {
            temporizador::INTID => {
                crate::tempo::tique();
                temporizador::rearmar();
            }
            serial::INTID => serial::ao_receber(),
            _ => {}
        }
        gic::fim(intid);
    }
}

/// Espera a próxima interrupção.
pub fn esperar_interrupcao() {
    // SEGURANÇA: `wfi` só espera um evento; não lê nem escreve memória.
    unsafe { asm!("wfi", options(nomem, nostack)) };
}

/// Mascara todas as interrupções e deixa o processador parado para sempre.
pub fn parar() -> ! {
    // SEGURANÇA: só mascara interrupções (DAIF); não toca memória.
    unsafe { asm!("msr daifset, #0xf", options(nomem, nostack)) };
    loop {
        esperar_interrupcao();
    }
}

/// Chamada ao firmware pelo PSCI (interface padrão do ARM para energia).
fn psci(funcao: u32) {
    // SEGURANÇA: chamada de firmware PSCI pela instrução `hvc`, a usada pelo
    // QEMU `virt` sem EL3. As funções usadas aqui não voltam.
    unsafe { asm!("hvc #0", inout("x0") funcao as u64 => _, options(nomem, nostack)) };
}

/// Reinicia pelo PSCI (SYSTEM_RESET).
pub fn reiniciar() -> ! {
    psci(0x8400_0009);
    parar();
}

/// Desliga pelo PSCI (SYSTEM_OFF).
pub fn desligar() -> ! {
    psci(0x8400_0008);
    parar();
}
