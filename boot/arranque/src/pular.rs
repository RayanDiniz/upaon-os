//! O pulo para o núcleo: troca as tabelas de páginas, troca a pilha e pula
//! para a entrada, já sem os serviços de boot do UEFI.

/// Os registros que o pulo carrega.
pub struct Pulo {
    /// x86_64: a raiz única (CR3). ARM: a raiz da metade alta (TTBR1).
    pub raiz: u64,
    /// ARM: a raiz da metade baixa (TTBR0), com a memória no próprio
    /// endereço. No x86_64 fica na mesma raiz.
    #[cfg_attr(target_arch = "x86_64", allow(dead_code))]
    pub raiz_baixa: u64,
    pub pilha: u64,
    pub entrada: u64,
}

#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".global upaon_arranque_pular",
    "upaon_arranque_pular:",
    "cli",
    "mov cr3, rdi",
    "mov rsp, rsi",
    "xor ebp, ebp",
    // O protocolo pede o endereço de retorno 0 na pilha.
    "push 0",
    "jmp rdx",
);

#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".global upaon_arranque_pular",
    "upaon_arranque_pular:",
    "msr daifset, #0xf",
    // Desliga a MMU e as caches para trocar o formato das tabelas sem
    // passar por um meio-termo; o código segue no mesmo endereço.
    "mrs x9, sctlr_el1",
    "bic x10, x9, #1",
    "bic x10, x10, #(1 << 2)",
    "bic x10, x10, #(1 << 12)",
    "msr sctlr_el1, x10",
    "isb",
    "msr mair_el1, x2",
    "msr tcr_el1, x3",
    "msr ttbr0_el1, x0",
    "msr ttbr1_el1, x1",
    "tlbi vmalle1",
    "dsb ish",
    "isb",
    "orr x9, x9, #1",
    "orr x9, x9, #(1 << 2)",
    "orr x9, x9, #(1 << 12)",
    "msr sctlr_el1, x9",
    "isb",
    "mov sp, x4",
    "mov x29, xzr",
    "mov x30, xzr",
    "br x5",
);

// No alvo UEFI do x86_64, o "C" é a convenção da Microsoft; o pulo usa a
// do System V (rdi, rsi, rdx).
#[cfg(target_arch = "x86_64")]
unsafe extern "sysv64" {
    fn upaon_arranque_pular(raiz: u64, pilha: u64, entrada: u64) -> !;
}

unsafe extern "C" {
    #[cfg(target_arch = "aarch64")]
    fn upaon_arranque_pular(
        raiz_baixa: u64,
        raiz: u64,
        mair: u64,
        tcr: u64,
        pilha: u64,
        entrada: u64,
    ) -> !;
}

/// # Segurança
/// As tabelas precisam mapear este código no próprio endereço, a pilha e o
/// núcleo; os serviços de boot já foram encerrados.
#[cfg(target_arch = "x86_64")]
pub unsafe fn pular(p: &Pulo) -> ! {
    // SEGURANÇA: ver acima.
    unsafe { upaon_arranque_pular(p.raiz, p.pilha, p.entrada) }
}

/// Em que nível de exceção o UEFI roda (o Upaon precisa do EL1).
#[cfg(target_arch = "aarch64")]
pub fn nivel() -> u64 {
    let nivel: u64;
    // SEGURANÇA: só lê um registro.
    unsafe { core::arch::asm!("mrs {}, CurrentEL", out(reg) nivel) };
    (nivel >> 2) & 3
}

/// Limpa a cache de dados até a memória e apaga a de instruções no pedaço
/// `[inicio, fim)`, para o código do núcleo, copiado como dados, rodar.
#[cfg(target_arch = "aarch64")]
pub fn sincronizar_caches(inicio: u64, fim: u64) {
    let mut linha = inicio & !63;
    while linha < fim {
        // SEGURANÇA: manutenção de cache num endereço mapeado.
        unsafe { core::arch::asm!("dc civac, {}", in(reg) linha) };
        linha += 64;
    }
    // SEGURANÇA: barreiras e limpeza da cache de instruções.
    unsafe { core::arch::asm!("dsb ish", "ic iallu", "dsb ish", "isb") };
}

#[cfg(target_arch = "aarch64")]
pub unsafe fn pular(p: &Pulo) -> ! {
    let mmfr0: u64;
    // SEGURANÇA: só lê um registro.
    unsafe { core::arch::asm!("mrs {}, id_aa64mmfr0_el1", out(reg) mmfr0) };
    let ips = (mmfr0 & 0xF).min(5);
    // T0SZ = T1SZ = 16 (48 bits), páginas de 4 KiB (TG0 = 0, TG1 = 2),
    // cache WB e compartilhamento interno nas duas metades.
    let tcr = 16
        | (1 << 8)
        | (1 << 10)
        | (3 << 12)
        | (16 << 16)
        | (1 << 24)
        | (1 << 26)
        | (3 << 28)
        | (2 << 30)
        | (ips << 32);
    // MAIR: índice 0 memória comum (WB), índice 1 aparelhos (nGnRnE).
    let mair = 0xFF;
    // SEGURANÇA: ver acima.
    unsafe { upaon_arranque_pular(p.raiz_baixa, p.raiz, mair, tcr, p.pilha, p.entrada) }
}
