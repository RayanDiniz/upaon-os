//! Tabela de interrupções (IDT) do x86_64.
//!
//! Cada vetor tem uma pequena entrada em assembly que guarda os registros e
//! chama `tratar_interrupcao` em Rust.

use core::arch::{asm, global_asm};

use super::{pic, serial, teclado};

/// Registros salvos pela entrada em assembly, na ordem da pilha.
#[repr(C)]
pub struct Quadro {
    r11: u64,
    r10: u64,
    r9: u64,
    r8: u64,
    rdi: u64,
    rsi: u64,
    rdx: u64,
    rcx: u64,
    rax: u64,
    vetor: u64,
    codigo_erro: u64,
    rip: u64,
    cs: u64,
    rflags: u64,
    rsp: u64,
    ss: u64,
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
            "mov rdi, rsp",
            "cld",
            "call {tratar}",
            "pop r11", "pop r10", "pop r9", "pop r8",
            "pop rdi", "pop rsi", "pop rdx", "pop rcx", "pop rax",
            "add rsp, 16",
            "iretq",
            ".pushsection .rodata",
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
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47
);

const VETORES: usize = 48;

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

/// Preenche a IDT com as 48 entradas e carrega com `lidt`.
pub fn carregar() {
    let seletor: u16;
    // SEGURANÇA: só lê o seletor do segmento de código atual (o do Limine).
    unsafe { asm!("mov {0:x}, cs", out(reg) seletor, options(nomem, nostack)) };
    let idt = &raw mut IDT;
    // SEGURANÇA: a IDT só é escrita aqui, antes das interrupções serem
    // ligadas; a tabela de endereços vem do assembly acima.
    unsafe {
        for (i, &endereco) in upaon_tabela_vetores.iter().enumerate() {
            (*idt).0[i] = Entrada {
                endereco_baixo: endereco as u16,
                seletor,
                ist: 0,
                tipo: 0x8E, // presente, anel 0, porta de interrupção
                endereco_meio: (endereco >> 16) as u16,
                endereco_alto: (endereco >> 32) as u32,
                reservado: 0,
            };
        }
        let ponteiro = Ponteiro {
            limite: (core::mem::size_of::<Tabela>() - 1) as u16,
            base: idt as u64,
        };
        asm!("lidt [{}]", in(reg) &ponteiro, options(readonly, nostack, preserves_flags));
    }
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
        panic!(
            "exceção {} ({}), erro {:#x}, rip {:#x}, cr2 {:#x}",
            vetor, NOMES_EXCECOES[vetor as usize], quadro.codigo_erro, quadro.rip, endereco_falha
        );
    }
    let irq = vetor - pic::VETOR_BASE;
    match irq {
        0 => crate::tempo::tique(),
        1 => teclado::ao_receber(),
        4 => serial::ao_receber(),
        _ => {}
    }
    pic::fim_de_interrupcao(irq);
}
