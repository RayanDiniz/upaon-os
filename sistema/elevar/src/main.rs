//! `elevar <comando>`: roda um comando como raiz, como o `sudo` (Etapa 7).
//!
//! O `elevar` é da raiz e tem a marca `COMO_DONO`: o núcleo o roda com o
//! usuário efetivo raiz, mas sabe quem chamou. Ele confere em
//! `/config/elevar.toml` se essa pessoa pode rodar o comando, pede a senha
//! dela (a da própria pessoa, não a da raiz) e lembra por 5 minutos. Cada
//! uso, e cada recusa, fica em `/estado/diario/elevar.log`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libcontas::{ARQUIVO_ELEVAR, Contas, senhas};
use libupaon::abi::modo;
use libupaon::arquivos::{self, Arquivo};
use libupaon::processo::{self, HERDAR};
use libupaon::{argumentos, eimprimirln};

libupaon::programa!(principal);

const ARQUIVO_DIARIO: &str = "/estado/diario/elevar.log";
/// Onde o `elevar` anota quando cada pessoa deu a senha.
const PASTA_LEMBRAR: &str = "/estado/elevar";
const LEMBRAR_MS: u64 = 5 * 60 * 1000;
const TENTATIVAS: usize = 3;
const PASTA_PROGRAMAS: &str = "/sistema/atual/bin";

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    let Some(&comando) = args.first() else {
        eimprimirln!("Uso: elevar <comando> [argumentos]");
        return 1;
    };
    let eu = libupaon::usuario::quem_sou();
    if eu.uid_efetivo != 0 {
        eimprimirln!(
            "elevar: o programa elevar precisa ser da raiz e ter a marca de rodar como dono"
        );
        return 1;
    }
    if eu.uid != 0 && !autorizar(eu.uid, comando) {
        return 1;
    }
    // Daqui em diante, raiz de verdade: o comando também é raiz.
    if let Err(e) = libupaon::usuario::trocar(0, 0, &[]) {
        eimprimirln!("elevar: {e}");
        return 1;
    }
    let caminho = if comando.contains('/') {
        comando.to_string()
    } else {
        format!("{PASTA_PROGRAMAS}/{comando}")
    };
    match processo::criar(&caminho, &args, [HERDAR; 3]) {
        Ok(pid) => match processo::esperar(pid, false) {
            Ok(Some((_, codigo))) => codigo as i32,
            _ => 1,
        },
        Err(e) => {
            eimprimirln!("elevar: {comando}: {e}");
            127
        }
    }
}

/// Confere a regra e a senha de quem chamou.
fn autorizar(uid: u32, comando: &str) -> bool {
    let contas = Contas::ler().unwrap_or_default();
    let Some(conta) = contas.conta_por_uid(uid) else {
        eimprimirln!("elevar: o usuário {uid} não tem conta");
        return false;
    };
    let regras = libcontas::ler_texto(ARQUIVO_ELEVAR).unwrap_or_default();
    if !libcontas::pode_elevar(&regras, &conta.nome, &conta.grupos, comando) {
        anotar(&format!("{} não pode rodar {comando}", conta.nome));
        eimprimirln!(
            "elevar: {} não pode rodar {comando} como raiz (veja {ARQUIVO_ELEVAR})",
            conta.nome
        );
        return false;
    }
    if !lembra(uid) {
        let Ok(Some(hash)) = senhas::da_conta(&conta.nome) else {
            eimprimirln!("elevar: {} não tem senha", conta.nome);
            return false;
        };
        let mut pendente = Vec::new();
        let mut certa = false;
        for _ in 0..TENTATIVAS {
            let pergunta = format!("[elevar] senha de {}: ", conta.nome);
            let Some(senha) = senhas::pedir(&pergunta, &mut pendente) else {
                return false;
            };
            if senhas::conferir(&senha, &hash) {
                certa = true;
                break;
            }
            libupaon::dormir(1000);
            eimprimirln!("Senha errada.");
        }
        if !certa {
            anotar(&format!("{} errou a senha para {comando}", conta.nome));
            return false;
        }
        lembrar(uid);
    }
    let linha: Vec<String> = argumentos().skip(1).map(String::from).collect();
    anotar(&format!("{} rodou: {}", conta.nome, linha.join(" ")));
    true
}

fn arquivo_lembrar(uid: u32) -> String {
    format!("{PASTA_LEMBRAR}/{uid}")
}

/// Diz se a pessoa deu a senha nos últimos 5 minutos.
fn lembra(uid: u32) -> bool {
    let Ok(texto) = libcontas::ler_texto(&arquivo_lembrar(uid)) else {
        return false;
    };
    let Ok(quando) = texto.trim().parse::<u64>() else {
        return false;
    };
    let agora = libupaon::tempo();
    agora >= quando && agora - quando < LEMBRAR_MS
}

fn lembrar(uid: u32) {
    if arquivos::info(PASTA_LEMBRAR).is_err() && arquivos::criar_pasta(PASTA_LEMBRAR).is_ok() {
        let _ = arquivos::mudar_permissoes(PASTA_LEMBRAR, 0o700);
    }
    let _ = libcontas::gravar_texto(&arquivo_lembrar(uid), &format!("{}\n", libupaon::tempo()));
}

fn anotar(texto: &str) {
    let ms = libupaon::tempo();
    let linha = format!("[{:>5}.{:03}] {texto}\n", ms / 1000, ms % 1000);
    if let Ok(arquivo) = Arquivo::abrir(
        ARQUIVO_DIARIO,
        modo::ESCREVER | modo::CRIAR | modo::ACRESCENTAR,
    ) {
        let _ = arquivo.escrever(linha.as_bytes());
    }
}
