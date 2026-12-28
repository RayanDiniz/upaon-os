//! `infofs`: informações vivas do sistema, montado em `/info`. Cada
//! arquivo é gerado na hora em que é aberto.
//!
//! - `nucleo`: versão, arquitetura, carregador, máquina e tela
//! - `memoria`: memória física e heap do núcleo
//! - `tempo`: milissegundos desde que ligou
//! - `diario`: as mensagens do núcleo desde que ligou (as mais recentes)
//! - `processos/<pid>/nome`, `estado` e `pai`
//! - `discos`: os discos achados, com o tamanho e o rótulo do `ext2`
//! - `montagens`: os discos montados e onde
//! - `console`: colunas e linhas de texto do console (80 24 só com serial)
//! - `rede`: as interfaces, com MAC, modo, endereço, rota e DNS
//! - `conexoes`: as conexões TCP e as portas em escuta
//! - `instalacao`: o `tar` com o que o instalador grava no disco (só quando
//!   o sistema ligou da imagem de instalação)

use alloc::format;
use alloc::string::{String, ToString};

use alloc::vec::Vec;

use upaon_abi::{erro, tipo};

use crate::uma_vez::UmaVez;
use crate::{arq, console, memoria, proc, tela, tempo};

/// O `tar` de instalação que o gerenciador de boot entregou junto com o
/// initrd (`boot/instalacao.tar` da imagem).
pub static INSTALACAO: UmaVez<&'static [u8]> = UmaVez::new();

const RAIZ: &[&str] = &[
    "conexoes",
    "diario",
    "discos",
    "memoria",
    "montagens",
    "nucleo",
    "partida",
    "processos",
    "rede",
    "tempo",
    "usb",
];
const DO_PROCESSO: &[&str] = &["estado", "nome", "pai", "usuario"];

