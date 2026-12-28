//! Vários processadores ao mesmo tempo no x86_64 (Etapa 11).
//!
//! O firmware entrega o PC com um processador rodando (o primeiro, BSP); os
//! outros (AP) ficam parados até receberem pelo APIC a sequência INIT, SIPI,
//! SIPI. O SIPI faz o processador começar no modo de 16 bits, num endereço
//! abaixo de 1 MiB: é lá que fica o trampolim, um pedaço de assembly que
//! passa para o modo protegido de 32 bits, liga a paginação com as tabelas
//! do núcleo e salta para o modo de 64 bits, já na pilha e na função de
//! entrada que o primeiro processador deixou escritas no próprio trampolim.
//!
//! Cada processador tem a própria GDT, TSS e área do `syscall`, liga as
//! mesmas proteções do primeiro e entra no agendador com um processo ocioso
//! só dele. As interrupções dos dispositivos continuam todas no primeiro;
//! a cada tique do relógio, ele manda aos outros a interrupção
//! `VETOR_TIQUE`, para cada um trocar de processo quando for a vez.

use core::arch::global_asm;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use super::{apic, chamada, gdt, idt};
use crate::memoria::pilhas::Pilha;
use crate::memoria::{self, TAMANHO_PAGINA, fisica};

pub const MAX_CPUS: usize = crate::acpi::MAX_PROCESSADORES;
/// O tique que o primeiro processador repassa aos outros.
pub const VETOR_TIQUE: u8 = 48;

/// O índice de cada processador (0 é o primeiro), pelo id do APIC dele.
static INDICE: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];
static LIGADOS: AtomicUsize = AtomicUsize::new(1);
static LIGOU: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];
/// O primeiro desistiu de esperar este processador: se ele acordar depois,
/// fica parado (ver `entrada_ap`).
static DESISTI: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];

/// Quanto o primeiro espera cada processador avisar que ligou. Numa máquina
/// virtual lenta (o VirtualBox sobre o Hyper-V do Windows), um processador
/// leva bem mais que num PC para passar pelo trampolim.
const ESPERA_POR_PROCESSADOR: u64 = crate::tempo::TIQUES_POR_SEGUNDO * 3;

/// O índice do processador que roda este código.
pub fn atual() -> usize {
    INDICE[apic::id() as usize].load(Ordering::Relaxed) as usize
}

/// Quantos processadores estão rodando.
pub fn ligados() -> usize {
    LIGADOS.load(Ordering::Relaxed)
}

