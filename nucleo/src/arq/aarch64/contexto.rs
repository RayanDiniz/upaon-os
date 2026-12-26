//! Troca de contexto no ARM.
//!
//! Cada processo tem a própria pilha do núcleo. Trocar de processo é trocar
//! de pilha: `upaon_trocar` guarda os registros que uma função Rust precisa
//! preservar (x19 a x30) na pilha atual, guarda o `sp` e carrega o da outra
//! pilha. O resto do estado do programa já está no `Quadro` que a exceção
//! deixou mais acima na mesma pilha.

use core::arch::global_asm;

use super::vetores::Quadro;

global_asm!(
    ".global upaon_trocar",
    "upaon_trocar:",
    "sub sp, sp, #96",
    "stp x19, x20, [sp, #0]",
    "stp x21, x22, [sp, #16]",
    "stp x23, x24, [sp, #32]",
    "stp x25, x26, [sp, #48]",
    "stp x27, x28, [sp, #64]",
    "stp x29, x30, [sp, #80]",
    "mov x9, sp",
    "str x9, [x0]",
    "mov sp, x1",
    "ldp x19, x20, [sp, #0]",
    "ldp x21, x22, [sp, #16]",
    "ldp x23, x24, [sp, #32]",
    "ldp x25, x26, [sp, #48]",
    "ldp x27, x28, [sp, #64]",
    "ldp x29, x30, [sp, #80]",
    "add sp, sp, #96",
    "ret",
    // Primeira vez de um processo: termina a troca (o agendador solta o
    // processo anterior) e entra no programa.
    ".global upaon_primeira_vez",
    "upaon_primeira_vez:",
    "bl {terminar}",
    "b upaon_retorno_excecao",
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
/// que ainda não rodou: um `Quadro` que entra no programa em EL0 e, abaixo
/// dele, o que `upaon_trocar` espera desempilhar, com o x30 (endereço de
/// volta) apontando para `upaon_primeira_vez`, que termina a troca e segue
/// para `upaon_retorno_excecao`. Devolve o `sp` da troca.
/// Os `argumentos` chegam ao programa no `x0` e no `x1`.
///
/// # Segurança
/// `topo` precisa ser o topo de uma pilha do núcleo mapeada e sem uso.
pub unsafe fn preparar_processo(
    topo: u64,
    entrada: u64,
    pilha_usuario: u64,
    argumentos: [u64; 2],
) -> usize {
    // SPSR = 0: volta para EL0, usando o SP_EL0, com as interrupções ligadas.
    let mut x = [0; 31];
    // Os dois argumentos da função de entrada do programa.
    x[0] = argumentos[0];
    x[1] = argumentos[1];
    let quadro = Quadro {
        x,
        sp_el0: pilha_usuario,
        elr: entrada,
        spsr: 0,
    };
    let endereco_quadro = topo - core::mem::size_of::<Quadro>() as u64;
    let sp = endereco_quadro - 96;
    // SEGURANÇA: tudo cabe na pilha nova, que é do núcleo e está mapeada.
    unsafe {
        (endereco_quadro as *mut Quadro).write(quadro);
        let registros = sp as *mut u64;
        for i in 0..11 {
            registros.add(i).write(0);
        }
        // x30, o endereço de volta do `ret` em `upaon_trocar`.
        registros
            .add(11)
            .write(upaon_primeira_vez as *const () as u64);
    }
    sp as usize
}

/// No ARM a pilha do núcleo de cada processo já é o SP_EL1 dele: nada a
/// configurar.
pub fn definir_pilha_nucleo(_topo: u64) {}