enum Coisa {
    Pasta(Vec<(u8, String)>),
    Arquivo(Vec<u8>),
    /// Lido direto da memória, sem cópia.
    Estatico(&'static [u8]),
}

fn processo(pid: &str) -> Option<proc::Resumo> {
    let pid: proc::Pid = pid.parse().ok()?;
    proc::listar().into_iter().find(|p| p.pid == pid)
}

fn achar(relativo: &str) -> Result<Coisa, isize> {
    let partes: Vec<&str> = super::caminho::partes(relativo).collect();
    let arquivo = |texto: String| Ok(Coisa::Arquivo(texto.into_bytes()));
    match partes.as_slice() {
        [] => {
            let mut nomes: Vec<(u8, String)> = RAIZ
                .iter()
                .map(|n| {
                    let t = if *n == "processos" {
                        tipo::PASTA
                    } else {
                        tipo::ARQUIVO
                    };
                    (t, n.to_string())
                })
                .collect();
            if INSTALACAO.pegar().is_some() {
                nomes.push((tipo::ARQUIVO, "instalacao".to_string()));
            }
            if crate::drivers::hda::existe() {
                nomes.push((tipo::ARQUIVO, "som".to_string()));
            }
            Ok(Coisa::Pasta(nomes))
        }
        ["som"] => crate::drivers::hda::descricao()
            .map(|d| Coisa::Arquivo(format!("{d}\n48000 Hz, 16 bits, 2 canais\n").into_bytes()))
            .ok_or(erro::NAO_ENCONTRADO),
        ["instalacao"] => INSTALACAO
            .pegar()
            .map(|d| Coisa::Estatico(d))
            .ok_or(erro::NAO_ENCONTRADO),
        ["nucleo"] => {
            let hardware = arq::hardware();
            let mut texto = format!("Upaon {}\narquitetura: {}\n", crate::VERSAO, arq::NOME);
            if let Some(carregador) = crate::carregador() {
                texto += &format!("carregador: {carregador}\n");
            }
            texto += &format!(
                "maquina: {} (lida {})\nprocessadores: {}\n",
                hardware.maquina, hardware.origem, hardware.processadores
            );
            match tela::resolucao() {
                Some((l, a)) => texto += &format!("tela: {l}x{a}\n"),
                None => texto += "tela: nenhuma (só serial)\n",
            }
            arquivo(texto)
        }
        ["memoria"] => {
            let r = memoria::resumo();
            arquivo(format!(
                "fisica: {} KiB\nlivre: {} KiB\nheap_nucleo: {} KiB em uso de {} KiB\n",
                r.total >> 10,
                r.livre >> 10,
                r.heap_usado >> 10,
                r.heap_tamanho >> 10
            ))
        }
        ["tempo"] => arquivo(format!(
            "{}\n",
            tempo::tiques() * 1000 / tempo::TIQUES_POR_SEGUNDO
        )),
        ["diario"] => Ok(Coisa::Arquivo(console::diario())),
        ["console"] => {
            let (colunas, linhas) = tela::tamanho_console().unwrap_or((80, 24));
            arquivo(format!("{colunas} {linhas}\n"))
        }
        ["rede"] => arquivo(crate::rede::info()),
        ["usb"] => arquivo(crate::drivers::listar_usb()),
        ["conexoes"] => arquivo(crate::rede::conexoes()),
        ["discos"] => {
            let mut texto = String::new();
            for (nome, disco) in crate::hal::armazenamento::listar() {
                texto += &format!("{nome} {} MiB", disco.setores() / 2048);
                if disco.so_leitura() {
                    texto += " só-leitura";
                }
                if let Some(rotulo) = super::ext2::rotulo(disco.as_ref()) {
                    texto += &format!(" ext2 {rotulo}");
                }
                texto.push('\n');
            }
            arquivo(texto)
        }
        // A linha de comando do boot (o `farol` confirma o boot com ela).
        ["partida"] => arquivo(format!("{}\n", crate::linha_de_comando())),
        ["montagens"] => {
            let mut texto = String::new();
            for m in super::montagens() {
                if m.ligacao {
                    texto += &format!("{} {} ligada ({})\n", m.disco, m.pasta, m.rotulo);
                    continue;
                }
                texto += &format!(
                    "{} {} ext2 {} {} KiB livres de {} KiB",
                    m.disco, m.pasta, m.rotulo, m.livre, m.total
                );
                if m.so_leitura {
                    texto += " só-leitura";
                }
                texto.push('\n');
            }
            arquivo(texto)
        }
        ["processos"] => Ok(Coisa::Pasta(
            proc::listar()
                .iter()
                .map(|p| (tipo::PASTA, p.pid.to_string()))
                .collect(),
        )),
        ["processos", pid] => {
            processo(pid).ok_or(erro::NAO_ENCONTRADO)?;
            Ok(Coisa::Pasta(
                DO_PROCESSO
                    .iter()
                    .map(|n| (tipo::ARQUIVO, n.to_string()))
                    .collect(),
            ))
        }
        ["processos", pid, campo] => {
            let p = processo(pid).ok_or(erro::NAO_ENCONTRADO)?;
            match *campo {
                "usuario" => arquivo(format!("{}\n", p.uid)),
                "nome" => arquivo(format!("{}\n", p.nome)),
                "estado" => arquivo(format!("{}\n", p.estado)),
                "pai" => arquivo(format!("{}\n", p.pai)),
                _ => Err(erro::NAO_ENCONTRADO),
            }
        }
        _ => Err(erro::NAO_ENCONTRADO),
    }
}

pub fn info(relativo: &str) -> Result<(u8, u64), isize> {
    match achar(relativo)? {
        Coisa::Pasta(_) => Ok((tipo::PASTA, 0)),
        Coisa::Arquivo(dados) => Ok((tipo::ARQUIVO, dados.len() as u64)),
        Coisa::Estatico(dados) => Ok((tipo::ARQUIVO, dados.len() as u64)),
    }
}

pub fn listar(relativo: &str) -> Result<Vec<(u8, String)>, isize> {
    match achar(relativo)? {
        Coisa::Pasta(entradas) => Ok(entradas),
        Coisa::Arquivo(_) | Coisa::Estatico(_) => Err(erro::NAO_E_PASTA),
    }
}

pub fn abrir(relativo: &str) -> Result<Vec<u8>, isize> {
    match achar(relativo)? {
        Coisa::Pasta(_) => Err(erro::E_PASTA),
        Coisa::Arquivo(dados) => Ok(dados),
        Coisa::Estatico(dados) => Ok(dados.to_vec()),
    }
}

/// Um arquivo de `/info` que fica na memória (sem cópia), se for.
pub fn estatico(relativo: &str) -> Option<&'static [u8]> {
    match achar(relativo) {
        Ok(Coisa::Estatico(dados)) => Some(dados),
        _ => None,
    }
}

/// Dispositivos fixos de `/disp`. Os discos e as partições entram também,
/// pelo nome (`disco1`, `disco1p2`), só para a raiz.
pub const DISPOSITIVOS: &[&str] = &["console", "nulo"];

pub fn listar_disp(relativo: &str) -> Result<Vec<(u8, String)>, isize> {
    if !relativo.trim_matches('/').is_empty() {
        return Err(if info_disp(relativo).is_ok() {
            erro::NAO_E_PASTA
        } else {
            erro::NAO_ENCONTRADO
        });
    }
    let mut nomes: Vec<(u8, String)> = DISPOSITIVOS
        .iter()
        .map(|n| (tipo::DISPOSITIVO, n.to_string()))
        .collect();
    if crate::drivers::hda::existe() {
        nomes.push((tipo::DISPOSITIVO, "som".to_string()));
    }
    for (nome, _) in crate::hal::armazenamento::listar() {
        nomes.push((tipo::DISPOSITIVO, nome));
    }
    Ok(nomes)
}

pub fn info_disp(relativo: &str) -> Result<(u8, u64), isize> {
    let nome = relativo.trim_matches('/');
    if nome.is_empty() {
        Ok((tipo::PASTA, 0))
    } else if DISPOSITIVOS.contains(&nome) || (nome == "som" && crate::drivers::hda::existe()) {
        Ok((tipo::DISPOSITIVO, 0))
    } else if let Some(disco) = crate::hal::armazenamento::achar(nome) {
        Ok((
            tipo::DISPOSITIVO,
            disco.setores() * crate::hal::armazenamento::TAMANHO_SETOR as u64,
        ))
    } else {
        Err(erro::NAO_ENCONTRADO)
    }
}
