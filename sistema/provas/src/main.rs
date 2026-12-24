//! `provas`: testes que só fazem sentido de dentro de um programa em modo
//! usuário. Conferem as chamadas de sistema, a recusa de endereços que não
//! são do programa e, no fim, que ler a memória do núcleo encerra o
//! programa em vez de derrubar o sistema.
//!
//! Cada prova escreve "ok" ou "FALHOU". O `cargo xtask testar` roda este
//! programa no QEMU e falha se aparecer "FALHOU".

#![no_std]
#![no_main]

use libupaon::abi::{chamada, descritor, erro, memoria};
use libupaon::{bruto, dormir, imprimirln, info_sistema, meu_pid, tempo};

libupaon::programa!(principal);

/// Uma constante: fica numa página só de leitura do programa.
static SO_LEITURA: [u8; 16] = [0; 16];

type Prova = (&'static str, fn() -> bool);

const PROVAS: &[Prova] = &[
    ("meu_pid devolve um número de processo", || meu_pid() > 0),
    ("info_sistema diz o nome do sistema", || {
        let mut espaco = [0u8; 64];
        info_sistema(&mut espaco).is_ok_and(|s| s.starts_with("Upaon "))
    }),
    ("escrever recusa endereço do núcleo", || {
        escrever_bruto(descritor::SAIDA, 0xffff_ffff_8000_0000, 8) == erro::ENDERECO_INVALIDO
    }),
    ("escrever recusa endereço sem nada mapeado", || {
        escrever_bruto(descritor::SAIDA, memoria::MENOR_ENDERECO as usize, 8)
            == erro::ENDERECO_INVALIDO
    }),
    ("escrever recusa tamanho que passa do fim", || {
        escrever_bruto(descritor::SAIDA, SO_LEITURA.as_ptr() as usize, usize::MAX)
            == erro::ENDERECO_INVALIDO
    }),
    ("escrever recusa descritor que não existe", || {
        escrever_bruto(7, SO_LEITURA.as_ptr() as usize, 1) == erro::DESCRITOR_INVALIDO
    }),
    ("o núcleo não escreve numa página só de leitura", || {
        // SEGURANÇA: o núcleo deve recusar; se escrevesse, seria numa
        // constante deste programa, e a prova falharia logo abaixo.
        let resposta = unsafe {
            bruto::chamada2(
                chamada::INFO_SISTEMA,
                SO_LEITURA.as_ptr() as usize,
                SO_LEITURA.len(),
            )
        };
        resposta == erro::ENDERECO_INVALIDO && SO_LEITURA.iter().all(|&b| b == 0)
    }),
    ("chamada que não existe dá erro", || {
        // SEGURANÇA: chamada sem ponteiros.
        unsafe { bruto::chamada0(999) == erro::CHAMADA_DESCONHECIDA }
    }),
    ("dormir 50 ms passa pelo menos 50 ms", || {
        let antes = tempo();
        dormir(50);
        tempo() - antes >= 50
    }),
];

fn escrever_bruto(descritor: usize, endereco: usize, tamanho: usize) -> isize {
    // SEGURANÇA: o núcleo só lê; os endereços ruins são o que está em prova.
    unsafe { bruto::chamada3(chamada::ESCREVER, descritor, endereco, tamanho) }
}

fn principal() -> i32 {
    let mut falharam = 0;
    for (nome, prova) in PROVAS {
        if prova() {
            imprimirln!("  ok      {nome}");
        } else {
            falharam += 1;
            imprimirln!("  FALHOU  {nome}");
        }
    }
    imprimirln!(
        "provas: {} passaram, {falharam} falharam",
        PROVAS.len() - falharam
    );
    if falharam > 0 {
        return 1;
    }
    imprimirln!("provas: agora leio a memória do núcleo; o núcleo deve me encerrar.");
    // SEGURANÇA: não é seguro, e é esse o ponto: o processador recusa o
    // acesso e o núcleo encerra este programa.
    let valor = unsafe { core::ptr::read_volatile(0xffff_ffff_8000_0000 as *const u64) };
    imprimirln!("  FALHOU  a leitura da memória do núcleo deu {valor:#x}");
    1
}
