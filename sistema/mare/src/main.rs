//! `mare`: o shell do Upaon. O nome vem das marés de São Luís.
//!
//! Lê uma linha por vez da entrada (o console já mostra o que se digita e
//! apaga com Backspace) e roda os comandos:
//!
//! - `programa argumentos...`, procurando o programa em `/sistema/atual/bin`
//!   quando o nome não tem `/`;
//! - `a | b | c`: a saída de cada um vira a entrada do próximo;
//! - `> arquivo` e `>> arquivo` gravam a saída; `< arquivo` lê a entrada;
//! - `&` no fim roda ao fundo, sem esperar;
//! - aspas simples ou duplas juntam palavras com espaço;
//! - internos: `cd`, `exit` e `ajuda`.
//!
//! Variáveis, histórico, scripts e Ctrl+C vêm nas próximas etapas.

#![no_std]
#![no_main]

extern crate alloc;

mod analise;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::abi::{descritor, modo};
use libupaon::arquivos::{self, Arquivo};
use libupaon::processo::{self, HERDAR};
use libupaon::{eimprimirln, imprimir, imprimirln};

use analise::{Comando, Linha};

libupaon::programa!(principal);

/// Onde procurar programas (o `CAMINHO`, como o `PATH` do Unix).
const CAMINHO: &[&str] = &["/sistema/atual/bin"];

fn principal() -> i32 {
    imprimirln!("mare: o shell do Upaon. Digite \"ajuda\" para ver os comandos.");
    let mut fundo: Vec<(u32, String)> = Vec::new();
    let mut pendente = Vec::new();
    loop {
        recolher_fundo(&mut fundo);
        imprimir!("upaon:{}$ ", arquivos::pasta_atual());
        let Some(texto) = ler_linha(&mut pendente) else {
            imprimirln!();
            return 0;
        };
        match analise::analisar(&texto) {
            Ok(Some(linha)) => {
                if let Some(codigo) = executar(linha, &mut fundo) {
                    return codigo;
                }
            }
            Ok(None) => {}
            Err(erro) => eimprimirln!("mare: {erro}"),
        }
    }
}

/// Lê uma linha da entrada. `None` no fim da entrada (Ctrl+D, ou a
/// conexão do `ponte shell` fechou).
///
/// Do console vem uma linha por vez; de um canal ou da rede podem vir
/// várias linhas juntas, e o que passa da primeira fica em `pendente`
/// para a próxima vez.
fn ler_linha(pendente: &mut Vec<u8>) -> Option<String> {
    let mut espaco = [0u8; 256];
    loop {
        if let Some(fim) = pendente.iter().position(|&b| b == b'\n') {
            let mut linha: Vec<u8> = pendente.drain(..=fim).collect();
            linha.pop();
            if linha.ends_with(b"\r") {
                linha.pop();
            }
            return Some(String::from_utf8_lossy(&linha).into_owned());
        }
        let n = libupaon::ler(descritor::ENTRADA, &mut espaco).ok()?;
        if n == 0 {
            return if pendente.is_empty() {
                None
            } else {
                let linha = core::mem::take(pendente);
                Some(String::from_utf8_lossy(&linha).into_owned())
            };
        }
        pendente.extend_from_slice(&espaco[..n]);
    }
}

/// Avisa dos processos ao fundo que terminaram.
fn recolher_fundo(fundo: &mut Vec<(u32, String)>) {
    while let Ok(Some((pid, codigo))) = processo::esperar(0, true) {
        if let Some(i) = fundo.iter().position(|(p, _)| *p == pid) {
            let (_, nome) = fundo.remove(i);
            imprimirln!("[{pid}] {nome} terminou (código {codigo})");
        }
    }
}

/// Roda uma linha. Devolve `Some(código)` se o shell deve sair.
fn executar(linha: Linha, fundo: &mut Vec<(u32, String)>) -> Option<i32> {
    if let [comando] = linha.comandos.as_slice()
        && let Some(saida) = interno(comando)
    {
        return saida;
    }
    let pids = rodar_canalizado(&linha.comandos);
    if linha.ao_fundo {
        for (pid, nome) in pids {
            imprimirln!("[{pid}] {nome}");
            fundo.push((pid, nome));
        }
    } else {
        for (pid, nome) in pids {
            if let Ok(Some((_, codigo))) = processo::esperar(pid, false)
                && codigo == -1
            {
                eimprimirln!("mare: {nome} foi encerrado");
            }
        }
    }
    None
}

