//! Tabela de exceções do ARM (VBAR_EL1).
//!
//! São 16 entradas de 128 bytes. Cada uma abre espaço na pilha, guarda o
//! `x0` e o `x1` e pula para `upaon_excecao_comum`, que guarda o resto do
//! estado num `Quadro` e chama `tratar_excecao`. A volta é sempre por
//! `upaon_retorno_excecao`, que também é por onde um processo novo entra
//! pela primeira vez no modo usuário (EL0).
//!
//! Uma exceção vinda de um programa (EL0) usa a pilha do núcleo do processo
//! (SP_EL1): o núcleo deixa nela só o `Quadro` antes de voltar ao programa.

use core::arch::{asm, global_asm};

/// Estado do processador guardado na pilha do núcleo a cada exceção.
#[repr(C)]
#[derive(Default)]
pub struct Quadro {
    /// x0 a x30.
    pub x: [u64; 31],
    /// Pilha do programa (SP_EL0).
    pub sp_el0: u64,
    /// Onde voltar (ELR_EL1).
    pub elr: u64,
    /// Estado a restaurar na volta (SPSR_EL1): nível, máscaras de interrupção.
    pub spsr: u64,
}

pub const TAMANHO_QUADRO: usize = core::mem::size_of::<Quadro>();
const _: () = assert!(TAMANHO_QUADRO == 272 && TAMANHO_QUADRO.is_multiple_of(16));

global_asm!(
    ".macro UPAON_ENTRADA tipo",
    ".balign 0x80",
    "sub sp, sp, #{tamanho}",
    "stp x0, x1, [sp, #0]",
    "mov x0, #\\tipo",
    "b upaon_excecao_comum",
    ".endm",
    ".section .text",
    ".balign 0x800",
    ".global upaon_vetores",
    "upaon_vetores:",
    // EL atual com SP_EL0 (não usado: o núcleo roda sempre com SP_EL1)
    "UPAON_ENTRADA 0", "UPAON_ENTRADA 1", "UPAON_ENTRADA 2", "UPAON_ENTRADA 3",
    // EL atual com SP_ELx (exceções no próprio núcleo)
    "UPAON_ENTRADA 4", "UPAON_ENTRADA 5", "UPAON_ENTRADA 6", "UPAON_ENTRADA 7",
    // EL inferior em aarch64 (programas)
    "UPAON_ENTRADA 8", "UPAON_ENTRADA 9", "UPAON_ENTRADA 10", "UPAON_ENTRADA 11",
    // EL inferior em aarch32 (não usado)
    "UPAON_ENTRADA 12", "UPAON_ENTRADA 13", "UPAON_ENTRADA 14", "UPAON_ENTRADA 15",
    "upaon_excecao_comum:",
    "stp x2, x3, [sp, #16]",
    "stp x4, x5, [sp, #32]",
    "stp x6, x7, [sp, #48]",
    "stp x8, x9, [sp, #64]",
    "stp x10, x11, [sp, #80]",
    "stp x12, x13, [sp, #96]",
    "stp x14, x15, [sp, #112]",
    "stp x16, x17, [sp, #128]",
    "stp x18, x19, [sp, #144]",
    "stp x20, x21, [sp, #160]",
    "stp x22, x23, [sp, #176]",
    "stp x24, x25, [sp, #192]",
    "stp x26, x27, [sp, #208]",
    "stp x28, x29, [sp, #224]",
    "mrs x9, sp_el0",
    "stp x30, x9, [sp, #240]",
    "mrs x10, elr_el1",
    "mrs x11, spsr_el1",
    "stp x10, x11, [sp, #256]",
    "mov x1, sp",
    "bl {tratar}",
    ".global upaon_retorno_excecao",
    "upaon_retorno_excecao:",
    "ldp x10, x11, [sp, #256]",
    "msr elr_el1, x10",
    "msr spsr_el1, x11",
    "ldp x30, x9, [sp, #240]",
    "msr sp_el0, x9",
    "ldp x0, x1, [sp, #0]",
    "ldp x2, x3, [sp, #16]",
    "ldp x4, x5, [sp, #32]",
    "ldp x6, x7, [sp, #48]",
    "ldp x8, x9, [sp, #64]",
    "ldp x10, x11, [sp, #80]",
    "ldp x12, x13, [sp, #96]",
    "ldp x14, x15, [sp, #112]",
    "ldp x16, x17, [sp, #128]",
    "ldp x18, x19, [sp, #144]",
    "ldp x20, x21, [sp, #160]",
    "ldp x22, x23, [sp, #176]",
    "ldp x24, x25, [sp, #192]",
    "ldp x26, x27, [sp, #208]",
    "ldp x28, x29, [sp, #224]",
    "add sp, sp, #{tamanho}",
    "eret",
    tamanho = const TAMANHO_QUADRO,
    tratar = sym tratar_excecao,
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

const TIPOS: [&str; 4] = ["síncrona", "IRQ", "FIQ", "SError"];
/// Classe (EC) do ESR_EL1 de uma chamada de sistema `svc` em aarch64.
const EC_SVC: u64 = 0x15;

/// O que causou uma exceção síncrona, pela classe (EC) do ESR_EL1.
fn causa(esr: u64) -> &'static str {
    match (esr >> 26) & 0x3F {
        0x00 => "instrução desconhecida",
        0x07 => "ponto flutuante desligado",
        EC_SVC => "chamada de sistema (svc)",
        0x18 => "instrução privilegiada (msr/mrs)",
        0x20 | 0x21 => "falha ao buscar instrução",
        0x22 => "endereço de instrução desalinhado",
        0x24 | 0x25 => "falha de acesso à memória",
        0x26 => "pilha desalinhada",
        0x3C => "ponto de parada (brk)",
        _ => "outra",
    }
}

