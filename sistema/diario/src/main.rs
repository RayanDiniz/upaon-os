//! `diario`: mostra os diários do Upaon.
//!
//! - `diario`: o diário do núcleo (`/info/diario`) e o de cada serviço
//!   (`/estado/diario/*.log`);
//! - `diario -s nome`: só um (`nucleo` é o do núcleo);
//! - `diario -n N`: só as últimas N linhas de cada.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::{argumentos, arquivos, eimprimirln, imprimir, imprimirln};

libupaon::programa!(principal);

const DIARIO_NUCLEO: &str = "/info/diario";
const PASTA_DIARIOS: &str = "/estado/diario";

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    let mut linhas: Option<usize> = None;
    let mut so: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        match (args[i], args.get(i + 1)) {
            ("-n", Some(n)) => match n.parse() {
                Ok(n) => linhas = Some(n),
                Err(_) => return uso(),
            },
            ("-s", Some(nome)) => so = Some(nome),
            _ => return uso(),
        }
        i += 2;
    }
    let mut diarios: Vec<(String, String)> =
        Vec::from([(String::from("nucleo"), String::from(DIARIO_NUCLEO))]);
    if let Ok(mut entradas) = arquivos::listar(PASTA_DIARIOS) {
        entradas.sort_by(|a, b| a.nome.cmp(&b.nome));
        for entrada in entradas {
            if let Some(nome) = entrada.nome.strip_suffix(".log") {
                diarios.push((nome.into(), format!("{PASTA_DIARIOS}/{}", entrada.nome)));
            }
        }
    }
    if let Some(so) = so {
        diarios.retain(|(nome, _)| nome == so);
        if diarios.is_empty() {
            eimprimirln!("diario: não há diário \"{so}\"");
            return 1;
        }
    }
    let varios = diarios.len() > 1;
    for (nome, caminho) in &diarios {
        if varios {
            imprimirln!("== {nome} ==");
        }
        match arquivos::ler_arquivo(caminho) {
            Ok(bytes) => mostrar(&String::from_utf8_lossy(&bytes), linhas),
            Err(e) => eimprimirln!("diario: {caminho}: {e}"),
        }
    }
    0
}

fn mostrar(texto: &str, linhas: Option<usize>) {
    let todas: Vec<&str> = texto.lines().collect();
    let inicio = linhas.map_or(0, |n| todas.len().saturating_sub(n));
    for linha in &todas[inicio..] {
        imprimir!("{linha}\n");
    }
}

fn uso() -> i32 {
    eimprimirln!("Uso: diario [-n linhas] [-s nome]   (nucleo é o diário do núcleo)");
    1
}
