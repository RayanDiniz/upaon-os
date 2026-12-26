//! Troca de contexto no x86_64.
//!
//! Cada processo tem a própria pilha do núcleo. Trocar de processo é trocar
//! de pilha: `upaon_trocar` guarda os registros que uma função Rust precisa
//! preservar (rbx, rbp, r12 a r15) na pilha atual, guarda o `rsp` e carrega
//! o da outra pilha. O resto do estado do programa (os outros registros, o
//! `rip` e as flags) já está no `Quadro` que a interrupção ou a chamada de
//! sistema deixou mais acima na mesma pilha.

use core::arch::global_asm;

use super::idt::Quadro;
use super::{chamada, gdt};

global_asm!(
    ".global upaon_trocar",
    "upaon_trocar:",
    "push rbp",
    "push rbx",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "mov [rdi], rsp",
    "mov rsp, rsi",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    "ret",
    // Primeira vez de um processo: termina a troca (o agendador solta o
    // processo anterior) e entra no programa.
    ".global upaon_primeira_vez",
    "upaon_primeira_vez:",
    "call {terminar}",
    "jmp upaon_retorno_interrupcao",
    terminar = sym terminar_troca,
);

extern "C" fn terminar_troca() {
    crate::proc::terminar_troca();
}

unsafe extern "C" {
    fn upaon_trocar(guardar_sp: *mut usize, novo_sp: usize);
    fn upaon_primeira_vez();
}

/// Guarda o contexto atual em `*guardar_sp` e passa a rodar o contexto
/// guardado em `novo_sp`. Volta quando alguém trocar de volta para cá.
///
/// # Segurança
/// Interrupções desligadas; `novo_sp` precisa ter vindo de uma troca
/// anterior ou de `preparar_processo`, numa pilha que ainda existe.
pub unsafe fn trocar(guardar_sp: *mut usize, novo_sp: usize) {
    // SEGURANÇA: garantida por quem chama.
    unsafe { upaon_trocar(guardar_sp, novo_sp) };
}

/// Monta, no topo de uma pilha do núcleo nova, o contexto de um processo
/// que ainda não rodou: um `Quadro` que entra no programa em modo usuário
/// e, abaixo dele, o que `upaon_trocar` espera desempilhar, voltando para
/// `upaon_primeira_vez`, que termina a troca e segue para
/// `upaon_retorno_interrupcao`. Devolve o `rsp` a usar na troca. Os
/// `argumentos` chegam ao programa no `rdi` e no `rsi`.
///
/// # Segurança
/// `topo` precisa ser o topo de uma pilha do núcleo mapeada e sem uso.
pub unsafe fn preparar_processo(
    topo: u64,
    entrada: u64,
    pilha_usuario: u64,
    argumentos: [u64; 2],
) -> usize {
    const BIT_INTERRUPCOES: u64 = 1 << 9;
    // O bit 1 das flags é sempre 1.
    const FLAGS_INICIAIS: u64 = BIT_INTERRUPCOES | 1 << 1;
    let quadro = Quadro {
        // Os dois argumentos da função de entrada do programa.
        rdi: argumentos[0],
        rsi: argumentos[1],
        rip: entrada,
        cs: gdt::CODIGO_USUARIO as u64,
        rflags: FLAGS_INICIAIS,
        // Como se a entrada tivesse sido chamada por um `call`: a pilha fica
        // alinhada como uma função espera.
        rsp: pilha_usuario - 8,
        ss: gdt::DADOS_USUARIO as u64,
        ..Quadro::default()
    };
    let endereco_quadro = topo - core::mem::size_of::<Quadro>() as u64;
    // Abaixo do quadro: o endereço de volta e os seis registros salvos.
    let sp = endereco_quadro - 8 * 7;
    // SEGURANÇA: tudo cabe na pilha nova, que é do núcleo e está mapeada.
    unsafe {
        (endereco_quadro as *mut Quadro).write(quadro);
        let topo_troca = sp as *mut u64;
        for i in 0..6 {
            topo_troca.add(i).write(0);
        }
        topo_troca
            .add(6)
            .write(upaon_primeira_vez as *const () as u64);
    }
    sp as usize
}

/// Pilha do núcleo a usar quando o processo que vai rodar entrar no núcleo
/// (por interrupção ou chamada de sistema).
pub fn definir_pilha_nucleo(topo: u64) {
    gdt::definir_pilha_nucleo(topo);
    chamada::definir_pilha_nucleo(topo);
}
