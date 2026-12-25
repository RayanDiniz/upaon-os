//! Sistema de arquivos virtual (VFS).
//!
//! Junta vários sistemas de arquivos numa árvore só, cada um montado numa
//! pasta:
//!
//! | Pasta                | Sistema  | O que tem                                   |
//! |----------------------|----------|---------------------------------------------|
//! | `/`                  | `ramfs`  | Tudo o que é criado ou mudado, na memória   |
//! | `/sistema/atual/bin` | `tarfs`  | Os programas do initrd, só para leitura      |
//! | `/info`              | `infofs` | Informações vivas do núcleo e dos processos |
//! | `/disp`              | `disp`   | `console` e `nulo`                          |
//!
//! Os erros são os códigos de `upaon_abi::erro`, que vão direto para os
//! programas.

pub mod aberto;
pub mod caminho;
pub mod canal;
mod infofs;
mod ramfs;
mod tarfs;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use upaon_abi::{erro, modo, tipo};

pub use aberto::{Aberto, Descritor};

use crate::proc::initrd;
use crate::trava::Trava;

/// Pasta dos programas do sistema.
pub const PASTA_PROGRAMAS: &str = "/sistema/atual/bin";
/// Prefixo, dentro do initrd, dos programas.
const PREFIXO_PROGRAMAS: &str = "bin/";
/// Prefixo, dentro do initrd, dos arquivos copiados para a raiz.
const PREFIXO_RAIZ: &str = "raiz/";

