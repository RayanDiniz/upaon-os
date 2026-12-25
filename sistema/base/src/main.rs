//! `base`: os comandos básicos do Upaon num binário só, como o BusyBox.
//!
//! Cada comando é um link para este programa em `/sistema/atual/bin`; o
//! nome com que ele foi chamado (o primeiro argumento) diz qual comando
//! rodar. `base <comando> ...` também funciona.

#![no_std]
#![no_main]

extern crate alloc;

mod arquivos;
mod processos;
mod sistema;
mod texto;

use alloc::string::String;
use alloc::vec::Vec;

use libupaon::{argumentos, eimprimirln, imprimirln};

libupaon::programa!(principal);

type Comando = fn(&[&str]) -> i32;

/// Os comandos, em ordem alfabética, com uma linha de ajuda. O `xtask`
/// cria um link em `/sistema/atual/bin` para cada nome desta lista.
const COMANDOS: &[(&str, Comando, &str)] = &[
    ("ajuda", ajuda, "mostra os comandos"),
    ("cat", arquivos::cat, "mostra o conteúdo de arquivos"),
    ("clear", sistema::clear, "limpa a tela"),
    ("cp", arquivos::cp, "copia um arquivo"),
    ("desligar", sistema::desligar, "desliga o aparelho"),
    ("echo", texto::echo, "escreve o texto"),
    (
        "grep",
        texto::grep,
        "mostra as linhas que têm um texto (-v: as que não têm, -i: sem maiúsculas)",
    ),
    ("head", texto::head, "primeiras linhas (-n N)"),
    ("kill", processos::kill, "encerra processos pelo número"),
    (
        "ls",
        arquivos::ls,
        "lista uma pasta (-l: tipo e tamanho, -a: ocultos)",
    ),
    ("mem", sistema::mem, "memória do aparelho"),
    (
        "mkdir",
        arquivos::mkdir,
        "cria pastas (-p: com as pastas do caminho)",
    ),
    ("mv", arquivos::mv, "move ou renomeia"),
    ("ps", processos::ps, "lista os processos"),
    ("pwd", arquivos::pwd, "mostra a pasta atual"),
    ("reiniciar", sistema::reiniciar, "reinicia o aparelho"),
    ("rm", arquivos::rm, "remove arquivos (-r: pastas também)"),
    ("rmdir", arquivos::rmdir, "remove pastas vazias"),
    ("sleep", processos::sleep, "espera alguns segundos"),
    ("tail", texto::tail, "últimas linhas (-n N)"),
    ("touch", arquivos::touch, "cria um arquivo vazio"),
    ("uptime", sistema::uptime, "há quanto tempo está ligado"),
    (
        "ver",
        sistema::ver,
        "versão do Upaon, arquitetura e aparelho",
    ),
    ("wc", texto::wc, "conta linhas, palavras e bytes"),
];

fn principal() -> i32 {
    let mut args: Vec<&str> = argumentos().collect();
    let mut nome = args.first().copied().unwrap_or("base");
    nome = nome.rsplit('/').next().unwrap_or(nome);
    if nome == "base" {
        args.remove(0);
        match args.first() {
            Some(&primeiro) => nome = primeiro,
            None => {
                imprimirln!("Uso: base <comando> [argumentos]. Os comandos saem em \"ajuda\".");
                return 1;
            }
        }
    }
    match COMANDOS.iter().find(|(n, _, _)| *n == nome) {
        Some((_, comando, _)) => comando(args.get(1..).unwrap_or(&[])),
        None => {
            eimprimirln!("base: comando desconhecido: {nome}");
            127
        }
    }
}

fn ajuda(_args: &[&str]) -> i32 {
    imprimirln!("Comandos básicos:");
    for (nome, _, ajuda) in COMANDOS {
        imprimirln!("  {nome:<10} {ajuda}");
    }
    imprimirln!(
        "No shell mare: cd, exit e ajuda; | liga comandos, > e >> gravam, < lê, & roda ao fundo."
    );
    imprimirln!("Outros programas: diario, farol lista, ola, contar, provas.");
    0
}

/// Separa as opções que começam com `-` (letras juntas, como `-la`) do
/// resto. Devolve as letras das opções e os outros argumentos.
pub fn opcoes<'a>(args: &[&'a str]) -> (String, Vec<&'a str>) {
    let mut letras = String::new();
    let mut resto = Vec::new();
    let mut so_argumentos = false;
    for &arg in args {
        if !so_argumentos && arg == "--" {
            so_argumentos = true;
        } else if !so_argumentos && arg.len() > 1 && arg.starts_with('-') {
            letras.push_str(&arg[1..]);
        } else {
            resto.push(arg);
        }
    }
    (letras, resto)
}
