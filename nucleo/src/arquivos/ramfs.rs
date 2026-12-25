//! `ramfs`: arquivos e pastas só na memória. É a raiz do sistema até
//! existir disco (Etapa 5); tudo some quando o aparelho desliga.
//!
//! O conteúdo de cada arquivo fica num `Arc`, então um arquivo aberto
//! continua funcionando mesmo depois de removido da pasta, como no Unix.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use upaon_abi::{erro, tipo};

use super::caminho::partes;
use crate::trava::Trava;

pub type Conteudo = Arc<Trava<Vec<u8>>>;

/// Permissões, dono e grupo de um arquivo ou pasta.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Dono {
    pub modo: u32,
    pub dono: u32,
    pub grupo: u32,
}

impl Dono {
    /// Arquivo novo: a raiz é a dona até a VFS trocar.
    pub const ARQUIVO: Dono = Dono {
        modo: 0o644,
        dono: 0,
        grupo: 0,
    };
    pub const PASTA: Dono = Dono {
        modo: 0o755,
        dono: 0,
        grupo: 0,
    };
}

enum No {
    Arquivo(Conteudo, Dono),
    Pasta(BTreeMap<String, No>, Dono),
}

impl No {
    fn dono_mut(&mut self) -> &mut Dono {
        match self {
            No::Arquivo(_, d) | No::Pasta(_, d) => d,
        }
    }
}

static RAIZ: Trava<No> = Trava::new(No::Pasta(BTreeMap::new(), Dono::PASTA));

fn achar<'a>(raiz: &'a mut No, relativo: &str) -> Option<&'a mut No> {
    let mut no = raiz;
    for parte in partes(relativo) {
        match no {
            No::Pasta(filhos, _) => no = filhos.get_mut(parte)?,
            No::Arquivo(..) => return None,
        }
    }
    Some(no)
}

/// A pasta que vai conter `relativo` e o nome dele.
fn pasta_e_nome<'a, 'b>(
    raiz: &'a mut No,
    relativo: &'b str,
) -> Result<(&'a mut BTreeMap<String, No>, &'b str), isize> {
    let relativo = relativo.trim_end_matches('/');
    let (pasta, nome) = match relativo.rfind('/') {
        Some(i) => (&relativo[..i], &relativo[i + 1..]),
        None => ("", relativo),
    };
    if nome.is_empty() {
        return Err(erro::JA_EXISTE);
    }
    match achar(raiz, pasta) {
        Some(No::Pasta(filhos, _)) => Ok((filhos, nome)),
        Some(No::Arquivo(..)) => Err(erro::NAO_E_PASTA),
        None => Err(erro::NAO_ENCONTRADO),
    }
}

/// Tipo e tamanho.
pub fn info(relativo: &str) -> Result<(u8, u64), isize> {
    metadados(relativo).map(|(t, n, _)| (t, n))
}

/// Tipo, tamanho, permissões e dono.
pub fn metadados(relativo: &str) -> Result<(u8, u64, Dono), isize> {
    let mut raiz = RAIZ.pegar();
    match achar(&mut raiz, relativo).ok_or(erro::NAO_ENCONTRADO)? {
        No::Arquivo(conteudo, d) => Ok((tipo::ARQUIVO, conteudo.pegar().len() as u64, *d)),
        No::Pasta(_, d) => Ok((tipo::PASTA, 0, *d)),
    }
}

/// Muda as permissões e o dono.
pub fn mudar_dono(relativo: &str, novo: Dono) -> Result<(), isize> {
    let mut raiz = RAIZ.pegar();
    *achar(&mut raiz, relativo)
        .ok_or(erro::NAO_ENCONTRADO)?
        .dono_mut() = novo;
    Ok(())
}

