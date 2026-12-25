//! Comandos de processos: ps, kill e sleep.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::arquivos;
use libupaon::{dormir, eimprimirln, imprimirln, processo};

fn ler_campo(pid: &str, campo: &str) -> String {
    let caminho = format!("/info/processos/{pid}/{campo}");
    arquivos::ler_arquivo(&caminho)
        .map(|d| String::from(String::from_utf8_lossy(&d).trim()))
        .unwrap_or_default()
}

pub fn ps(_args: &[&str]) -> i32 {
    let entradas = match arquivos::listar("/info/processos") {
        Ok(e) => e,
        Err(e) => {
            eimprimirln!("ps: {e}");
            return 1;
        }
    };
    let mut pids: Vec<u32> = entradas
        .iter()
        .filter_map(|e| e.nome.parse().ok())
        .collect();
    pids.sort_unstable();
    imprimirln!("  PID   PAI  ESTADO          NOME");
    for pid in pids {
        let p = format!("{pid}");
        imprimirln!(
            "{pid:>5} {:>5}  {:<15} {}",
            ler_campo(&p, "pai"),
            ler_campo(&p, "estado"),
            ler_campo(&p, "nome")
        );
    }
    0
}

pub fn kill(args: &[&str]) -> i32 {
    if args.is_empty() {
        eimprimirln!("Uso: kill <pid>...");
        return 1;
    }
    let mut codigo = 0;
    for arg in args {
        let resultado = arg
            .parse::<u32>()
            .map_err(|_| libupaon::Erro::ArgumentoInvalido)
            .and_then(processo::matar);
        if let Err(e) = resultado {
            eimprimirln!("kill: {arg}: {e}");
            codigo = 1;
        }
    }
    codigo
}

pub fn sleep(args: &[&str]) -> i32 {
    // Segundos, aceitando fração com ponto: "0.5" espera meio segundo.
    let Some(texto) = args.first() else {
        eimprimirln!("Uso: sleep <segundos>");
        return 1;
    };
    let (inteiro, fracao) = texto.split_once('.').unwrap_or((texto, ""));
    let segundos: Option<u64> = inteiro.parse().ok();
    let milesimos: u64 = fracao
        .chars()
        .chain(core::iter::repeat('0'))
        .take(3)
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    match segundos {
        Some(s) => {
            dormir(s * 1000 + milesimos);
            0
        }
        None => {
            eimprimirln!("sleep: número inválido: {texto}");
            1
        }
    }
}