/// Pastas que existem desde o início (ver `docs/02-pastas.md`).
const PASTAS_INICIAIS: &[&str] = &[
    "/config",
    "/estado",
    "/estado/diario",
    "/temp",
    "/usuarios",
    "/raiz",
    "/sistema",
    "/sistema/atual",
    "/sistema/atual/bin",
    "/info",
    "/disp",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Montagem {
    Ram,
    Tar,
    Info,
    Disp,
}

const MONTAGENS: &[(&str, Montagem)] = &[
    (PASTA_PROGRAMAS, Montagem::Tar),
    ("/info", Montagem::Info),
    ("/disp", Montagem::Disp),
];

/// Qual sistema cuida do caminho absoluto, e o caminho dentro dele.
fn resolver(absoluto: &str) -> (Montagem, &str) {
    for &(ponto, montagem) in MONTAGENS {
        if let Some(resto) = absoluto.strip_prefix(ponto)
            && (resto.is_empty() || resto.starts_with('/'))
        {
            return (montagem, resto);
        }
    }
    (Montagem::Ram, absoluto)
}

/// Monta a árvore inicial: as pastas do sistema e os arquivos que o initrd
/// traz em `raiz/` (por exemplo, a configuração do `farol`).
pub fn iniciar() {
    for pasta in PASTAS_INICIAIS {
        ramfs::criar_pasta(pasta).expect("pasta inicial");
    }
    for arquivo in initrd::arquivos() {
        if let Some(caminho) = arquivo.caminho.strip_prefix(PREFIXO_RAIZ)
            && arquivo.ligado_a.is_none()
            && !caminho.is_empty()
            && let Err(e) = ramfs::gravar(caminho, arquivo.dados)
        {
            crate::logln!("Aviso: não copiei {caminho} do initrd (erro {e}).");
        }
    }
}

/// Tipo e tamanho de um caminho absoluto.
pub fn info(absoluto: &str) -> Result<(u8, u64), isize> {
    let (montagem, relativo) = resolver(absoluto);
    match montagem {
        Montagem::Ram => ramfs::info(relativo),
        Montagem::Tar => tarfs::info(PREFIXO_PROGRAMAS, relativo),
        Montagem::Info => infofs::info(relativo),
        Montagem::Disp => infofs::info_disp(relativo),
    }
}

/// Entradas de uma pasta, em ordem alfabética.
pub fn listar(absoluto: &str) -> Result<Vec<(u8, String)>, isize> {
    let (montagem, relativo) = resolver(absoluto);
    match montagem {
        Montagem::Ram => ramfs::listar(relativo),
        Montagem::Tar => tarfs::listar(PREFIXO_PROGRAMAS, relativo),
        Montagem::Info => infofs::listar(relativo),
        Montagem::Disp => infofs::listar_disp(relativo),
    }
}

/// Abre um caminho absoluto com os bits de `upaon_abi::modo`.
pub fn abrir(absoluto: &str, modo: usize) -> Result<Descritor, isize> {
    let escrever = modo & (modo::ESCREVER | modo::ACRESCENTAR) != 0;
    let (montagem, relativo) = resolver(absoluto);
    let aberto = match montagem {
        Montagem::Ram => {
            if ramfs::info(relativo).is_ok_and(|(t, _)| t == tipo::PASTA) {
                if escrever {
                    return Err(erro::E_PASTA);
                }
                Aberto::Pasta
            } else {
                let conteudo = ramfs::abrir(
                    relativo,
                    escrever && modo & modo::CRIAR != 0,
                    escrever && modo & modo::TRUNCAR != 0,
                )?;
                Aberto::Ram {
                    conteudo,
                    posicao: 0,
                    modo,
                }
            }
        }
        Montagem::Tar | Montagem::Info if escrever => return Err(erro::SO_LEITURA),
        Montagem::Tar => match tarfs::abrir(PREFIXO_PROGRAMAS, relativo) {
            Ok(dados) => Aberto::Estatico { dados, posicao: 0 },
            Err(erro::E_PASTA) => Aberto::Pasta,
            Err(e) => return Err(e),
        },
        Montagem::Info => match infofs::abrir(relativo) {
            Ok(dados) => Aberto::Gerado { dados, posicao: 0 },
            Err(erro::E_PASTA) => Aberto::Pasta,
            Err(e) => return Err(e),
        },
        Montagem::Disp => match relativo.trim_matches('/') {
            "console" => Aberto::Console,
            "nulo" => Aberto::Nulo,
            "" => Aberto::Pasta,
            _ => return Err(erro::NAO_ENCONTRADO),
        },
    };
    Ok(Arc::new(Trava::new(aberto)))
}

pub fn criar_pasta(absoluto: &str) -> Result<(), isize> {
    match resolver(absoluto) {
        (Montagem::Ram, relativo) => ramfs::criar_pasta(relativo),
        _ => Err(erro::SO_LEITURA),
    }
}

pub fn remover(absoluto: &str) -> Result<(), isize> {
    if PASTAS_INICIAIS.contains(&absoluto) {
        // As pastas do sistema e os pontos de montagem ficam.
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    match resolver(absoluto) {
        (Montagem::Ram, relativo) => ramfs::remover(relativo),
        _ => Err(erro::SO_LEITURA),
    }
}

pub fn renomear(de: &str, para: &str) -> Result<(), isize> {
    if PASTAS_INICIAIS.contains(&de) {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    match (resolver(de), resolver(para)) {
        ((Montagem::Ram, de), (Montagem::Ram, para)) => ramfs::renomear(de, para),
        _ => Err(erro::SO_LEITURA),
    }
}

/// O conteúdo inteiro de um programa, para rodar. Do initrd, sem copiar.
pub enum Programa {
    Estatico(&'static [u8]),
    Copia(Vec<u8>),
}

impl Programa {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Programa::Estatico(dados) => dados,
            Programa::Copia(dados) => dados,
        }
    }
}

pub fn ler_programa(absoluto: &str) -> Result<Programa, isize> {
    match resolver(absoluto) {
        (Montagem::Tar, relativo) => tarfs::abrir(PREFIXO_PROGRAMAS, relativo)
            .map(Programa::Estatico)
            .map_err(|e| {
                if e == erro::E_PASTA {
                    erro::NAO_EXECUTAVEL
                } else {
                    e
                }
            }),
        (Montagem::Ram, relativo) => {
            let conteudo = ramfs::abrir(relativo, false, false)?;
            let copia = conteudo.pegar().clone();
            Ok(Programa::Copia(copia))
        }
        _ => Err(erro::NAO_EXECUTAVEL),
    }
}