/// Comandos internos. `None` se não for interno; `Some(Some(código))` para
/// sair do shell.
fn interno(comando: &Comando) -> Option<Option<i32>> {
    let args: Vec<&str> = comando.args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["cd"] => mudar_pasta("/"),
        ["cd", pasta] => mudar_pasta(pasta),
        ["cd", ..] => eimprimirln!("Uso: cd [pasta]"),
        ["exit"] => return Some(Some(0)),
        ["exit", codigo] => return Some(Some(codigo.parse().unwrap_or(1))),
        ["ajuda"] => {
            imprimirln!("Internos do mare: cd [pasta], exit [código], ajuda.");
            imprimirln!("Liga comandos com |, grava com > e >>, lê com < e roda ao fundo com &.");
            return None;
        }
        _ => return None,
    }
    Some(None)
}

fn mudar_pasta(pasta: &str) {
    if let Err(e) = arquivos::mudar_pasta(pasta) {
        eimprimirln!("cd: {pasta}: {e}");
    }
}

/// Acha o programa: com `/`, é o caminho; sem, procura no `CAMINHO`.
fn achar_programa(nome: &str) -> Option<String> {
    if nome.contains('/') {
        return Some(String::from(nome));
    }
    CAMINHO
        .iter()
        .map(|pasta| format!("{pasta}/{nome}"))
        .find(|caminho| arquivos::info(caminho).is_ok())
}

/// Cria os processos da linha, ligando cada um ao próximo por um canal.
/// Devolve os que foram criados (pid e nome).
fn rodar_canalizado(comandos: &[Comando]) -> Vec<(u32, String)> {
    let mut criados = Vec::new();
    // Ponta de leitura do canal que vem do comando anterior.
    let mut vindo: Option<Arquivo> = None;
    for (i, comando) in comandos.iter().enumerate() {
        let ultimo = i + 1 == comandos.len();
        let nome = comando.args[0].clone();
        let canal = if ultimo {
            None
        } else {
            match arquivos::criar_canal() {
                Ok(canal) => Some(canal),
                Err(e) => {
                    eimprimirln!("mare: não consegui criar o canal: {e}");
                    break;
                }
            }
        };
        let entrada = match (&comando.entrada, &vindo) {
            (Some(caminho), _) => match Arquivo::ler_de(caminho) {
                Ok(a) => Some(a),
                Err(e) => {
                    eimprimirln!("mare: {caminho}: {e}");
                    break;
                }
            },
            _ => None,
        };
        let saida = match &comando.saida {
            Some((caminho, acrescentar)) => {
                let bits = modo::ESCREVER
                    | modo::CRIAR
                    | if *acrescentar {
                        modo::ACRESCENTAR
                    } else {
                        modo::TRUNCAR
                    };
                match Arquivo::abrir(caminho, bits) {
                    Ok(a) => Some(a),
                    Err(e) => {
                        eimprimirln!("mare: {caminho}: {e}");
                        break;
                    }
                }
            }
            None => None,
        };
        let fd_entrada = entrada
            .as_ref()
            .or(vindo.as_ref())
            .map_or(HERDAR, |a| a.descritor() as i64);
        let fd_saida = saida
            .as_ref()
            .or(canal.as_ref().map(|(_, escrita)| escrita))
            .map_or(HERDAR, |a| a.descritor() as i64);
        let args: Vec<&str> = comando.args.iter().map(String::as_str).collect();
        match achar_programa(&nome) {
            Some(caminho) => match processo::criar(&caminho, &args, [fd_entrada, fd_saida, HERDAR])
            {
                Ok(pid) => criados.push((pid, nome)),
                Err(e) => eimprimirln!("mare: {nome}: {e}"),
            },
            None => eimprimirln!("mare: comando não encontrado: {nome}"),
        }
        // O shell fecha as pontas que já passou adiante: só os processos
        // ficam com elas, e o leitor vê o fim quando o escritor terminar.
        vindo = canal.map(|(leitura, escrita)| {
            drop(escrita);
            leitura
        });
    }
    criados
}
