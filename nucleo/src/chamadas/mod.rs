//! Chamadas de sistema: a porta de entrada dos programas no núcleo.
//!
//! A entrada de cada arquitetura (`svc` no ARM, `syscall` no x86_64) pega o
//! número e os argumentos dos registros e chama `tratar`. Os números e os
//! códigos de erro vêm do pacote `upaon-abi`, o mesmo que a `libupaon` usa.
//!
//! Todo endereço que vem de um programa é conferido antes de usado: ele
//! precisa estar na metade baixa, mapeado para o programa e, se o núcleo for
//! escrever, gravável pelo programa. O núcleo copia os bytes pelo mapa
//! direto da memória física, nunca pelo endereço que o programa passou.

use core::fmt::Write;

use upaon_abi::{chamada, descritor, erro, memoria::FIM_USUARIO};

use crate::memoria::{TAMANHO_PAGINA, fisico_para_virtual};
use crate::{console, proc, tempo, texto};

/// Atende uma chamada de sistema e devolve a resposta para o programa.
pub fn tratar(numero: usize, argumentos: [u64; 6]) -> isize {
    let [a, b, c, ..] = argumentos;
    match numero {
        chamada::SAIR => proc::sair(a as i64),
        chamada::ESCREVER => escrever(a as usize, b, c as usize),
        chamada::MEU_PID => proc::atual() as isize,
        chamada::DORMIR => {
            let ms = a.min(u64::MAX / tempo::TIQUES_POR_SEGUNDO);
            // Arredonda para cima e soma um tique, porque o tique atual já
            // começou: dormir 50 ms nunca dura menos de 50 ms.
            let tiques = (ms * tempo::TIQUES_POR_SEGUNDO).div_ceil(1000) + 1;
            proc::dormir(tiques);
            0
        }
        chamada::TEMPO => (tempo::tiques() * 1000 / tempo::TIQUES_POR_SEGUNDO) as isize,
        chamada::INFO_SISTEMA => info_sistema(a, b as usize),
        chamada::CEDER => {
            proc::ceder();
            0
        }
        _ => erro::CHAMADA_DESCONHECIDA,
    }
}

/// Copia bytes entre o núcleo e a memória do programa atual, página por
/// página. `copiar(pedaço_do_núcleo, endereço_no_mapa_direto)`. Devolve
/// `false` (sem copiar nada) se algum pedaço não for do programa ou, com
/// `escrita`, não for gravável.
fn com_memoria_do_programa(
    endereco: u64,
    tamanho: usize,
    escrita: bool,
    mut copiar: impl FnMut(usize, u64, usize),
) -> bool {
    let Some(fim) = endereco.checked_add(tamanho as u64) else {
        return false;
    };
    if fim > FIM_USUARIO {
        return false;
    }
    proc::com_espaco_atual(|espaco| {
        let Some(espaco) = espaco else {
            return false;
        };
        // Confere tudo antes de copiar qualquer coisa.
        let mut pagina = endereco & !(TAMANHO_PAGINA - 1);
        while pagina < fim {
            match espaco.traduzir_usuario(pagina) {
                Some((_, gravavel)) if gravavel || !escrita => {}
                _ => return false,
            }
            pagina += TAMANHO_PAGINA;
        }
        let mut feito = 0usize;
        while feito < tamanho {
            let aqui = endereco + feito as u64;
            let ate_fim_da_pagina = (TAMANHO_PAGINA - (aqui % TAMANHO_PAGINA)) as usize;
            let n = ate_fim_da_pagina.min(tamanho - feito);
            let (fisico, _) = espaco
                .traduzir_usuario(aqui)
                .expect("página conferida acima");
            copiar(feito, fisico_para_virtual(fisico), n);
            feito += n;
        }
        true
    })
}

/// `escrever(descritor, endereco, tamanho)`: por enquanto, a saída e os
/// erros vão para o console (serial e tela).
fn escrever(descritor: usize, endereco: u64, tamanho: usize) -> isize {
    if descritor != descritor::SAIDA && descritor != descritor::ERROS {
        return erro::DESCRITOR_INVALIDO;
    }
    // Confere o pedido inteiro antes de escrever qualquer parte.
    if !com_memoria_do_programa(endereco, tamanho, false, |_, _, _| {}) {
        return erro::ENDERECO_INVALIDO;
    }
    // Copia em pedaços, para não segurar as interrupções desligadas por
    // muito tempo nem precisar de memória do heap.
    const PEDACO: usize = 256;
    let mut feito = 0;
    while feito < tamanho {
        let n = PEDACO.min(tamanho - feito);
        let mut bytes = [0u8; PEDACO];
        let copiou = com_memoria_do_programa(endereco + feito as u64, n, false, |em, origem, k| {
            // SEGURANÇA: `origem` é o mapa direto de uma página do programa,
            // conferida, com `k` bytes até o fim do pedaço.
            unsafe {
                core::ptr::copy_nonoverlapping(origem as *const u8, bytes[em..].as_mut_ptr(), k)
            };
        });
        if !copiou {
            return erro::ENDERECO_INVALIDO;
        }
        for pedaco in bytes[..n].utf8_chunks() {
            console::escrever_fmt(format_args!("{}", pedaco.valid()));
            if !pedaco.invalid().is_empty() {
                console::escrever_fmt(format_args!("\u{FFFD}"));
            }
        }
        feito += n;
    }
    feito as isize
}

/// `info_sistema(endereco, tamanho)`: escreve "Upaon <versão> (<arq>)".
fn info_sistema(endereco: u64, tamanho: usize) -> isize {
    let mut info = texto::TextoFixo::<64>::new();
    let _ = write!(info, "Upaon {} ({})", crate::VERSAO, crate::arq::NOME);
    let bytes = info.como_str().as_bytes();
    let n = bytes.len().min(tamanho);
    let copiou = com_memoria_do_programa(endereco, n, true, |em, destino, k| {
        // SEGURANÇA: `destino` é o mapa direto de uma página gravável do
        // programa, conferida, com `k` bytes até o fim do pedaço.
        unsafe { core::ptr::copy_nonoverlapping(bytes[em..].as_ptr(), destino as *mut u8, k) };
    });
    if copiou {
        n as isize
    } else {
        erro::ENDERECO_INVALIDO
    }
}
