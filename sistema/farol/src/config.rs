//! Lê os arquivos de serviço do farol, num pedaço pequeno do TOML: linhas
//! `chave = "valor"` e comentários com `#`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libupaon::arquivos;

#[derive(Clone, Copy)]
pub enum Reiniciar {
    Sempre,
    SeFalhar,
    Nunca,
}

impl Reiniciar {
    pub fn nome(self) -> &'static str {
        match self {
            Reiniciar::Sempre => "sempre",
            Reiniciar::SeFalhar => "se-falhar",
            Reiniciar::Nunca => "nunca",
        }
    }
}

pub struct Servico {
    /// O nome do arquivo, sem `.toml`.
    pub nome: String,
    pub descricao: String,
    pub programa: String,
    /// O primeiro é o próprio programa, como o shell faz.
    pub argumentos: Vec<String>,
    pub reiniciar: Reiniciar,
}

/// Lê todos os `.toml` da pasta, em ordem de nome. Os arquivos com erro
/// ficam de fora e viram um aviso.
pub fn ler_todos(pasta: &str, mut avisar: impl FnMut(String)) -> Vec<Servico> {
    let Ok(mut entradas) = arquivos::listar(pasta) else {
        return Vec::new();
    };
    entradas.sort_by(|a, b| a.nome.cmp(&b.nome));
    let mut servicos = Vec::new();
    for entrada in entradas {
        let Some(nome) = entrada.nome.strip_suffix(".toml") else {
            continue;
        };
        let caminho = format!("{pasta}/{}", entrada.nome);
        let texto = match arquivos::ler_arquivo(&caminho) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                avisar(format!("{caminho}: {e}"));
                continue;
            }
        };
        match ler(nome, &texto) {
            Ok(servico) => servicos.push(servico),
            Err(e) => avisar(format!("{caminho}: {e}")),
        }
    }
    servicos
}

fn ler(nome: &str, texto: &str) -> Result<Servico, String> {
    let mut descricao = String::new();
    let mut programa = None;
    let mut reiniciar = Reiniciar::Nunca;
    for (numero, linha) in texto.lines().enumerate() {
        let linha = linha.split('#').next().unwrap_or("").trim();
        if linha.is_empty() {
            continue;
        }
        let Some((chave, valor)) = linha.split_once('=') else {
            return Err(format!("linha {}: falta o =", numero + 1));
        };
        let valor = valor.trim();
        let Some(valor) = valor.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
            return Err(format!("linha {}: o valor vai entre aspas", numero + 1));
        };
        match chave.trim() {
            "descricao" => descricao = valor.to_string(),
            "programa" => programa = Some(valor.to_string()),
            "reiniciar" => {
                reiniciar = match valor {
                    "sempre" => Reiniciar::Sempre,
                    "se-falhar" => Reiniciar::SeFalhar,
                    "nunca" => Reiniciar::Nunca,
                    outro => return Err(format!("reiniciar = \"{outro}\" não existe")),
                }
            }
            outra => return Err(format!("chave desconhecida: {outra}")),
        }
    }
    let programa = programa.ok_or("falta o programa")?;
    let argumentos: Vec<String> = programa.split_whitespace().map(String::from).collect();
    let Some(caminho) = argumentos.first().cloned() else {
        return Err("o programa está vazio".into());
    };
    Ok(Servico {
        nome: nome.to_string(),
        descricao,
        programa: caminho,
        argumentos,
        reiniciar,
    })
}

/// Lê `/config/montagens.toml`: uma linha `rotulo = "/pasta"` para cada
/// disco a montar, achado pelo nome do volume.
pub fn ler_montagens(caminho: &str, avisar: impl FnMut(String)) -> Vec<(String, String)> {
    ler_pares(caminho, "rotulo = \"/pasta\"", avisar)
}

/// Lê um arquivo de linhas `chave = "valor"`. `exemplo` vai no aviso de
/// uma linha errada.
pub fn ler_pares(
    caminho: &str,
    exemplo: &str,
    mut avisar: impl FnMut(String),
) -> Vec<(String, String)> {
    let Ok(bytes) = arquivos::ler_arquivo(caminho) else {
        return Vec::new();
    };
    let texto = String::from_utf8_lossy(&bytes);
    let mut lista = Vec::new();
    for (numero, linha) in texto.lines().enumerate() {
        let linha = linha.split('#').next().unwrap_or("").trim();
        if linha.is_empty() {
            continue;
        }
        let valor = linha.split_once('=').and_then(|(chave, valor)| {
            let valor = valor.trim().strip_prefix('"')?.strip_suffix('"')?;
            Some((chave.trim().to_string(), valor.to_string()))
        });
        match valor {
            Some(par) => lista.push(par),
            None => avisar(format!("{caminho}, linha {}: use {exemplo}", numero + 1)),
        }
    }
    lista
}
