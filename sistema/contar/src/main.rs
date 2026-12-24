//! `contar`: conta de 1 a 5 e, entre um número e outro, fica 30 ms
//! ocupando o processador (sem dormir). Com dois `contar` ao mesmo tempo,
//! as linhas dos dois se alternam: é o agendador do núcleo tirando a vez
//! de um e dando ao outro a cada tique do relógio.

#![no_std]
#![no_main]

use libupaon::{imprimirln, meu_pid, tempo};

libupaon::programa!(principal);

const ATE: u32 = 5;
const OCUPADO_MS: u64 = 30;

fn principal() -> i32 {
    let pid = meu_pid();
    for i in 1..=ATE {
        imprimirln!("contar {pid}: {i} de {ATE}");
        let fim = tempo() + OCUPADO_MS;
        while tempo() < fim {
            core::hint::spin_loop();
        }
    }
    0
}
