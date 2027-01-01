//! `farol`: o primeiro processo do Upaon (PID 1). O nome vem dos faróis da
//! costa do Maranhão, que ficam acesos a noite toda.
//!
//! Como PID 1, ele:
//!
//! - monta os discos de `/config/montagens.toml` (o disco de dados em
//!   `/disco` e o repositório local de pacotes em `/repositorio`);
//! - prepara o disco de dados e liga as pastas dele (`/usuarios`,
//!   `/config`, `/pacotes`, `/sistema`) e a geração do sistema em uso em
//!   `/sistema/atual`; sem sistema instalado, pede ao `upa` para instalar os
//!   pacotes essenciais (ver `sistema.rs`);
//! - configura a rede de `/config/rede.toml` (DHCP ou endereço fixo);
//! - lê os serviços em `/config/farol/*.toml` e inicia cada um;
//! - reinicia um serviço que terminou, conforme `reiniciar`, com um limite
//!   para um serviço que cai sem parar não tomar o aparelho;
//! - recolhe os processos órfãos (o núcleo passa para ele os filhos de quem
//!   terminou);
//! - anota o que faz em `/estado/diario/farol.log` e o estado de cada
//!   serviço em `/estado/servicos/<serviço>`.
//!
//! Rodado de novo pelo shell, `farol lista` mostra os serviços configurados
//! e `farol estado` mostra como estão.
//!
//! Um serviço é um arquivo assim:
//!
//! ```toml
//! descricao = "Shell no console"
//! programa = "/sistema/atual/bin/mare"
//! reiniciar = "sempre"   # ou "se-falhar" ou "nunca"
//! ```

#![no_std]
#![no_main]

extern crate alloc;

mod config;
mod sistema;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::abi::modo;
use libupaon::arquivos::{self, Arquivo};
use libupaon::processo::{self, HERDAR};
use libupaon::rede;
use libupaon::{argumentos, eimprimirln, imprimirln};

use config::{Reiniciar, Servico};

libupaon::programa!(principal);

const PASTA_CONFIG: &str = "/config/farol";
const ARQUIVO_MONTAGENS: &str = "/config/montagens.toml";
const ARQUIVO_REDE: &str = "/config/rede.toml";
const PASTA_ESTADO: &str = "/estado/servicos";
const ARQUIVO_DIARIO: &str = "/estado/diario/farol.log";

/// Quantas vezes um serviço pode reiniciar dentro de `JANELA_MS` antes de
/// o farol desistir dele.
const MAXIMO_REINICIOS: usize = 5;
const JANELA_MS: u64 = 10_000;

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    if libupaon::meu_pid() == 1 {
        vigiar();
    }
    match args.as_slice() {
        ["lista"] => lista(),
        ["estado"] => estado(),
        _ => {
            eimprimirln!("Uso: farol lista | farol estado");
            eimprimirln!("(O farol que cuida dos serviços é o processo 1, iniciado pelo núcleo.)");
            1
        }
    }
}

/// Um serviço e o processo dele.
struct Vigiado {
    servico: Servico,
    pid: Option<u32>,
    /// Quando reiniciou, para o limite.
    reinicios: Vec<u64>,
}