extern "C" fn tratar_excecao(tipo: u64, quadro: &mut Quadro) {
    match tipo {
        // IRQ no núcleo ou num programa.
        5 | 9 => super::tratar_irq(),
        // Síncrona vinda de um programa: chamada de sistema ou erro dele.
        8 => {
            let esr: u64;
            // SEGURANÇA: só lê o registro que descreve a exceção.
            unsafe { asm!("mrs {}, esr_el1", out(reg) esr, options(nomem, nostack)) };
            if (esr >> 26) & 0x3F == EC_SVC {
                let x = &quadro.x;
                let argumentos = [x[0], x[1], x[2], x[3], x[4], x[5]];
                quadro.x[0] = crate::chamadas::tratar(x[8] as usize, argumentos) as u64;
            } else {
                encerrar_programa(esr, quadro);
            }
        }
        // FIQ ou SError de um programa: também encerra só o programa.
        10 | 11 => encerrar_programa(0, quadro),
        _ => {
            let (esr, far): (u64, u64);
            // SEGURANÇA: só lê os registros que descrevem a exceção.
            unsafe {
                asm!("mrs {}, esr_el1", out(reg) esr, options(nomem, nostack));
                asm!("mrs {}, far_el1", out(reg) far, options(nomem, nostack));
            }
            panic!(
                "exceção {} ({}, entrada {tipo}), endereço {far:#x}, ESR {esr:#x}, ELR {:#x}",
                TIPOS[(tipo % 4) as usize],
                causa(esr),
                quadro.elr
            );
        }
    }
}

/// Um programa fez algo que não pode: só ele é encerrado.
fn encerrar_programa(esr: u64, quadro: &Quadro) -> ! {
    let far: u64;
    // SEGURANÇA: só lê o endereço da falha.
    unsafe { asm!("mrs {}, far_el1", out(reg) far, options(nomem, nostack)) };
    let mut motivo = crate::texto::TextoFixo::<160>::new();
    let _ = core::fmt::Write::write_fmt(
        &mut motivo,
        format_args!("{} no endereço {far:#x} (pc {:#x})", causa(esr), quadro.elr),
    );
    crate::proc::encerrar_atual(motivo.como_str());
}
