//! Comandos de texto: diz, busca, inicio, fim e conta.

use alloc::string::String;
use alloc::vec::Vec;

use libupaon::abi::descritor;
use libupaon::arquivos::{self, Arquivo};
use libupaon::{eimprimirln, imprimir, imprimirln};

use crate::opcoes;

pub fn diz(args: &[&str]) -> i32 {
    let (sem_linha, args) = match args.first() {
        Some(&"-n") => (true, &args[1..]),
        _ => (false, args),
    };
    let mut texto = String::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            texto.push(' ');
        }
        texto.push_str(arg);
    }
    if !sem_linha {
        texto.push('\n');
    }
    imprimir!("{texto}");
    0
}

/// Lê os arquivos dados (ou a entrada padrão, sem nenhum) inteiros.
fn ler_entradas(comando: &str, caminhos: &[&str]) -> Result<Vec<u8>, ()> {
    if caminhos.is_empty() {
        return Arquivo::do_descritor(descritor::ENTRADA)
            .ler_tudo()
            .map_err(|e| eimprimirln!("{comando}: {e}"));
    }
    let mut tudo = Vec::new();
    for caminho in caminhos {
        match arquivos::ler_arquivo(caminho) {
            Ok(dados) => tudo.extend_from_slice(&dados),
            Err(e) => {
                eimprimirln!("{comando}: {caminho}: {e}");
                return Err(());
            }
        }
    }
    Ok(tudo)
}

fn linhas(dados: &[u8]) -> impl Iterator<Item = String> + '_ {
    dados
        .split_inclusive(|&b| b == b'\n')
        .map(|l| String::from_utf8_lossy(l).into_owned())
}

pub fn busca(args: &[&str]) -> i32 {
    let (letras, resto) = opcoes(args);
    let Some((padrao, caminhos)) = resto.split_first() else {
        eimprimirln!("Uso: busca [-v] [-i] <texto> [arquivos]");
        return 2;
    };
    let inverter = letras.contains('v');
    let sem_maiusculas = letras.contains('i');
    let padrao = if sem_maiusculas {
        padrao.to_lowercase()
    } else {
        String::from(*padrao)
    };
    let Ok(dados) = ler_entradas("busca", caminhos) else {
        return 2;
    };
    let mut achou = false;
    for linha in linhas(&dados) {
        let tem = if sem_maiusculas {
            linha.to_lowercase().contains(&padrao)
        } else {
            linha.contains(padrao.as_str())
        };
        if tem != inverter {
            achou = true;
            imprimir!("{linha}");
            if !linha.ends_with('\n') {
                imprimirln!();
            }
        }
    }
    if achou { 0 } else { 1 }
}

/// O número de `-n N` (ou o padrão, 10), e o resto dos argumentos.
fn numero_de_linhas<'a>(args: &[&'a str]) -> Result<(usize, Vec<&'a str>), ()> {
    let mut n = 10;
    let mut resto = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-n" {
            n = args.get(i + 1).and_then(|v| v.parse().ok()).ok_or(())?;
            i += 1;
        } else {
            resto.push(args[i]);
        }
        i += 1;
    }
    Ok((n, resto))
}

pub fn inicio(args: &[&str]) -> i32 {
    let Ok((n, caminhos)) = numero_de_linhas(args) else {
        eimprimirln!("Uso: inicio [-n N] [arquivos]");
        return 1;
    };
    let Ok(dados) = ler_entradas("inicio", &caminhos) else {
        return 1;
    };
    for linha in linhas(&dados).take(n) {
        imprimir!("{linha}");
    }
    0
}

pub fn fim(args: &[&str]) -> i32 {
    let Ok((n, caminhos)) = numero_de_linhas(args) else {
        eimprimirln!("Uso: fim [-n N] [arquivos]");
        return 1;
    };
    let Ok(dados) = ler_entradas("fim", &caminhos) else {
        return 1;
    };
    let todas: Vec<String> = linhas(&dados).collect();
    for linha in &todas[todas.len().saturating_sub(n)..] {
        imprimir!("{linha}");
    }
    0
}

pub fn conta(args: &[&str]) -> i32 {
    let (letras, caminhos) = opcoes(args);
    let Ok(dados) = ler_entradas("conta", &caminhos) else {
        return 1;
    };
    let linhas = dados.iter().filter(|&&b| b == b'\n').count();
    let palavras = String::from_utf8_lossy(&dados).split_whitespace().count();
    let bytes = dados.len();
    match letras.as_str() {
        "l" => imprimirln!("{linhas}"),
        "w" => imprimirln!("{palavras}"),
        "c" => imprimirln!("{bytes}"),
        _ => imprimirln!("{linhas:>7} {palavras:>7} {bytes:>7}"),
    }
    0
}
