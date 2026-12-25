//! Separa uma linha do shell em comandos, canais e redirecionamentos.

use alloc::string::String;
use alloc::vec::Vec;

/// Um comando de uma linha.
#[derive(Debug, Default)]
pub struct Comando {
    pub args: Vec<String>,
    /// `< arquivo`.
    pub entrada: Option<String>,
    /// `> arquivo` (falso) ou `>> arquivo` (verdadeiro).
    pub saida: Option<(String, bool)>,
}

/// Uma linha: comandos ligados por `|`, talvez com `&` no fim.
#[derive(Debug)]
pub struct Linha {
    pub comandos: Vec<Comando>,
    pub ao_fundo: bool,
}

#[derive(Debug, PartialEq)]
enum Pedaco {
    Palavra(String),
    Canal,
    Saida,
    Acrescentar,
    Entrada,
    Fundo,
}

fn pedacos(texto: &str) -> Result<Vec<Pedaco>, &'static str> {
    let mut saida = Vec::new();
    let mut letras = texto.chars().peekable();
    let mut palavra = String::new();
    let mut tem_palavra = false;
    while let Some(c) = letras.next() {
        match c {
            ' ' | '\t' => {
                if tem_palavra {
                    saida.push(Pedaco::Palavra(core::mem::take(&mut palavra)));
                    tem_palavra = false;
                }
            }
            '\'' | '"' => {
                tem_palavra = true;
                loop {
                    match letras.next() {
                        Some(f) if f == c => break,
                        Some(l) => palavra.push(l),
                        None => return Err("faltou fechar as aspas"),
                    }
                }
            }
            '|' | '>' | '<' | '&' => {
                if tem_palavra {
                    saida.push(Pedaco::Palavra(core::mem::take(&mut palavra)));
                    tem_palavra = false;
                }
                saida.push(match c {
                    '|' => Pedaco::Canal,
                    '<' => Pedaco::Entrada,
                    '&' => Pedaco::Fundo,
                    _ if letras.peek() == Some(&'>') => {
                        letras.next();
                        Pedaco::Acrescentar
                    }
                    _ => Pedaco::Saida,
                });
            }
            outra => {
                palavra.push(outra);
                tem_palavra = true;
            }
        }
    }
    if tem_palavra {
        saida.push(Pedaco::Palavra(palavra));
    }
    Ok(saida)
}

/// Analisa uma linha. `Ok(None)` para linha vazia.
pub fn analisar(texto: &str) -> Result<Option<Linha>, &'static str> {
    let mut lista = pedacos(texto)?;
    if lista.is_empty() {
        return Ok(None);
    }
    let ao_fundo = lista.last() == Some(&Pedaco::Fundo);
    if ao_fundo {
        lista.pop();
    }
    let mut comandos = Vec::new();
    let mut atual = Comando::default();
    let mut lista = lista.into_iter();
    while let Some(pedaco) = lista.next() {
        match pedaco {
            Pedaco::Palavra(p) => atual.args.push(p),
            Pedaco::Canal => {
                if atual.args.is_empty() {
                    return Err("falta um comando antes do |");
                }
                comandos.push(core::mem::take(&mut atual));
            }
            Pedaco::Saida | Pedaco::Acrescentar | Pedaco::Entrada => {
                let Some(Pedaco::Palavra(arquivo)) = lista.next() else {
                    return Err("falta o nome do arquivo depois de >, >> ou <");
                };
                match pedaco {
                    Pedaco::Entrada => atual.entrada = Some(arquivo),
                    Pedaco::Acrescentar => atual.saida = Some((arquivo, true)),
                    _ => atual.saida = Some((arquivo, false)),
                }
            }
            Pedaco::Fundo => return Err("o & só vale no fim da linha"),
        }
    }
    if atual.args.is_empty() {
        return Err(if comandos.is_empty() {
            "falta o comando"
        } else {
            "falta um comando depois do |"
        });
    }
    comandos.push(atual);
    Ok(Some(Linha { comandos, ao_fundo }))
}
