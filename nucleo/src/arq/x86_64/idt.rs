//! Tabela de interrupções (IDT) do x86_64.
//!
//! Cada vetor tem uma pequena entrada em assembly que guarda todos os
//! registros num `Quadro` e chama `tratar_interrupcao` em Rust. A volta é
//! sempre por `upaon_retorno_interrupcao`, que também é por onde um processo
//! novo entra pela primeira vez no modo usuário.

use core::arch::{asm, global_asm};

use super::{apic, cpus, gdt, pic, serial, teclado};

/// Estado do processador guardado na pilha do núcleo quando chega uma
/// interrupção, uma exceção ou uma chamada de sistema. Na ordem da pilha.
#[repr(C)]
#[derive(Default)]
pub struct Quadro {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub rbp: u64,
    pub rbx: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rax: u64,
    pub vetor: u64,
    pub codigo_erro: u64,
    // Daqui para baixo, o que o processador empilha (e o `iretq` desempilha).
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

impl Quadro {
    /// Se a interrupção chegou com o processador em modo usuário (anel 3).
    pub fn de_usuario(&self) -> bool {
        self.cs & 3 == 3
    }
}

// Entradas: vetores com código de erro (8, 10-14, 17, 21, 29, 30) não
// empilham o zero extra. Todas vão para `upaon_entrada_comum`. A tabela
// `upaon_tabela_vetores` guarda o endereço de cada entrada.
macro_rules! entradas {
    ($($v:literal),*) => {
        global_asm!(
            $(
                concat!("upaon_vetor_", $v, ":"),
                concat!(".if (", $v, " != 8) && (", $v, " < 10 || ", $v, " > 14) && (", $v, " != 17) && (", $v, " != 21) && (", $v, " != 29) && (", $v, " != 30)"),
                "push 0",
                ".endif",
                concat!("push ", $v),
                "jmp upaon_entrada_comum",
            )*
            "upaon_entrada_comum:",
            "push rax", "push rcx", "push rdx", "push rsi", "push rdi",
            "push r8", "push r9", "push r10", "push r11",
            "push rbx", "push rbp", "push r12", "push r13", "push r14", "push r15",
            "mov rdi, rsp",
            "cld",
            "call {tratar}",
            ".global upaon_retorno_interrupcao",
            "upaon_retorno_interrupcao:",
            "pop r15", "pop r14", "pop r13", "pop r12", "pop rbp", "pop rbx",
            "pop r11", "pop r10", "pop r9", "pop r8",
            "pop rdi", "pop rsi", "pop rdx", "pop rcx", "pop rax",
            "add rsp, 16",
            "iretq",
            ".pushsection .data.rel.ro, \"aw\"",
            ".balign 8",
            ".global upaon_tabela_vetores",
            "upaon_tabela_vetores:",
            $( concat!(".quad upaon_vetor_", $v), )*
            ".popsection",
            tratar = sym tratar_interrupcao,
        );
    };
}

entradas!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48
);

const VETORES: usize = 49;

unsafe extern "C" {
    static upaon_tabela_vetores: [u64; VETORES];
}

/// Entrada da IDT (16 bytes).
#[derive(Clone, Copy)]
#[repr(C)]
struct Entrada {
    endereco_baixo: u16,
    seletor: u16,
    ist: u8,
    tipo: u8,
    endereco_meio: u16,
    endereco_alto: u32,
    reservado: u32,
}

#[repr(C, align(16))]
struct Tabela([Entrada; 256]);

static mut IDT: Tabela = Tabela(
    [Entrada {
        endereco_baixo: 0,
        seletor: 0,
        ist: 0,
        tipo: 0,
        endereco_meio: 0,
        endereco_alto: 0,
        reservado: 0,
    }; 256],
);

#[repr(C, packed)]
struct Ponteiro {
    limite: u16,
    base: u64,
}

/// Vetor da falha dupla, que usa uma pilha só dela (IST 1).
const FALHA_DUPLA: usize = 8;

