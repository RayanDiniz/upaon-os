//! `base`: os comandos básicos do Upaon num binário só, como o BusyBox.
//!
//! Cada comando é um link para este programa em `/sistema/atual/bin`; o
//! nome com que ele foi chamado (o primeiro argumento) diz qual comando
//! rodar. `base <comando> ...` também funciona.
//!
//! Os comandos têm nome em português, e o nome do Unix de cada um (`ls`,
//! `cat`...) também funciona, como atalho: os dois rodam o mesmo comando.

#![no_std]
#![no_main]

extern crate alloc;

mod arquivos;
mod processos;
mod rede;
mod sistema;
mod texto;

use alloc::string::String;
use alloc::vec::Vec;

use libupaon::{argumentos, eimprimirln, imprimirln};

libupaon::programa!(principal);

type Comando = fn(&[&str]) -> i32;

/// Os comandos, em ordem alfabética, com uma linha de ajuda. O `xtask`
/// cria um link em `/sistema/atual/bin` para cada nome desta lista e de
/// `ATALHOS`.
const COMANDOS: &[(&str, Comando, &str)] = &[
    ("ajuda", ajuda, "mostra os comandos"),
    (
        "apaga",
        arquivos::apaga,
        "remove arquivos (-r: pastas também)",
    ),
    (
        "busca",
        texto::busca,
        "linhas com um texto (-v: sem, -i: sem maiúsculas)",
    ),
    (
        "baixar",
        rede::baixar,
        "baixa um arquivo por HTTP ou HTTPS (baixar https://... [arquivo])",
    ),
    (
        "conexoes",
        rede::conexoes,
        "conexões TCP abertas e portas em escuta",
    ),
    ("conta", texto::conta, "conta linhas, palavras e bytes"),
    ("copia", arquivos::copia, "copia um arquivo"),
    ("desligar", sistema::desligar, "desliga o aparelho"),
    (
        "desmonta",
        arquivos::desmonta,
        "desmonta o disco de uma pasta",
    ),
    ("discos", arquivos::discos, "lista os discos"),
    ("diz", texto::diz, "escreve o texto"),
    ("dns", rede::dns, "descobre o endereço IP de um nome"),
    (
        "dono",
        arquivos::dono,
        "muda o dono de arquivos (dono usuário[:grupo] arquivo)",
    ),
    ("espera", processos::espera, "espera alguns segundos"),
    ("fecha", processos::fecha, "encerra processos pelo número"),
    ("fim", texto::fim, "últimas linhas (-n N)"),
    ("inicio", texto::inicio, "primeiras linhas (-n N)"),
    ("ligado", sistema::ligado, "há quanto tempo está ligado"),
    (
        "data",
        sistema::data,
        "a data e a hora (UTC) do relógio do aparelho",
    ),
    ("limpa", sistema::limpa, "limpa a tela"),
    (
        "lista",
        arquivos::lista,
        "lista uma pasta (-l: tipo e tamanho, -a: ocultos)",
    ),
    ("mem", sistema::mem, "memória do aparelho"),
    (
        "monta",
        arquivos::monta,
        "monta um disco numa pasta (sem nada: mostra os montados)",
    ),
    ("mostra", arquivos::mostra, "mostra o conteúdo de arquivos"),
    ("move", arquivos::mover, "move ou renomeia"),
    ("novo", arquivos::novo, "cria um arquivo vazio"),
    ("onde", arquivos::onde, "mostra a pasta atual"),
    (
        "pasta",
        arquivos::pasta,
        "cria pastas (-p: com as pastas do caminho)",
    ),
    (
        "permissoes",
        arquivos::permissoes,
        "muda as permissões (permissoes 644 arquivo)",
    ),
    (
        "ping",
        rede::ping,
        "testa se outra máquina responde (-c vezes)",
    ),
    ("procs", processos::procs, "lista os processos"),
    ("quem", sistema::quem, "o usuário e os grupos"),
    (
        "rede",
        rede::rede,
        "interfaces de rede (rede dhcp|fixo|desliga <interface>)",
    ),
    ("reiniciar", sistema::reiniciar, "reinicia o aparelho"),
    ("tirapasta", arquivos::tirapasta, "remove pastas vazias"),
    (
        "usb",
        sistema::usb,
        "lista os aparelhos USB (porta, velocidade, id e o que é)",
    ),
    (
        "ver",
        sistema::ver,
        "versão do Upaon, arquitetura e aparelho",
    ),
];

/// Os nomes do Unix, como atalhos: (atalho, comando).
const ATALHOS: &[(&str, &str)] = &[
    ("cat", "mostra"),
    ("chmod", "permissoes"),
    ("chown", "dono"),
    ("clear", "limpa"),
    ("cp", "copia"),
    ("echo", "diz"),
    ("grep", "busca"),
    ("ifconfig", "rede"),
    ("head", "inicio"),
    ("id", "quem"),
    ("kill", "fecha"),
    ("lsblk", "discos"),
    ("lsusb", "usb"),
    ("ls", "lista"),
    ("mkdir", "pasta"),
    ("mount", "monta"),
    ("mv", "move"),
    ("netstat", "conexoes"),
    ("nslookup", "dns"),
    ("ps", "procs"),
    ("pwd", "onde"),
    ("rm", "apaga"),
    ("rmdir", "tirapasta"),
    ("sleep", "espera"),
    ("tail", "fim"),
    ("touch", "novo"),
    ("umount", "desmonta"),
    ("uptime", "ligado"),
    ("date", "data"),
    ("wc", "conta"),
    ("wget", "baixar"),
    ("whoami", "quem"),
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
    if let Some((_, comando)) = ATALHOS.iter().find(|(atalho, _)| *atalho == nome) {
        nome = comando;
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
    imprimirln!("Comandos básicos (entre parênteses, o nome do Unix, que também funciona):");
    for (nome, _, ajuda) in COMANDOS {
        let nome = match ATALHOS.iter().find(|(_, comando)| comando == nome) {
            Some((atalho, _)) => alloc::format!("{nome} ({atalho})"),
            None => String::from(*nome),
        };
        imprimirln!("  {nome:<18} {ajuda}");
    }
    imprimirln!(
        "No shell mare: cd, exit e ajuda; | liga comandos, > e >> gravam, < lê, & roda ao fundo."
    );
    imprimirln!("Outros programas: editar, diario, farol lista, ola, contar, provas.");
    imprimirln!("Contas: contas, senha, elevar <comando> (roda como raiz).");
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