global_asm!(
    ".pushsection .text.upaon_trampolim, \"ax\"",
    ".code16",
    ".global upaon_trampolim_inicio",
    "upaon_trampolim_inicio:",
    "cli",
    "cld",
    // ebx = onde o trampolim está (o segmento de código vezes 16).
    "xorl %ebx, %ebx",
    "movw %cs, %bx",
    "shll $4, %ebx",
    "movw %cs, %ax",
    "movw %ax, %ds",
    "lgdtl (upaon_tr_gdt_ponteiro - upaon_trampolim_inicio)",
    // Modo protegido, com o cache ligado (o INIT deixa CD e NW ligados).
    "movl $0x11, %eax",
    "movl %eax, %cr0",
    // Salto longo com o endereço na própria instrução (66 EA, endereço de
    // 32 bits, seletor), como o trampolim do Linux: o primeiro processador
    // escreve o endereço em `upaon_tr_salto32`. O VirtualBox sobre o
    // Hyper-V parou justo no salto pela memória (FF /5) para os 64 bits.
    ".byte 0x66, 0xea",
    ".global upaon_tr_salto32",
    "upaon_tr_salto32:",
    ".long 0",
    ".word 0x08",
    ".code32",
    ".global upaon_tr_32",
    "upaon_tr_32:",
    "movw $0x10, %ax",
    "movw %ax, %ds",
    "movw %ax, %es",
    "movw %ax, %ss",
    // PAE e páginas globais; as tabelas do núcleo; modo longo e o bit de
    // não executar; paginação, proteção de escrita e modo protegido.
    "movl %cr4, %eax",
    "orl $0xA0, %eax",
    "movl %eax, %cr4",
    "movl (upaon_tr_dados - upaon_trampolim_inicio)(%ebx), %eax",
    "movl %eax, %cr3",
    "movl $0xC0000080, %ecx",
    "rdmsr",
    "orl $0x900, %eax",
    "wrmsr",
    // O CR0 inteiro, em vez de somar bits ao que veio do INIT: o INIT deixa
    // o cache desligado (CD e NW), e o VirtualBox sobre o Hyper-V derruba a
    // máquina ao ligar a paginação assim. Paginação, proteção de escrita,
    // erros do coprocessador pelo jeito novo (NE), ET, MP e modo protegido.
    "movl $0x80010033, %eax",
    "movl %eax, %cr0",
    // O mesmo para o modo de 64 bits (EA, endereço, seletor 0x18).
    ".byte 0xea",
    ".global upaon_tr_salto64",
    "upaon_tr_salto64:",
    ".long 0",
    ".word 0x18",
    ".code64",
    ".global upaon_tr_64",
    "upaon_tr_64:",
    "movw $0x10, %ax",
    "movw %ax, %ds",
    "movw %ax, %es",
    "movw %ax, %ss",
    "movl %ebx, %ebx",
    "movq (upaon_tr_dados + 8 - upaon_trampolim_inicio)(%rbx), %rsp",
    "movq (upaon_tr_dados + 24 - upaon_trampolim_inicio)(%rbx), %rdi",
    "movq (upaon_tr_dados + 32 - upaon_trampolim_inicio)(%rbx), %rsi",
    "movq (upaon_tr_dados + 16 - upaon_trampolim_inicio)(%rbx), %rax",
    "jmpq *%rax",
    ".balign 8",
    ".global upaon_tr_gdt",
    "upaon_tr_gdt:",
    ".quad 0",
    ".quad 0x00CF9A000000FFFF", // código de 32 bits (0x08)
    ".quad 0x00CF92000000FFFF", // dados (0x10)
    ".quad 0x00AF9A000000FFFF", // código de 64 bits (0x18)
    ".global upaon_tr_gdt_ponteiro",
    "upaon_tr_gdt_ponteiro:",
    ".word 31",
    ".long 0",
    ".balign 8",
    // As tabelas do trampolim (CR3), a pilha, a função de entrada, o índice
    // do processador e as tabelas do núcleo.
    ".global upaon_tr_dados",
    "upaon_tr_dados:",
    ".quad 0, 0, 0, 0, 0",
    ".global upaon_trampolim_fim",
    "upaon_trampolim_fim:",
    ".popsection",
    options(att_syntax)
);

unsafe extern "C" {
    static upaon_trampolim_inicio: u8;
    static upaon_trampolim_fim: u8;
    static upaon_tr_32: u8;
    static upaon_tr_64: u8;
    static upaon_tr_gdt: u8;
    static upaon_tr_gdt_ponteiro: u8;
    static upaon_tr_salto32: u8;
    static upaon_tr_salto64: u8;
    static upaon_tr_dados: u8;
}

/// Deslocamento de um símbolo do trampolim a partir do começo dele.
fn deslocamento(simbolo: &u8) -> usize {
    // SEGURANÇA: só compara endereços de símbolos do mesmo pedaço de código.
    simbolo as *const u8 as usize - unsafe { &upaon_trampolim_inicio } as *const u8 as usize
}

/// Espera `tiques` tiques do relógio (as interrupções já estão ligadas).
fn esperar_tiques(tiques: u64) {
    let fim = crate::tempo::tiques() + tiques;
    while crate::tempo::tiques() < fim {
        core::hint::spin_loop();
    }
}

