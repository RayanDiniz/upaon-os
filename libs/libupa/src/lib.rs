//! O formato dos pacotes do Upaon, usado pelo `upa` dentro do sistema e
//! pelo `cargo xtask empacotar` e o `upa-assinar` no computador.
//!
//! - [`versao`]: versões semver e requisitos (`>=0.1, <0.2`);
//! - [`texto`]: o pedaço do TOML que os arquivos do `upa` usam;
//! - [`manifesto`]: o `MANIFESTO.toml` de cada pacote;
//! - [`indice`]: o `indice.toml` do repositório;
//! - [`tar`] e [`pacote`]: o `.upa`, um `tar` comprimido com zstd;
//! - [`assinatura`]: chaves e assinaturas Ed25519;
//! - [`resolver`]: que versões instalar;
//! - [`apps`]: as regras de um app de fora (modo desenvolvedor e loja).
//!
//! Não depende do Upaon (nem de `std`), então os testes rodam no computador.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod apps;
pub mod assinatura;
pub mod falhas;
pub mod indice;
pub mod manifesto;
pub mod pacote;
pub mod resolver;
pub mod tar;
pub mod texto;
pub mod versao;

use alloc::string::String;
use alloc::vec::Vec;
use sha2::{Digest, Sha256};

/// O SHA-256 de `dados`, em hexadecimal.
pub fn sha256(dados: &[u8]) -> String {
    hex(&Sha256::digest(dados))
}

/// Bytes em hexadecimal, com letras minúsculas.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITOS: &[u8; 16] = b"0123456789abcdef";
    let mut texto = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        texto.push(DIGITOS[(b >> 4) as usize] as char);
        texto.push(DIGITOS[(b & 15) as usize] as char);
    }
    texto
}

/// O contrário de [`hex`].
pub fn de_hex(texto: &str) -> Option<Vec<u8>> {
    let texto = texto.as_bytes();
    if !texto.len().is_multiple_of(2) {
        return None;
    }
    let digito = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    texto
        .chunks(2)
        .map(|par| Some(digito(par[0])? << 4 | digito(par[1])?))
        .collect()
}

/// Se o caminho de um arquivo de pacote é seguro: relativo, sem `..`, sem
/// partes vazias. Um pacote com outro caminho é recusado, porque poderia
/// gravar fora da pasta dele.
pub fn caminho_seguro(caminho: &str) -> bool {
    !caminho.is_empty()
        && !caminho.starts_with('/')
        && caminho
            .split('/')
            .all(|parte| !parte.is_empty() && parte != "." && parte != "..")
}

/// Se um nome de pacote é válido: letras minúsculas, números e hífen,
/// começando por letra.
pub fn nome_valido(nome: &str) -> bool {
    let mut letras = nome.chars();
    matches!(letras.next(), Some('a'..='z'))
        && nome.len() <= 40
        && letras.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '-'))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn hex_ida_e_volta() {
        assert_eq!(hex(&[0, 1, 0xab, 0xff]), "0001abff");
        assert_eq!(de_hex("0001ABff"), Some(alloc::vec![0, 1, 0xab, 0xff]));
        assert_eq!(de_hex("abc"), None);
        assert_eq!(de_hex("zz"), None);
    }

    #[test]
    fn sha256_conhecido() {
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn caminhos() {
        assert!(caminho_seguro("bin/editar"));
        assert!(!caminho_seguro("/bin/editar"));
        assert!(!caminho_seguro("bin/../config/senhas"));
        assert!(!caminho_seguro("bin//x"));
        assert!(!caminho_seguro(""));
    }

    #[test]
    fn nomes() {
        assert!(nome_valido("editar"));
        assert!(nome_valido("exemplo-adulterado"));
        assert!(!nome_valido("Editar"));
        assert!(!nome_valido("1x"));
        assert!(!nome_valido("a b"));
    }
}
