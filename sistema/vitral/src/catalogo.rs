//! Os apps do menu Início, de `/config/vitral/apps.toml`:
//!
//! ```toml
//! [[app]]
//! nome = "Calculadora"
//! programa = "calculadora"
//! largura = 440
//! altura = 640
//! ```
//!
//! `largura` e `altura` são o tamanho da janela quando o app abre (sem a
//! barra de título). `flutuante = true` abre o app na camada flutuante, por
//! cima do trilho, presa à janela em foco (Etapa 12b). Sem o arquivo, o menu
//! tem a calculadora, o terminal e as configurações.
//!
//! Os apps instalados pelo `upa` trazem a sua entrada, no mesmo formato, em
//! `/sistema/atual/dados/apps/<pacote>.toml` (Etapa 15). Elas entram depois
//! das do arquivo, em ordem alfabética, e um programa que já está no menu
//! não entra duas vezes. A entrada de um pacote só vale para o programa do
//! próprio pacote (`<pacote>.toml` com `programa = "<pacote>"`).
//!
//! `permissoes = ["rede"]` diz o que o app pode pedir à pessoa (Etapa 15;
//! veja `libtela::permissoes`).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libtela::Permissao;

pub const ARQUIVO: &str = "/config/vitral/apps.toml";

/// A pasta das entradas que os pacotes instalam.
pub const PASTA_DOS_PACOTES: &str = "/sistema/atual/dados/apps";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    pub nome: String,
    pub programa: String,
    pub largura: i32,
    pub altura: i32,
    pub flutuante: bool,
    /// O que o app pode pedir à pessoa.
    pub permissoes: Vec<Permissao>,
}

impl Entrada {
    fn nova(nome: &str, programa: &str, largura: i32, altura: i32) -> Self {
        Self {
            nome: nome.into(),
            programa: programa.into(),
            largura,
            altura,
            flutuante: false,
            permissoes: Vec::new(),
        }
    }
}

/// O catálogo do arquivo, ou o de fábrica.
pub fn ler() -> Vec<Entrada> {
    let lidos = libupaon::arquivos::ler_arquivo(ARQUIVO)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .map(|t| interpretar(&t))
        .unwrap_or_default();
    let mut apps = if lidos.is_empty() {
        alloc::vec![
            Entrada::nova("Calculadora", "calculadora", 440, 640),
            Entrada::nova("Terminal", "terminal", 720, 440),
            Entrada::nova("Configurações", "configuracoes", 760, 480),
        ]
    } else {
        lidos
    };
    juntar(&mut apps, dos_pacotes());
    apps
}

/// As entradas que os pacotes instalados trazem.
fn dos_pacotes() -> Vec<Entrada> {
    let Ok(entradas) = libupaon::arquivos::listar(PASTA_DOS_PACOTES) else {
        return Vec::new();
    };
    let mut apps = Vec::new();
    for e in entradas
        .iter()
        .filter(|e| !e.e_pasta() && e.nome.ends_with(".toml"))
    {
        let caminho = alloc::format!("{PASTA_DOS_PACOTES}/{}", e.nome);
        let pacote = e.nome.trim_end_matches(".toml");
        if let Some(texto) = libupaon::arquivos::ler_arquivo(&caminho)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
        {
            apps.extend(
                interpretar(&texto)
                    .into_iter()
                    .filter(|a| a.programa == pacote),
            );
        }
    }
    apps
}

/// Junta `novos` ao fim de `apps`, sem repetir um programa.
pub fn juntar(apps: &mut Vec<Entrada>, novos: Vec<Entrada>) {
    for novo in novos {
        if !apps.iter().any(|a| a.programa == novo.programa) {
            apps.push(novo);
        }
    }
}

/// Lê as seções `[[app]]` (o resto do arquivo é ignorado).
pub fn interpretar(texto: &str) -> Vec<Entrada> {
    let mut apps = Vec::new();
    let mut atual: Option<Entrada> = None;
    let terminar = |atual: &mut Option<Entrada>, apps: &mut Vec<Entrada>| {
        if let Some(e) = atual.take()
            && !e.programa.is_empty()
        {
            let nome = if e.nome.is_empty() {
                e.programa.clone()
            } else {
                e.nome.clone()
            };
            apps.push(Entrada { nome, ..e });
        }
    };
    for linha in texto.lines() {
        let linha = linha.split('#').next().unwrap_or("").trim();
        if linha.is_empty() {
            continue;
        }
        if linha.starts_with('[') {
            terminar(&mut atual, &mut apps);
            if linha == "[[app]]" {
                atual = Some(Entrada::nova("", "", 480, 360));
            }
            continue;
        }
        let (Some(e), Some((chave, valor))) = (atual.as_mut(), linha.split_once('=')) else {
            continue;
        };
        let valor = valor.trim();
        let texto = valor.trim_matches('"').to_string();
        match chave.trim() {
            "nome" => e.nome = texto,
            "programa" => e.programa = texto,
            "largura" => e.largura = valor.parse().unwrap_or(e.largura),
            "altura" => e.altura = valor.parse().unwrap_or(e.altura),
            "flutuante" => e.flutuante = valor == "true",
            "permissoes" => e.permissoes = libtela::permissoes::ler_lista(valor),
            _ => {}
        }
    }
    terminar(&mut atual, &mut apps);
    apps
}
