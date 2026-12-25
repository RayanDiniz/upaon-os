//! Cópia de bytes entre o núcleo e a memória do programa atual.

use alloc::string::String;

use upaon_abi::{erro, memoria::FIM_USUARIO};

use crate::memoria::{TAMANHO_PAGINA, fisico_para_virtual};
use crate::proc;

/// Percorre a memória do programa atual, página por página, chamando
/// `copiar(deslocamento, endereço_no_mapa_direto, tamanho)`. Confere tudo
/// antes de copiar qualquer coisa: o intervalo inteiro precisa ser do
/// programa e, com `escrita`, gravável por ele.
fn com_memoria(
    endereco: u64,
    tamanho: usize,
    escrita: bool,
    mut copiar: impl FnMut(usize, u64, usize),
) -> Result<(), isize> {
    let fim = endereco
        .checked_add(tamanho as u64)
        .ok_or(erro::ENDERECO_INVALIDO)?;
    if fim > FIM_USUARIO {
        return Err(erro::ENDERECO_INVALIDO);
    }
    if tamanho == 0 {
        return Ok(());
    }
    proc::com_espaco_atual(|espaco| {
        let espaco = espaco.ok_or(erro::ENDERECO_INVALIDO)?;
        let mut pagina = endereco & !(TAMANHO_PAGINA - 1);
        while pagina < fim {
            match espaco.traduzir_usuario(pagina) {
                Some((_, gravavel)) if gravavel || !escrita => {}
                _ => return Err(erro::ENDERECO_INVALIDO),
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
        Ok(())
    })
}

/// Confere que o intervalo é do programa (e gravável, com `escrita`).
pub fn conferir(endereco: u64, tamanho: usize, escrita: bool) -> Result<(), isize> {
    com_memoria(endereco, tamanho, escrita, |_, _, _| {})
}

/// Copia `destino.len()` bytes do programa para o núcleo.
pub fn ler_bytes(endereco: u64, destino: &mut [u8]) -> Result<(), isize> {
    com_memoria(endereco, destino.len(), false, |em, origem, n| {
        // SEGURANÇA: `origem` é o mapa direto de uma página do programa,
        // conferida, com `n` bytes até o fim do pedaço.
        unsafe {
            core::ptr::copy_nonoverlapping(origem as *const u8, destino[em..].as_mut_ptr(), n)
        };
    })
}

/// Copia bytes do núcleo para o programa.
pub fn escrever_bytes(endereco: u64, origem: &[u8]) -> Result<(), isize> {
    com_memoria(endereco, origem.len(), true, |em, destino, n| {
        // SEGURANÇA: `destino` é o mapa direto de uma página gravável do
        // programa, conferida, com `n` bytes até o fim do pedaço.
        unsafe { core::ptr::copy_nonoverlapping(origem[em..].as_ptr(), destino as *mut u8, n) };
    })
}

/// Lê um texto UTF-8 do programa, de até `maximo` bytes.
pub fn ler_texto(endereco: u64, tamanho: usize, maximo: usize) -> Result<String, isize> {
    if tamanho > maximo {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut bytes = alloc::vec![0u8; tamanho];
    ler_bytes(endereco, &mut bytes)?;
    String::from_utf8(bytes).map_err(|_| erro::ARGUMENTO_INVALIDO)
}
