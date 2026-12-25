//! `tarfs`: os programas do initrd, só para leitura, sem copiar nada (os
//! arquivos são lidos direto da memória onde o Limine deixou o `tar`).
//!
//! Mostra os arquivos do `tar` que começam com um prefixo, por exemplo
//! `bin/`, numa pasta só. Links do `tar` (tipo `1`) viram cópias do arquivo
//! de verdade: é assim que `ls`, `cat` e os outros comandos apontam para o
//! programa `base`.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use upaon_abi::{erro, tipo};

use crate::proc::initrd;

/// Conteúdo de um arquivo, ou erro.
pub fn abrir(prefixo: &str, relativo: &str) -> Result<&'static [u8], isize> {
    let relativo = relativo.trim_matches('/');
    if relativo.is_empty() {
        return Err(erro::E_PASTA);
    }
    if relativo.contains('/') {
        return Err(erro::NAO_ENCONTRADO);
    }
    let mut caminho = String::with_capacity(prefixo.len() + relativo.len());
    caminho.push_str(prefixo);
    caminho.push_str(relativo);
    initrd::achar(&caminho)
        .map(|a| a.dados)
        .ok_or(erro::NAO_ENCONTRADO)
}

pub fn info(prefixo: &str, relativo: &str) -> Result<(u8, u64), isize> {
    if relativo.trim_matches('/').is_empty() {
        return Ok((tipo::PASTA, 0));
    }
    abrir(prefixo, relativo).map(|dados| (tipo::ARQUIVO, dados.len() as u64))
}

pub fn listar(prefixo: &str, relativo: &str) -> Result<Vec<(u8, String)>, isize> {
    if !relativo.trim_matches('/').is_empty() {
        return Err(match info(prefixo, relativo) {
            Ok(_) => erro::NAO_E_PASTA,
            Err(e) => e,
        });
    }
    let mut nomes: Vec<(u8, String)> = initrd::arquivos()
        .filter_map(|a| a.caminho.strip_prefix(prefixo))
        .filter(|nome| !nome.is_empty() && !nome.contains('/'))
        .map(|nome| (tipo::ARQUIVO, nome.to_string()))
        .collect();
    nomes.sort();
    Ok(nomes)
}
