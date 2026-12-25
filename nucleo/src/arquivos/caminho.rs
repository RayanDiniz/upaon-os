//! Caminhos: juntar com a pasta atual e tirar `.` e `..`.

use alloc::string::String;
use alloc::vec::Vec;

use upaon_abi::erro;

/// Tamanho máximo de um caminho.
pub const MAXIMO: usize = 1024;

/// Caminho absoluto e sem `.`, `..` nem barras repetidas. `caminho` pode
/// ser relativo a `pasta_atual`. `..` na raiz fica na raiz.
pub fn normalizar(pasta_atual: &str, caminho: &str) -> Result<String, isize> {
    if caminho.is_empty() || caminho.len() > MAXIMO || caminho.contains('\0') {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut partes: Vec<&str> = Vec::new();
    let base = if caminho.starts_with('/') {
        ""
    } else {
        pasta_atual
    };
    for parte in base.split('/').chain(caminho.split('/')) {
        match parte {
            "" | "." => {}
            ".." => {
                partes.pop();
            }
            nome => partes.push(nome),
        }
    }
    let mut saida = String::with_capacity(caminho.len() + 1);
    for parte in &partes {
        saida.push('/');
        saida.push_str(parte);
    }
    if saida.is_empty() {
        saida.push('/');
    }
    if saida.len() > MAXIMO {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    Ok(saida)
}

/// Separa um caminho absoluto em pasta e nome: `/a/b` vira (`/a`, `b`).
pub fn separar(caminho: &str) -> (&str, &str) {
    match caminho.rfind('/') {
        Some(0) => ("/", &caminho[1..]),
        Some(i) => (&caminho[..i], &caminho[i + 1..]),
        None => ("/", caminho),
    }
}

/// As partes de um caminho relativo dentro de um sistema de arquivos.
pub fn partes(relativo: &str) -> impl Iterator<Item = &str> {
    relativo.split('/').filter(|p| !p.is_empty())
}