/// O trabalho do PID 1. Não volta.
fn vigiar() -> ! {
    let _ = arquivos::criar_pasta(PASTA_ESTADO);
    anotar("farol iniciado");
    // Etapa 12d: ligado pela imagem para testar ou para instalar, o farol
    // não usa os discos do computador; tudo fica na memória até desligar.
    if let Some(modo) = modo_da_imagem() {
        anotar(&format!(
            "modo {modo}: os discos do computador não são usados"
        ));
        eimprimirln!(
            "farol: modo {modo}: os discos do computador não são usados, e os arquivos ficam na memória até desligar"
        );
    } else {
        montar_discos();
    }
    if sistema::preparar() {
        sistema::seguir_o_boot();
        sistema::ligar_geracao();
        sistema::confirmar_boot();
        sistema::apps_do_desenvolvedor();
    }
    configurar_rede();
    let mut vigiados: Vec<Vigiado> = config::ler_todos(PASTA_CONFIG, |aviso| anotar(&aviso))
        .into_iter()
        .map(|servico| Vigiado {
            servico,
            pid: None,
            reinicios: Vec::new(),
        })
        .collect();
    if vigiados.is_empty() {
        eimprimirln!("farol: nenhum serviço em {PASTA_CONFIG}");
    }
    for vigiado in &mut vigiados {
        iniciar(vigiado);
    }
    loop {
        match processo::esperar(0, false) {
            Ok(Some((pid, codigo))) => terminou(&mut vigiados, pid, codigo),
            // Nenhum filho: nada a fazer até alguém pedir.
            _ => libupaon::dormir(1000),
        }
    }
}

/// `teste` ou `instalar`, se o gerenciador de boot ligou a imagem num
/// desses modos (`modo=` em `/info/partida`).
fn modo_da_imagem() -> Option<String> {
    let texto = arquivos::ler_arquivo("/info/partida").ok()?;
    String::from_utf8_lossy(&texto)
        .split_whitespace()
        .find_map(|o| o.strip_prefix("modo="))
        .filter(|m| matches!(*m, "teste" | "instalar"))
        .map(String::from)
}

/// Monta os discos da configuração. Um disco que falta não impede o resto:
/// o sistema continua, com a pasta na memória.
fn montar_discos() {
    for (rotulo, pasta) in config::ler_montagens(ARQUIVO_MONTAGENS, |aviso| anotar(&aviso)) {
        // A pasta do disco do desenvolvedor não vem no initrd.
        if rotulo == "upaon-dev" && arquivos::info(&pasta).is_err() {
            let _ = arquivos::criar_pasta(&pasta);
        }
        match arquivos::montar(&format!("rotulo={rotulo}"), &pasta) {
            Ok(()) => anotar(&format!("disco {rotulo} montado em {pasta}")),
            // O disco do desenvolvedor só existe no emulador do SDK.
            Err(e) if rotulo == "upaon-dev" => {
                anotar(&format!("disco {rotulo} não montou em {pasta}: {e}"))
            }
            Err(e) => {
                anotar(&format!("disco {rotulo} não montou em {pasta}: {e}"));
                eimprimirln!(
                    "farol: o disco {rotulo} não montou em {pasta} ({e}); os arquivos de lá ficam só na memória"
                );
            }
        }
    }
}

/// Configura as interfaces de rede. Uma interface que falta (o aparelho
/// sem placa) só vira um aviso no diário.
fn configurar_rede() {
    for (interface, valor) in
        config::ler_pares(ARQUIVO_REDE, "interface = \"dhcp\"", |aviso| anotar(&aviso))
    {
        let palavras: Vec<&str> = valor.split_whitespace().collect();
        let resposta = match palavras.as_slice() {
            ["dhcp"] => rede::configurar_dhcp(&interface).map_err(|e| format!("{e}")),
            ["fixo", endereco, rota, resto @ ..] if resto.len() <= 1 => {
                match (
                    rede::ler_endereco_com_mascara(endereco),
                    rota.parse::<rede::Ipv4>(),
                    resto.first().map(|d| d.parse::<rede::Ipv4>()).transpose(),
                ) {
                    (Some((ip, prefixo)), Ok(rota), Ok(dns)) => rede::configurar_fixo(
                        &interface,
                        ip,
                        prefixo,
                        Some(rota),
                        Some(dns.unwrap_or(rota)),
                    )
                    .map_err(|e| format!("{e}")),
                    _ => Err("endereço inválido".into()),
                }
            }
            ["desligada"] => rede::desligar(&interface).map_err(|e| format!("{e}")),
            _ => Err(format!(
                "\"{valor}\" não é dhcp, desligada nem fixo <ip/máscara> <rota> [dns]"
            )),
        };
        match resposta {
            Ok(()) => anotar(&format!("rede {interface}: {valor}")),
            Err(e) => anotar(&format!("rede {interface} não configurou: {e}")),
        }
    }
}

