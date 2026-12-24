//! Tabela de exceções do ARM (VBAR_EL1).
//!
//! São 16 entradas de 128 bytes. As IRQs vão para `tratar_irq`; as outras
//! exceções mostram o que aconteceu e param o núcleo.

use core::arch::{asm, global_asm};

global_asm!(
    // Guarda os registros que uma função Rust pode alterar, chama o
    // tratador e volta.
    ".macro UPAON_SALVAR",
    "sub sp, sp, #192",
    "stp x0, x1, [sp, #0]",
    "stp x2, x3, [sp, #16]",
    "stp x4, x5, [sp, #32]",
    "stp x6, x7, [sp, #48]",
    "stp x8, x9, [sp, #64]",
    "stp x10, x11, [sp, #80]",
    "stp x12, x13, [sp, #96]",
    "stp x14, x15, [sp, #112]",
    "stp x16, x17, [sp, #128]",
    "stp x18, x29, [sp, #144]",
    "str x30, [sp, #160]",
    ".endm",
    ".macro UPAON_RESTAURAR",
    "ldp x0, x1, [sp, #0]",
    "ldp x2, x3, [sp, #16]",
    "ldp x4, x5, [sp, #32]",
    "ldp x6, x7, [sp, #48]",
    "ldp x8, x9, [sp, #64]",
    "ldp x10, x11, [sp, #80]",
    "ldp x12, x13, [sp, #96]",
    "ldp x14, x15, [sp, #112]",
    "ldp x16, x17, [sp, #128]",
    "ldp x18, x29, [sp, #144]",
    "ldr x30, [sp, #160]",
    "add sp, sp, #192",
    ".endm",
    ".macro UPAON_ENTRADA tipo",
    ".balign 0x80",
    "UPAON_SALVAR",
    "mov x0, #\\tipo",
    "bl {excecao}",
    "UPAON_RESTAURAR",
    "eret",
    ".endm",
    ".macro UPAON_ENTRADA_IRQ",
    ".balign 0x80",
    "UPAON_SALVAR",
    "bl {irq}",
    "UPAON_RESTAURAR",
    "eret",
    ".endm",
    ".section .text",
    ".balign 0x800",
    ".global upaon_vetores",
    "upaon_vetores:",
    // EL atual com SP_EL0
    "UPAON_ENTRADA 0", "UPAON_ENTRADA 1", "UPAON_ENTRADA 2", "UPAON_ENTRADA 3",
    // EL atual com SP_ELx (o caso do núcleo)
    "UPAON_ENTRADA 4", "UPAON_ENTRADA_IRQ", "UPAON_ENTRADA 6", "UPAON_ENTRADA 7",
    // EL inferior em aarch64 (programas, a partir da Etapa 3)
    "UPAON_ENTRADA 8", "UPAON_ENTRADA 9", "UPAON_ENTRADA 10", "UPAON_ENTRADA 11",
    // EL inferior em aarch32 (não usado)
    "UPAON_ENTRADA 12", "UPAON_ENTRADA 13", "UPAON_ENTRADA 14", "UPAON_ENTRADA 15",
    excecao = sym tratar_excecao,
    irq = sym tratar_irq,
);

unsafe extern "C" {
    static upaon_vetores: u8;
}

pub fn carregar() {
    // SEGURANÇA: aponta o VBAR_EL1 para a tabela acima, alinhada em 2 KiB.
    unsafe {
        asm!(
            "msr vbar_el1, {}",
            "isb",
            in(reg) &raw const upaon_vetores,
            options(nostack),
        )
    };
}

extern "C" fn tratar_irq() {
    super::tratar_irq();
}

const TIPOS: [&str; 4] = ["síncrona", "IRQ", "FIQ", "SError"];

/// O que causou uma exceção síncrona, pela classe (EC) do ESR_EL1.
fn causa(esr: u64) -> &'static str {
    match (esr >> 26) & 0x3F {
        0x00 => "instrução desconhecida",
        0x15 => "chamada de sistema (svc)",
        0x20 | 0x21 => "falha ao buscar instrução",
        0x22 => "endereço de instrução desalinhado",
        0x24 | 0x25 => "falha de acesso à memória",
        0x26 => "pilha desalinhada",
        0x3C => "ponto de parada (brk)",
        _ => "outra",
    }
}

extern "C" fn tratar_excecao(tipo: u64) {
    let (esr, elr, far): (u64, u64, u64);
    // SEGURANÇA: só lê os registros que descrevem a exceção.
    unsafe {
        asm!("mrs {}, esr_el1", out(reg) esr, options(nomem, nostack));
        asm!("mrs {}, elr_el1", out(reg) elr, options(nomem, nostack));
        asm!("mrs {}, far_el1", out(reg) far, options(nomem, nostack));
    }
    panic!(
        "exceção {} ({}, entrada {tipo}), endereço {far:#x}, ESR {esr:#x}, ELR {elr:#x}",
        TIPOS[(tipo % 4) as usize],
        causa(esr)
    );
}
