//! `login`: pede usuário e senha e abre o shell da conta (Etapa 7).
//!
//! O `farol` roda o `login` no console, e o `cais` roda um para cada
//! `ponte shell`. Os dois são da raiz; o `login` confere a senha em
//! `/config/senhas` (que só a raiz lê), cria a pasta pessoal se faltar,
//! troca o usuário do processo para o da conta (de onde não volta a ser
//! raiz) e roda o `mare`. Quando o shell termina, o `login` termina junto.
//!
//! Cada senha errada faz esperar o dobro da anterior (1, 2, 4... até 30
//! segundos). As entradas e as falhas ficam em `/estado/diario/login.log`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libcontas::{Contas, senhas};
use libupaon::abi::modo;
use libupaon::arquivos::{self, Arquivo};
use libupaon::processo::{self, HERDAR};
use libupaon::{dormir, eimprimirln, imprimir, imprimirln};

libupaon::programa!(principal);

const SHELL: &str = "/sistema/atual/bin/mare";
const ARQUIVO_DIARIO: &str = "/estado/diario/login.log";
const MAIOR_ESPERA_MS: u64 = 30_000;
/// A conta de teste das imagens de desenvolvimento.
const CONTA_DE_TESTE: (&str, &str) = ("upaon", "upaon");

fn principal() -> i32 {
    let mut pendente = Vec::new();
    let mut versao = [0u8; 64];
    let versao = libupaon::info_sistema(&mut versao).unwrap_or("Upaon");
    imprimirln!();
    imprimirln!("{versao}");
    if senha_de_teste_ainda_vale() {
        imprimirln!(
            "Conta de teste: usuário {}, senha {}. Troque com o comando senha.",
            CONTA_DE_TESTE.0,
            CONTA_DE_TESTE.1
        );
    }
    let mut falhas = 0u32;
    loop {
        imprimir!("usuário: ");
        let Some(nome) = libupaon::ler_linha(&mut pendente) else {
            imprimirln!();
            return 0;
        };
        let nome = nome.trim();
        if nome.is_empty() {
            continue;
        }
        let Some(senha) = senhas::pedir("senha: ", &mut pendente) else {
            return 0;
        };
        match entrar(nome, &senha) {
            Ok(conta) => {
                anotar(&format!("{nome} entrou"));
                return abrir_sessao(&conta);
            }
            Err(motivo) => {
                anotar(&format!("{nome} não entrou: {motivo}"));
                falhas += 1;
                let espera = (1000u64 << (falhas - 1).min(5)).min(MAIOR_ESPERA_MS);
                dormir(espera);
                imprimirln!("Usuário ou senha errados.");
            }
        }
    }
}

/// Diz se a conta de teste ainda tem a senha de teste, para avisar na tela.
fn senha_de_teste_ainda_vale() -> bool {
    matches!(
        senhas::da_conta(CONTA_DE_TESTE.0),
        Ok(Some(hash)) if senhas::conferir(CONTA_DE_TESTE.1, &hash)
    )
}

/// Confere o usuário e a senha. O motivo da falha só vai para o diário: a
/// tela diz sempre a mesma coisa.
fn entrar(nome: &str, senha: &str) -> Result<libcontas::Conta, &'static str> {
    let contas = Contas::ler().map_err(|_| "sem /config/contas.toml")?;
    let hash = senhas::da_conta(nome)
        .map_err(|_| "não consegui ler /config/senhas")?
        .ok_or("conta sem senha")?;
    // Confere a senha mesmo sem conta, para a demora não contar qual faltou.
    let confere = senhas::conferir(senha, &hash);
    let conta = contas.conta(nome).ok_or("a conta não existe")?;
    if !confere {
        return Err("senha errada");
    }
    Ok(conta.clone())
}

fn abrir_sessao(conta: &libcontas::Conta) -> i32 {
    let contas = Contas::ler().unwrap_or_default();
    let (gid, extras) = contas.gids(conta);
    // A pasta pessoal: criada na primeira entrada, só do dono.
    if arquivos::info(&conta.pasta).is_err() {
        if arquivos::criar_pasta(&conta.pasta).is_ok() {
            let _ = arquivos::mudar_dono(&conta.pasta, Some(conta.uid), Some(gid));
            let _ = arquivos::mudar_permissoes(&conta.pasta, 0o700);
        } else {
            eimprimirln!("login: não consegui criar {}", conta.pasta);
        }
    }
    if let Err(e) = libupaon::usuario::trocar(conta.uid, gid, &extras) {
        eimprimirln!("login: não consegui trocar de usuário: {e}");
        return 1;
    }
    if arquivos::mudar_pasta(&conta.pasta).is_err() {
        let _ = arquivos::mudar_pasta("/");
    }
    imprimirln!("Olá, {}.", conta.nome);
    match processo::criar(SHELL, &["mare"], [HERDAR; 3]) {
        Ok(pid) => match processo::esperar(pid, false) {
            Ok(Some((_, codigo))) => codigo as i32,
            _ => 0,
        },
        Err(e) => {
            eimprimirln!("login: o shell não abriu: {e}");
            1
        }
    }
}

fn anotar(texto: &str) {
    let ms = libupaon::tempo();
    let linha: String = format!("[{:>5}.{:03}] {texto}\n", ms / 1000, ms % 1000);
    if let Ok(arquivo) = Arquivo::abrir(
        ARQUIVO_DIARIO,
        modo::ESCREVER | modo::CRIAR | modo::ACRESCENTAR,
    ) {
        let _ = arquivo.escrever(linha.as_bytes());
    }
}
