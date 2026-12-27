//! Uma tabela de interrupções (IDT) própria para o pulo até o núcleo, só no
//! x86_64. Depois de sair do UEFI, uma falta antes de o núcleo carregar a
//! IDT dele cairia no tratador do firmware, que para sem mostrar nada (foi
//! assim no VirtualBox 7.2). Com esta tabela, a falta aparece na tela: o
//! número dela, o endereço da instrução (rip), o endereço que faltou (cr2)
//! e o código de erro. O núcleo troca a tabela pela dele logo no começo.

use core::fmt::Write;

use crate::limine::Tela;
use crate::tela::Pintor;

core::arch::global_asm!(
    // Uma porta por vetor: empilha um código de erro 0 quando o
    // processador não empilha um (só 8, 10 a 14, 17, 21, 29 e 30 empilham),
    // depois o número do vetor.
    ".irp v, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
    "upaon_falta_\\v:",
    ".if ((\\v == 8) + (\\v == 10) + (\\v == 11) + (\\v == 12) + (\\v == 13) + (\\v == 14) + (\\v == 17) + (\\v == 21) + (\\v == 29) + (\\v == 30)) == 0",
    "push 0",
    ".endif",
    "push \\v",
    "jmp upaon_falta_comum",
    ".endr",
    "upaon_falta_comum:",
    "mov rdi, [rsp]",
    "mov rsi, [rsp + 8]",
    "mov rdx, [rsp + 16]",
    "mov rcx, cr2",
    "and rsp, -16",
    "call {tratar}",
    "2:",
    "cli",
    "hlt",
    "jmp 2b",
    ".pushsection .rdata, \"dr\"",
    ".balign 8",
    ".global upaon_faltas_portas",
    "upaon_faltas_portas:",
    ".irp v, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
    ".quad upaon_falta_\\v",
    ".endr",
    ".popsection",
    tratar = sym tratar,
);

unsafe extern "C" {
    static upaon_faltas_portas: [u64; 32];
}

/// A IDT: 32 entradas de 16 bytes.
#[repr(C, align(16))]
struct Tabela([u64; 64]);

static mut TABELA: Tabela = Tabela([0; 64]);
static mut TELA: Option<Tela> = None;

/// Monta a tabela e a carrega. Chamar depois de sair do UEFI, logo antes
/// do pulo: a tela fica guardada para mostrar a falta.
pub fn ligar(tela: Option<&Tela>, hhdm: u64) {
    let seletor: u16;
    // SEGURANÇA: só lê o seletor de código em uso.
    unsafe { core::arch::asm!("mov {:x}, cs", out(reg) seletor, options(nomem, nostack)) };
    // SEGURANÇA: um processador só e sem interrupções; ninguém mais lê.
    unsafe {
        // Pelo mapa direto, que as tabelas novas sempre mapeiam para a tela.
        TELA = tela.map(|t| Tela {
            fisico: hhdm + t.fisico,
            ..*t
        });
        let portas = &*core::ptr::addr_of!(upaon_faltas_portas);
        let tabela = &mut *core::ptr::addr_of_mut!(TABELA);
        for (v, &porta) in portas.iter().enumerate() {
            // Portão de interrupção de 64 bits, presente, anel 0.
            tabela.0[v * 2] = (porta & 0xFFFF)
                | (seletor as u64) << 16
                | 0x8E00u64 << 32
                | ((porta >> 16) & 0xFFFF) << 48;
            tabela.0[v * 2 + 1] = porta >> 32;
        }
        let ponteiro: [u16; 5] = {
            let base = tabela as *const Tabela as u64;
            [
                (32 * 16 - 1) as u16,
                base as u16,
                (base >> 16) as u16,
                (base >> 32) as u16,
                (base >> 48) as u16,
            ]
        };
        core::arch::asm!("lidt [{}]", in(reg) ponteiro.as_ptr(), options(nostack));
    }
}

/// Um texto numa área da pilha, sem pedir memória (depois de sair do UEFI
/// não há como).
struct Linha {
    bytes: [u8; 120],
    usados: usize,
}

impl Write for Linha {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            if self.usados < self.bytes.len() {
                self.bytes[self.usados] = b;
                self.usados += 1;
            }
        }
        Ok(())
    }
}

// `sysv64`: a porta passa os números em rdi, rsi, rdx e rcx (o padrão
// do UEFI é outro).
extern "sysv64" fn tratar(vetor: u64, erro: u64, rip: u64, cr2: u64) {
    let mut linha = Linha {
        bytes: [0; 120],
        usados: 0,
    };
    let _ = write!(
        linha,
        "falta {vetor} antes do nucleo: rip={rip:#x} cr2={cr2:#x} erro={erro:#x}"
    );
    // SEGURANÇA: a tela guardada em `ligar`; o tratador roda sozinho.
    if let Some(t) = unsafe { (*core::ptr::addr_of!(TELA)).as_ref() } {
        let texto = core::str::from_utf8(&linha.bytes[..linha.usados]).unwrap_or("falta");
        Pintor::novo(t).passo(18, texto);
    }
}