/// Abre um arquivo. Com `criar`, cria se não existir; com `truncar`,
/// apaga o conteúdo.
pub fn abrir(relativo: &str, criar: bool, truncar: bool) -> Result<Conteudo, isize> {
    let mut raiz = RAIZ.pegar();
    if let Some(no) = achar(&mut raiz, relativo) {
        return match no {
            No::Arquivo(conteudo, _) => {
                if truncar {
                    conteudo.pegar().clear();
                }
                Ok(conteudo.clone())
            }
            No::Pasta(..) => Err(erro::E_PASTA),
        };
    }
    if !criar {
        return Err(erro::NAO_ENCONTRADO);
    }
    let (pasta, nome) = pasta_e_nome(&mut raiz, relativo)?;
    let conteudo: Conteudo = Arc::new(Trava::new(Vec::new()));
    pasta.insert(
        nome.to_string(),
        No::Arquivo(conteudo.clone(), Dono::ARQUIVO),
    );
    Ok(conteudo)
}

/// Cria um arquivo com o conteúdo dado (e as pastas do caminho).
pub fn gravar(relativo: &str, dados: &[u8]) -> Result<(), isize> {
    let mut pasta_atual = String::new();
    let partes: Vec<&str> = partes(relativo).collect();
    if let Some((_, pastas)) = partes.split_last() {
        for pasta in pastas {
            pasta_atual.push('/');
            pasta_atual.push_str(pasta);
            match criar_pasta(&pasta_atual) {
                Ok(()) | Err(erro::JA_EXISTE) => {}
                Err(e) => return Err(e),
            }
        }
    }
    let conteudo = abrir(relativo, true, true)?;
    conteudo.pegar().extend_from_slice(dados);
    Ok(())
}

pub fn criar_pasta(relativo: &str) -> Result<(), isize> {
    let mut raiz = RAIZ.pegar();
    let (pasta, nome) = pasta_e_nome(&mut raiz, relativo)?;
    if pasta.contains_key(nome) {
        return Err(erro::JA_EXISTE);
    }
    pasta.insert(nome.to_string(), No::Pasta(BTreeMap::new(), Dono::PASTA));
    Ok(())
}

/// Remove um arquivo ou uma pasta vazia.
pub fn remover(relativo: &str) -> Result<(), isize> {
    let mut raiz = RAIZ.pegar();
    let (pasta, nome) = pasta_e_nome(&mut raiz, relativo)?;
    match pasta.get(nome) {
        None => Err(erro::NAO_ENCONTRADO),
        Some(No::Pasta(filhos, _)) if !filhos.is_empty() => Err(erro::PASTA_NAO_VAZIA),
        Some(_) => {
            pasta.remove(nome);
            Ok(())
        }
    }
}

/// Muda o nome ou a pasta de um arquivo ou pasta. Não deixa pôr uma pasta
/// dentro dela mesma nem substituir algo que já existe.
pub fn renomear(de: &str, para: &str) -> Result<(), isize> {
    let de = de.trim_end_matches('/');
    let para = para.trim_end_matches('/');
    if para == de {
        return Ok(());
    }
    if para.starts_with(de) && para.as_bytes().get(de.len()) == Some(&b'/') {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut raiz = RAIZ.pegar();
    // Confere o destino antes de tirar a origem do lugar. Um arquivo que já
    // está lá é trocado, como no Unix; uma pasta, não.
    {
        let (pasta, nome) = pasta_e_nome(&mut raiz, para)?;
        if matches!(pasta.get(nome), Some(No::Pasta(..))) {
            return Err(erro::JA_EXISTE);
        }
    }
    let no = {
        let (pasta, nome) = pasta_e_nome(&mut raiz, de)?;
        pasta.remove(nome).ok_or(erro::NAO_ENCONTRADO)?
    };
    let (pasta, nome) = pasta_e_nome(&mut raiz, para).expect("destino conferido acima");
    pasta.insert(nome.to_string(), no);
    Ok(())
}

/// Entradas de uma pasta: (tipo, nome).
pub fn listar(relativo: &str) -> Result<Vec<(u8, String)>, isize> {
    let mut raiz = RAIZ.pegar();
    match achar(&mut raiz, relativo).ok_or(erro::NAO_ENCONTRADO)? {
        No::Pasta(filhos, _) => Ok(filhos
            .iter()
            .map(|(nome, no)| {
                let tipo = match no {
                    No::Pasta(..) => tipo::PASTA,
                    No::Arquivo(..) => tipo::ARQUIVO,
                };
                (tipo, nome.clone())
            })
            .collect()),
        No::Arquivo(..) => Err(erro::NAO_E_PASTA),
    }
}
