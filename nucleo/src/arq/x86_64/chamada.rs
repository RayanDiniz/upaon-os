//! Entrada das chamadas de sistema no x86_64 (instrução `syscall`).
//!
//! O `syscall` não troca de pilha: o processador só guarda onde voltar no
//! `rcx` e as flags no `r11`. A entrada em assembly troca para a pilha do
//! núcleo do processo (guardada numa área por processador, alcançada pelo
//! `swapgs`), monta o mesmo `Quadro` das interrupções e volta pelo mesmo
//! caminho, com `iretq`.

use core::arch::global_asm;

use super::cpus::{self, MAX_CPUS};
use super::gdt;
use super::idt::Quadro;
use super::mmu::{escrever_msr, ler_msr};

const MSR_EFER: u32 = 0xC000_0080;
const MSR_STAR: u32 = 0xC000_0081;
const MSR_LSTAR: u32 = 0xC000_0082;
const MSR_FMASK: u32 = 0xC000_0084;
const MSR_KERNEL_GS_BASE: u32 = 0xC000_0102;
const EFER_SCE: u64 = 1 << 0;
/// Flags que o `syscall` desliga ao entrar: interrupções (IF), direção
/// (DF), passo a passo (TF), alinhamento (AC) e tarefa aninhada (NT).
const FLAGS_DESLIGADAS: u64 = 1 << 9 | 1 << 10 | 1 << 8 | 1 << 18 | 1 << 14;

/// Área por processador: [0] topo da pilha do núcleo do processo atual,
/// [1] lugar para guardar a pilha do programa durante a entrada.
#[repr(C, align(16))]
struct PorProcessador([u64; 2]);
static mut POR_PROCESSADOR: [PorProcessador; MAX_CPUS] =
    [const { PorProcessador([0; 2]) }; MAX_CPUS];

global_asm!(
    ".global upaon_entrada_chamada",
    "upaon_entrada_chamada:",
    "swapgs",
    "mov gs:[8], rsp",
    "mov rsp, gs:[0]",
    "push {ss}",
    "push qword ptr gs:[8]",
    "swapgs",
    "push r11",
    "push {cs}",
    "push rcx",
    "push 0",
    "push 0x80",
    "push rax", "push rcx", "push rdx", "push rsi", "push rdi",
    "push r8", "push r9", "push r10", "push r11",
    "push rbx", "push rbp", "push r12", "push r13", "push r14", "push r15",
    "mov rdi, rsp",
    "cld",
    "call {tratar}",
    "jmp upaon_retorno_interrupcao",
    ss = const gdt::DADOS_USUARIO as u64,
    cs = const gdt::CODIGO_USUARIO as u64,
    tratar = sym tratar_chamada,
);

unsafe extern "C" {
    fn upaon_entrada_chamada();
}

/// Liga a instrução `syscall` no processador `cpu` e aponta para a entrada
/// acima.
pub fn iniciar(cpu: usize) {
    // SEGURANÇA: só o endereço da área deste processador, sem ler nem
    // escrever.
    let area = unsafe { &raw mut POR_PROCESSADOR[cpu] };
    // SEGURANÇA: MSRs da instrução `syscall`, como o manual da Intel e o da
    // AMD descrevem. O STAR diz os segmentos do núcleo (0x08 e 0x10).
    unsafe {
        escrever_msr(MSR_KERNEL_GS_BASE, area as u64);
        escrever_msr(
            MSR_STAR,
            (gdt::CODIGO_NUCLEO as u64) << 32 | (gdt::DADOS_NUCLEO as u64) << 48,
        );
        escrever_msr(MSR_LSTAR, upaon_entrada_chamada as *const () as u64);
        escrever_msr(MSR_FMASK, FLAGS_DESLIGADAS);
        escrever_msr(MSR_EFER, ler_msr(MSR_EFER) | EFER_SCE);
    }
}

/// Topo da pilha do núcleo do processo que vai rodar.
pub fn definir_pilha_nucleo(topo: u64) {
    // SEGURANÇA: só o endereço da área deste processador.
    let area = unsafe { &raw mut POR_PROCESSADOR[cpus::atual()] };
    // SEGURANÇA: a área é deste processador, chamado com as interrupções
    // desligadas.
    unsafe { (*area).0[0] = topo };
}

extern "C" fn tratar_chamada(quadro: &mut Quadro) {
    let argumentos = [
        quadro.rdi, quadro.rsi, quadro.rdx, quadro.r10, quadro.r8, quadro.r9,
    ];
    quadro.rax = crate::chamadas::tratar(quadro.rax as usize, argumentos) as u64;
}