/// Preenche a IDT com as 49 entradas (as exceções, as 16 interrupções do
/// 8259 e o tique entre processadores) e carrega com `lidt`. Chamar depois
/// de `gdt::carregar`.
pub fn carregar() {
    let seletor = gdt::CODIGO_NUCLEO;
    let idt = &raw mut IDT;
    // SEGURANÇA: a IDT só é escrita aqui, antes das interrupções serem
    // ligadas; a tabela de endereços vem do assembly acima.
    unsafe {
        for (i, &endereco) in upaon_tabela_vetores.iter().enumerate() {
            (*idt).0[i] = Entrada {
                endereco_baixo: endereco as u16,
                seletor,
                // A falha dupla troca para uma pilha garantida: se a pilha do
                // núcleo transbordar, a tela de erro ainda aparece.
                ist: if i == FALHA_DUPLA {
                    gdt::IST_FALHA_DUPLA
                } else {
                    0
                },
                tipo: 0x8E, // presente, anel 0, porta de interrupção
                endereco_meio: (endereco >> 16) as u16,
                endereco_alto: (endereco >> 32) as u32,
                reservado: 0,
            };
        }
    }
    usar();
}

/// Carrega a IDT já preenchida (nos outros processadores, Etapa 11).
pub fn usar() {
    let ponteiro = Ponteiro {
        limite: (core::mem::size_of::<Tabela>() - 1) as u16,
        base: (&raw const IDT) as u64,
    };
    // SEGURANÇA: a IDT é estática e já foi preenchida pelo primeiro
    // processador.
    unsafe { asm!("lidt [{}]", in(reg) &ponteiro, options(readonly, nostack, preserves_flags)) };
}

const NOMES_EXCECOES: [&str; 32] = [
    "divisão por zero",
    "depuração",
    "NMI",
    "ponto de parada",
    "estouro",
    "fora dos limites",
    "instrução inválida",
    "sem coprocessador",
    "falha dupla",
    "reservada",
    "TSS inválida",
    "segmento ausente",
    "falha na pilha",
    "proteção geral",
    "falha de página",
    "reservada",
    "ponto flutuante",
    "alinhamento",
    "verificação de máquina",
    "SIMD",
    "virtualização",
    "proteção de controle",
    "reservada",
    "reservada",
    "reservada",
    "reservada",
    "reservada",
    "reservada",
    "injeção do hipervisor",
    "comunicação VMM",
    "segurança",
    "reservada",
];

extern "C" fn tratar_interrupcao(quadro: &mut Quadro) {
    let vetor = quadro.vetor as u8;
    if vetor < pic::VETOR_BASE {
        let endereco_falha: u64;
        // SEGURANÇA: só lê o CR2, que guarda o endereço da falha de página.
        unsafe { asm!("mov {}, cr2", out(reg) endereco_falha, options(nomem, nostack)) };
        let nome = NOMES_EXCECOES[vetor as usize];
        if quadro.de_usuario() {
            // Erro de um programa: só ele é encerrado.
            let mut motivo = crate::texto::TextoFixo::<160>::new();
            let _ = if vetor == 14 {
                core::fmt::Write::write_fmt(
                    &mut motivo,
                    format_args!(
                        "{nome} no endereço {endereco_falha:#x} (rip {:#x})",
                        quadro.rip
                    ),
                )
            } else {
                core::fmt::Write::write_fmt(
                    &mut motivo,
                    format_args!("exceção {vetor}, {nome} (rip {:#x})", quadro.rip),
                )
            };
            crate::proc::encerrar_atual(motivo.como_str());
        }
        panic!(
            "exceção {} ({}), erro {:#x}, rip {:#x}, cr2 {:#x}",
            vetor, nome, quadro.codigo_erro, quadro.rip, endereco_falha
        );
    }
    if vetor == cpus::VETOR_TIQUE {
        // O primeiro processador repassou o tique: talvez seja a vez de
        // outro processo neste.
        apic::fim_de_interrupcao();
        crate::proc::tique_outro();
        return;
    }
    let irq = vetor - pic::VETOR_BASE;
    match irq {
        0 => crate::tempo::tique(),
        1 | 12 => teclado::ao_receber(),
        4 => serial::ao_receber(),
        _ => {}
    }
    pic::fim_de_interrupcao(irq);
    if irq == 0 {
        // Fim da fatia de tempo: talvez seja a vez de outro processo, aqui
        // e nos outros processadores.
        if cpus::ligados() > 1 {
            apic::para_os_outros(cpus::VETOR_TIQUE);
        }
        crate::proc::tique();
    }
}