/// Acorda os outros processadores que o ACPI listou. Chamar no primeiro,
/// depois de ligar as interrupções e o agendador. Devolve quantos estão
/// rodando, contando o primeiro.
pub fn ligar_outros(ids: &[u8]) -> usize {
    let meu = apic::id();
    INDICE[meu as usize].store(0, Ordering::Relaxed);
    let outros: alloc::vec::Vec<u8> = ids.iter().copied().filter(|&id| id != meu).collect();
    if outros.is_empty() {
        return 1;
    }
    let Some(pagina) = fisica::pagina_trampolim() else {
        crate::logln!("Aviso: sem memória abaixo de 1 MiB para acordar os outros processadores");
        return 1;
    };
    let raiz = memoria::raiz_do_nucleo();
    if raiz >= 1 << 32 {
        crate::logln!(
            "Aviso: as tabelas do núcleo ficaram acima de 4 GiB; o Upaon usa um processador só"
        );
        return 1;
    }
    // Tabelas só do trampolim, como as do Linux: os primeiros 2 MiB no
    // próprio endereço (onde fica o trampolim) numa página grande, já com os
    // bits de acessada e alterada, e a metade alta igual à do núcleo. O
    // processador liga a paginação com elas e só troca para as tabelas do
    // núcleo já na metade alta, em `entrada_ap`. Com as tabelas do núcleo
    // direto, o VirtualBox sobre o Hyper-V derrubava a máquina logo depois
    // de o processador ligar a paginação.
    let Some(tabelas) = fisica::alocar(3).filter(|t| t + 3 * TAMANHO_PAGINA <= 1 << 32) else {
        crate::logln!(
            "Aviso: sem memória abaixo de 4 GiB para o trampolim; o Upaon usa um processador só"
        );
        return 1;
    };
    // SEGURANÇA: as três páginas acabaram de ser reservadas para isto, e a
    // tabela do núcleo existe; só se copiam as entradas da metade alta.
    unsafe {
        let pml4 = memoria::fisico_para_virtual(tabelas) as *mut u64;
        let pdpt = memoria::fisico_para_virtual(tabelas + TAMANHO_PAGINA) as *mut u64;
        let pd = memoria::fisico_para_virtual(tabelas + 2 * TAMANHO_PAGINA) as *mut u64;
        core::ptr::write_bytes(pml4 as *mut u8, 0, 3 * TAMANHO_PAGINA as usize);
        // Presente, escrita e acessada; na página grande, também alterada.
        const TABELA: u64 = 0x23;
        const GRANDE: u64 = 0xE3;
        pml4.write((tabelas + TAMANHO_PAGINA) | TABELA);
        pdpt.write((tabelas + 2 * TAMANHO_PAGINA) | TABELA);
        pd.write(GRANDE);
        let nucleo = memoria::fisico_para_virtual(raiz) as *const u64;
        for i in 256..512 {
            pml4.add(i).write(nucleo.add(i).read());
        }
    }
    // SEGURANÇA: os símbolos delimitam o trampolim, que cabe numa página.
    let (inicio, tamanho) = unsafe {
        let inicio = &upaon_trampolim_inicio as *const u8;
        (
            inicio,
            &upaon_trampolim_fim as *const u8 as usize - inicio as usize,
        )
    };
    let destino = memoria::fisico_para_virtual(pagina) as *mut u8;
    let escrever32 = |simbolo: &u8, valor: u32| {
        // SEGURANÇA: o campo fica dentro da página do trampolim.
        unsafe { (destino.add(deslocamento(simbolo)) as *mut u32).write_unaligned(valor) }
    };
    // SEGURANÇA: a página do trampolim é só dele e cabe o código inteiro; os
    // símbolos existem (definidos no assembly acima).
    unsafe {
        core::ptr::copy_nonoverlapping(inicio, destino, tamanho);
        let base = pagina as u32;
        (destino.add(deslocamento(&upaon_tr_gdt_ponteiro) + 2) as *mut u32)
            .write_unaligned(base + deslocamento(&upaon_tr_gdt) as u32);
        escrever32(&upaon_tr_salto32, base + deslocamento(&upaon_tr_32) as u32);
        escrever32(&upaon_tr_salto64, base + deslocamento(&upaon_tr_64) as u32);
        (destino.add(deslocamento(&upaon_tr_dados)) as *mut u64).write(tabelas);
        (destino.add(deslocamento(&upaon_tr_dados) + 32) as *mut u64).write(raiz);
        (destino.add(deslocamento(&upaon_tr_dados) + 16) as *mut u64)
            .write(entrada_ap as *const () as u64);
    }

    for (n, &id) in outros.iter().enumerate() {
        let cpu = n + 1;
        if cpu >= MAX_CPUS {
            break;
        }
        let Ok(pilha) = Pilha::nova() else {
            crate::logln!("Aviso: sem memória para a pilha do processador {cpu}");
            break;
        };
        INDICE[id as usize].store(cpu as u8, Ordering::Relaxed);
        // SEGURANÇA: o trampolim é lido só pelo processador que acorda
        // agora, e o primeiro espera ele ligar antes de mudar os campos.
        unsafe {
            (destino.add(deslocamento(&upaon_tr_dados) + 8) as *mut u64).write(pilha.topo());
            (destino.add(deslocamento(&upaon_tr_dados) + 24) as *mut u64).write(cpu as u64);
        }
        crate::proc::registrar_ocioso(cpu, pilha);
        apic::init(id);
        esperar_tiques(2);
        for _ in 0..2 {
            apic::sipi(id, (pagina / TAMANHO_PAGINA) as u8);
            esperar_tiques(1);
            if LIGOU[cpu].load(Ordering::Acquire) {
                break;
            }
        }
        let fim = crate::tempo::tiques() + ESPERA_POR_PROCESSADOR;
        while !LIGOU[cpu].load(Ordering::Acquire) && crate::tempo::tiques() < fim {
            core::hint::spin_loop();
        }
        if !LIGOU[cpu].load(Ordering::Acquire) {
            // Ele pode estar só atrasado, no meio do trampolim: a página do
            // trampolim, as tabelas dele e a pilha ficam, ele para sozinho
            // se chegar ao `entrada_ap`, e o Upaon segue com os
            // processadores que já ligaram.
            DESISTI[cpu].store(true, Ordering::Release);
            crate::logln!(
                "Aviso: o processador {cpu} (APIC {id}) não respondeu a tempo; o Upaon segue com {}",
                ligados()
            );
            INDICE[id as usize].store(0, Ordering::Relaxed);
            crate::proc::abandonar_ocioso(cpu);
            return ligados();
        }
    }
    ligados()
}

/// O primeiro código em Rust de cada um dos outros processadores, já no
/// modo de 64 bits e na pilha do núcleo, ainda nas tabelas do trampolim.
extern "C" fn entrada_ap(cpu: usize, raiz: u64) -> ! {
    // SEGURANÇA: as tabelas do núcleo têm a mesma metade alta que as do
    // trampolim, de onde este código roda.
    unsafe { core::arch::asm!("mov cr3, {}", in(reg) raiz, options(nostack)) };
    if DESISTI[cpu].load(Ordering::Acquire) {
        loop {
            // SEGURANÇA: só para este processador, sem interrupções.
            unsafe { core::arch::asm!("cli", "hlt", options(nomem, nostack)) };
        }
    }
    super::mmu::preparar_outro_processador();
    gdt::carregar(cpu);
    idt::usar();
    chamada::iniciar(cpu);
    let _ = super::ligar_protecoes();
    apic::ligar_outro();
    LIGADOS.fetch_add(1, Ordering::Relaxed);
    LIGOU[cpu].store(true, Ordering::Release);
    crate::proc::ocioso(cpu)
}
