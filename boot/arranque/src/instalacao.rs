//! O `tar` de instalação (Etapa 11), montado na memória a partir da
//! partição de boot da imagem.
//!
//! A partição de boot da imagem não pode passar de 32 MiB: o firmware de
//! vários computadores, e o do VirtualBox, só leem do CD a quantidade de
//! setores que o catálogo El Torito diz, e esse número tem 16 bits (no
//! máximo 65535 setores de 512 bytes). Por isso a imagem não guarda uma
//! segunda cópia do núcleo e do initrd: ela traz só a lista do que vai em
//! `esp/` (`boot/instalacao.lista`) e o repositório de pacotes
//! (`boot/instalacao/repositorio.tar`), e o `tar` inteiro é montado aqui.

use alloc::string::String;
use alloc::vec::Vec;

const BLOCO: usize = 512;

/// Monta o `tar` de instalação, lendo os arquivos com `ler`. `None` se a
/// imagem não tiver a lista.
pub fn montar(ler: impl Fn(&str) -> Result<Vec<u8>, String>) -> Option<Result<Vec<u8>, String>> {
    let lista = ler("\\boot\\instalacao.lista").ok()?;
    Some(montar_com_lista(&lista, ler))
}

fn montar_com_lista(
    lista: &[u8],
    ler: impl Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    let lista = core::str::from_utf8(lista).map_err(|_| String::from("lista inválida"))?;
    let mut tar = Vec::new();
    for linha in lista.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (destino, origem) = linha
            .split_once(' ')
            .ok_or_else(|| alloc::format!("linha inválida na lista: {linha}"))?;
        let dados = ler(&caminho_uefi(origem))?;
        tar.extend_from_slice(&cabecalho(destino, dados.len())?);
        tar.extend_from_slice(&dados);
        tar.resize(tar.len().next_multiple_of(BLOCO), 0);
    }
    // O repositório já é um `tar`, com os dois blocos zerados do fim.
    let repositorio = ler("\\boot\\instalacao\\repositorio.tar")?;
    tar.extend_from_slice(&repositorio);
    Ok(tar)
}

/// `boot/x` vira `\boot\x`, o jeito do UEFI.
fn caminho_uefi(caminho: &str) -> String {
    let mut s = String::from("\\");
    s.extend(caminho.chars().map(|c| if c == '/' { '\\' } else { c }));
    s
}

fn octal(campo: &mut [u8], mut valor: usize) {
    // Dígitos em octal, com zeros à esquerda e um NUL no fim.
    let fim = campo.len() - 1;
    campo[fim] = 0;
    for i in (0..fim).rev() {
        campo[i] = b'0' + (valor % 8) as u8;
        valor /= 8;
    }
}

/// O cabeçalho `ustar` de um arquivo comum, como o do `xtask`.
fn cabecalho(caminho: &str, tamanho: usize) -> Result<[u8; BLOCO], String> {
    if caminho.len() >= 100 || !caminho.is_ascii() {
        return Err(alloc::format!("nome grande demais na lista: {caminho}"));
    }
    let mut c = [0u8; BLOCO];
    c[..caminho.len()].copy_from_slice(caminho.as_bytes());
    octal(&mut c[100..108], 0o644);
    octal(&mut c[108..116], 0);
    octal(&mut c[116..124], 0);
    octal(&mut c[124..136], tamanho);
    octal(&mut c[136..148], 0);
    c[156] = b'0';
    c[257..263].copy_from_slice(b"ustar\0");
    c[263..265].copy_from_slice(b"00");
    c[148..156].fill(b' ');
    let soma: usize = c.iter().map(|&b| b as usize).sum();
    octal(&mut c[148..155], soma);
    c[155] = b' ';
    Ok(c)
}
