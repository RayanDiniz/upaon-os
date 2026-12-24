//! `ola`: o primeiro programa do Upaon. Roda em modo usuário, pergunta ao
//! núcleo quem ele é e em que sistema está, escreve na tela e termina.

#![no_std]
#![no_main]

use libupaon::{imprimirln, info_sistema, meu_pid};

libupaon::programa!(principal);

fn principal() -> i32 {
    let mut espaco = [0u8; 64];
    let sistema = info_sistema(&mut espaco).unwrap_or("Upaon");
    imprimirln!(
        "Olá do modo usuário! Sou o processo {}, rodando no {sistema}.",
        meu_pid()
    );
    0
}