fn iniciar(vigiado: &mut Vigiado) {
    let servico = &vigiado.servico;
    let args: Vec<&str> = servico.argumentos.iter().map(String::as_str).collect();
    match processo::criar(&servico.programa, &args, [HERDAR; 3]) {
        Ok(pid) => {
            vigiado.pid = Some(pid);
            anotar(&format!("{}: iniciado (processo {pid})", servico.nome));
            gravar_estado(&servico.nome, &format!("rodando {pid}"));
        }
        Err(e) => {
            vigiado.pid = None;
            anotar(&format!("{}: não iniciou: {e}", servico.nome));
            gravar_estado(&servico.nome, &format!("falhou: {e}"));
        }
    }
}

fn terminou(vigiados: &mut [Vigiado], pid: u32, codigo: i64) {
    let Some(vigiado) = vigiados.iter_mut().find(|v| v.pid == Some(pid)) else {
        // Um órfão que o núcleo passou para o farol: já foi recolhido.
        return;
    };
    vigiado.pid = None;
    let nome = vigiado.servico.nome.clone();
    anotar(&format!("{nome}: terminou (código {codigo})"));
    let reiniciar = match vigiado.servico.reiniciar {
        Reiniciar::Sempre => true,
        Reiniciar::SeFalhar => codigo != 0,
        Reiniciar::Nunca => false,
    };
    if !reiniciar {
        gravar_estado(&nome, &format!("terminou {codigo}"));
        return;
    }
    let agora = libupaon::tempo();
    vigiado.reinicios.retain(|&t| agora - t < JANELA_MS);
    if vigiado.reinicios.len() >= MAXIMO_REINICIOS {
        anotar(&format!(
            "{nome}: reiniciou {MAXIMO_REINICIOS} vezes em {} segundos; desisti",
            JANELA_MS / 1000
        ));
        eimprimirln!(
            "farol: o serviço {nome} cai sem parar; desisti dele (veja \"diario -s farol\")"
        );
        gravar_estado(&nome, "desistiu");
        return;
    }
    vigiado.reinicios.push(agora);
    iniciar(vigiado);
}

/// Anota uma linha no diário do farol, com o tempo desde que ligou.
pub fn anotar(texto: &str) {
    let ms = libupaon::tempo();
    let linha = format!("[{:>5}.{:03}] {texto}\n", ms / 1000, ms % 1000);
    if let Ok(arquivo) = Arquivo::abrir(
        ARQUIVO_DIARIO,
        modo::ESCREVER | modo::CRIAR | modo::ACRESCENTAR,
    ) {
        let _ = arquivo.escrever(linha.as_bytes());
    }
}

fn gravar_estado(nome: &str, estado: &str) {
    if let Ok(arquivo) = Arquivo::criar(&format!("{PASTA_ESTADO}/{nome}")) {
        let _ = arquivo.escrever(format!("{estado}\n").as_bytes());
    }
}

fn lista() -> i32 {
    let servicos = config::ler_todos(PASTA_CONFIG, |aviso| eimprimirln!("farol: {aviso}"));
    for s in &servicos {
        imprimirln!("{:<12} {:<10} {}", s.nome, s.reiniciar.nome(), s.descricao);
    }
    0
}

fn estado() -> i32 {
    let servicos = config::ler_todos(PASTA_CONFIG, |_| {});
    for s in &servicos {
        let estado = arquivos::ler_arquivo(&format!("{PASTA_ESTADO}/{}", s.nome))
            .map(|b| String::from_utf8_lossy(&b).trim().into())
            .unwrap_or_else(|_| String::from("não iniciado"));
        imprimirln!("{:<12} {estado}", s.nome);
    }
    0
}
