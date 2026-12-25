//! Comandos de processos: procs, fecha e espera.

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

pub fn procs(_args: &[&str]) -> i32 {
    let entradas = match arquivos::listar("/info/processos") {
        Ok(e) => e,
        Err(e) => {
            eimprimirln!("procs: {e}");
            return 1;
        }
    };
    let mut pids: Vec<u32> = entradas
        .iter()
        .filter_map(|e| e.nome.parse().ok())
        .collect();
    pids.sort_unstable();
    let contas = libcontas::Contas::ler().unwrap_or_default();
    imprimirln!("  PID   PAI  USUÁRIO   ESTADO          NOME");
    for pid in pids {
        let p = format!("{pid}");
        let usuario = ler_campo(&p, "usuario");
        let usuario = usuario
            .parse()
            .map(|uid| contas.nome_do_usuario(uid))
            .unwrap_or(usuario);
        imprimirln!(
            "{pid:>5} {:>5}  {:<9} {:<15} {}",
            ler_campo(&p, "pai"),
            usuario,
            ler_campo(&p, "estado"),
            ler_campo(&p, "nome")
        );
    }
    0
}

pub fn fecha(args: &[&str]) -> i32 {
    if args.is_empty() {
        eimprimirln!("Uso: fecha <pid>...");
        return 1;
    }
    let mut codigo = 0;
    for arg in args {
        let resultado = arg
            .parse::<u32>()
            .map_err(|_| libupaon::Erro::ArgumentoInvalido)
            .and_then(processo::matar);
        if let Err(e) = resultado {
            eimprimirln!("fecha: {arg}: {e}");
            codigo = 1;
        }
    }
    codigo
}

pub fn espera(args: &[&str]) -> i32 {
    // Segundos, aceitando fração com ponto: "0.5" espera meio segundo.
    let Some(texto) = args.first() else {
        eimprimirln!("Uso: espera <segundos>");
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
            eimprimirln!("espera: número inválido: {texto}");
            1
        }
    }
}
