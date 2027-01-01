//! O `MANIFESTO.toml` de cada pacote:
//!
//! ```toml
//! nome = "editar"
//! versao = "0.1.0"
//! arquitetura = "x86_64"
//! descricao = "Editor de texto de tela cheia"
//! essencial = false
//!
//! [dependencias]
//! base = ">=0.1, <0.2"
//!
//! [bibliotecas]
//! rustls = "0.23.31"
//!
//! [arquivos]
//! "bin/editar" = { sha256 = "9f2c...", modo = "0755" }
//! "bin/ls" = { ligado_a = "bin/base" }
//! ```
//!
//! Um arquivo `ligado_a` é o mesmo arquivo com outro nome (os comandos do
//! `base`). Não há scripts de instalação. As `bibliotecas` são as que foram
//! compiladas dentro do programa, com a versão (Etapa 15, seção 4.7 do
//! plano): o `upa` as cruza com a lista de falhas conhecidas.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::texto::{self, Valor, aspas, chave};
use crate::versao::{Requisito, Versao};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conteudo {
    /// Um arquivo do pacote, com o SHA-256 e as permissões (octal).
    Dados { sha256: String, modo: u32 },
    /// O mesmo arquivo que outro caminho do pacote.
    Ligado(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arquivo {
    pub caminho: String,
    pub conteudo: Conteudo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifesto {
    pub nome: String,
    pub versao: Versao,
    pub arquitetura: String,
    pub descricao: String,
    /// Parte do sistema: o `upa` instala na primeira vez e não deixa remover.
    pub essencial: bool,
    pub dependencias: Vec<(String, Requisito)>,
    /// As bibliotecas compiladas dentro dos programas, com a versão.
    pub bibliotecas: Vec<(String, String)>,
    pub arquivos: Vec<Arquivo>,
}

/// O nome de uma biblioteca do Rust (um crate): letras, números, `-` e `_`.
pub fn nome_de_biblioteca_valido(nome: &str) -> bool {
    !nome.is_empty()
        && nome.len() <= 64
        && nome
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A versão de uma biblioteca, como no `Cargo.lock` (`1.0.3`,
/// `0.2.0-beta.1`).
pub fn versao_de_biblioteca_valida(versao: &str) -> bool {
    !versao.is_empty()
        && versao.len() <= 64
        && versao
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
}

/// Lê a tabela `[bibliotecas]`.
fn ler_bibliotecas(pares: &[(String, Valor)]) -> Result<Vec<(String, String)>, String> {
    pares
        .iter()
        .map(|(nome, valor)| {
            let versao = valor
                .texto()
                .filter(|v| versao_de_biblioteca_valida(v))
                .ok_or_else(|| format!("versão inválida para a biblioteca {nome}"))?;
            if !nome_de_biblioteca_valido(nome) {
                return Err(format!("nome de biblioteca inválido: {nome}"));
            }
            Ok((nome.clone(), versao.into()))
        })
        .collect()
}

/// Lê as dependências de uma tabela `nome = "requisito"`.
pub fn ler_dependencias(pares: &[(String, Valor)]) -> Result<Vec<(String, Requisito)>, String> {
    pares
        .iter()
        .map(|(nome, valor)| {
            let req = valor
                .texto()
                .and_then(Requisito::ler)
                .ok_or_else(|| format!("requisito inválido para {nome}"))?;
            if !crate::nome_valido(nome) {
                return Err(format!("nome de pacote inválido: {nome}"));
            }
            Ok((nome.clone(), req))
        })
        .collect()
}

/// Lê um modo octal (`"0755"`).
pub fn ler_modo(texto: &str) -> Option<u32> {
    u32::from_str_radix(texto, 8).ok().filter(|m| *m <= 0o7777)
}

impl Manifesto {
    pub fn ler(texto: &str) -> Result<Manifesto, String> {
        let blocos = texto::ler(texto)?;
        let raiz = &blocos[0];
        let campo = |nome: &str| {
            raiz.texto(nome)
                .map(String::from)
                .ok_or_else(|| format!("o manifesto não tem {nome}"))
        };
        let nome = campo("nome")?;
        if !crate::nome_valido(&nome) {
            return Err(format!("nome de pacote inválido: {nome}"));
        }
        let versao = Versao::ler(&campo("versao")?).ok_or("versão inválida no manifesto")?;
        let mut m = Manifesto {
            nome,
            versao,
            arquitetura: campo("arquitetura")?,
            descricao: raiz.texto("descricao").unwrap_or("").into(),
            essencial: raiz
                .valor("essencial")
                .and_then(Valor::logico)
                .unwrap_or(false),
            dependencias: Vec::new(),
            bibliotecas: Vec::new(),
            arquivos: Vec::new(),
        };
        for bloco in &blocos[1..] {
            match bloco.nome.as_str() {
                "dependencias" => m.dependencias = ler_dependencias(&bloco.pares)?,
                "bibliotecas" => m.bibliotecas = ler_bibliotecas(&bloco.pares)?,
                "arquivos" => {
                    for (caminho, valor) in &bloco.pares {
                        if !crate::caminho_seguro(caminho) {
                            return Err(format!("caminho perigoso no manifesto: {caminho}"));
                        }
                        let t = valor
                            .tabela()
                            .ok_or_else(|| format!("{caminho}: esperava uma tabela"))?;
                        let conteudo = if let Some(alvo) =
                            texto::valor(t, "ligado_a").and_then(Valor::texto)
                        {
                            Conteudo::Ligado(alvo.into())
                        } else {
                            let sha256 = texto::valor(t, "sha256")
                                .and_then(Valor::texto)
                                .filter(|s| s.len() == 64 && crate::de_hex(s).is_some())
                                .ok_or_else(|| format!("{caminho}: sha256 inválido"))?;
                            let modo = texto::valor(t, "modo")
                                .and_then(Valor::texto)
                                .and_then(ler_modo)
                                .ok_or_else(|| format!("{caminho}: modo inválido"))?;
                            Conteudo::Dados {
                                sha256: sha256.into(),
                                modo,
                            }
                        };
                        m.arquivos.push(Arquivo {
                            caminho: caminho.clone(),
                            conteudo,
                        });
                    }
                }
                outro => return Err(format!("seção desconhecida no manifesto: [{outro}]")),
            }
        }
        // Um arquivo ligado precisa apontar para um arquivo com dados.
        for a in &m.arquivos {
            if let Conteudo::Ligado(alvo) = &a.conteudo {
                let ok = m
                    .arquivos
                    .iter()
                    .any(|b| b.caminho == *alvo && matches!(b.conteudo, Conteudo::Dados { .. }));
                if !ok {
                    return Err(format!(
                        "{} está ligado a {alvo}, que não existe",
                        a.caminho
                    ));
                }
            }
        }
        Ok(m)
    }

    pub fn texto(&self) -> String {
        let mut t = String::new();
        t.push_str(&format!("nome = {}\n", aspas(&self.nome)));
        t.push_str(&format!("versao = \"{}\"\n", self.versao));
        t.push_str(&format!("arquitetura = {}\n", aspas(&self.arquitetura)));
        t.push_str(&format!("descricao = {}\n", aspas(&self.descricao)));
        t.push_str(&format!("essencial = {}\n", self.essencial));
        t.push_str("\n[dependencias]\n");
        for (nome, req) in &self.dependencias {
            t.push_str(&format!("{} = {}\n", chave(nome), aspas(&req.to_string())));
        }
        if !self.bibliotecas.is_empty() {
            t.push_str("\n[bibliotecas]\n");
            for (nome, versao) in &self.bibliotecas {
                t.push_str(&format!("{} = {}\n", chave(nome), aspas(versao)));
            }
        }
        t.push_str("\n[arquivos]\n");
        for a in &self.arquivos {
            let valor = match &a.conteudo {
                Conteudo::Dados { sha256, modo } => {
                    format!("{{ sha256 = \"{sha256}\", modo = \"{modo:04o}\" }}")
                }
                Conteudo::Ligado(alvo) => format!("{{ ligado_a = {} }}", aspas(alvo)),
            };
            t.push_str(&format!("{} = {valor}\n", chave(&a.caminho)));
        }
        t
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn exemplo() -> Manifesto {
        Manifesto {
            nome: "editar".into(),
            versao: Versao::ler("0.1.0").unwrap(),
            arquitetura: "x86_64".into(),
            descricao: "Editor".into(),
            essencial: false,
            dependencias: alloc::vec![("base".into(), Requisito::ler(">=0.1").unwrap())],
            bibliotecas: alloc::vec![
                ("rustls".into(), "0.23.31".into()),
                ("serde_json".into(), "1.0.0-beta.2".into()),
            ],
            arquivos: alloc::vec![
                Arquivo {
                    caminho: "bin/editar".into(),
                    conteudo: Conteudo::Dados {
                        sha256: "a".repeat(64),
                        modo: 0o755
                    },
                },
                Arquivo {
                    caminho: "bin/ed".into(),
                    conteudo: Conteudo::Ligado("bin/editar".into()),
                },
            ],
        }
    }

    #[test]
    fn ida_e_volta() {
        let m = exemplo();
        assert_eq!(Manifesto::ler(&m.texto()).unwrap(), m);
    }

    #[test]
    fn recusa_caminho_perigoso_e_ligacao_solta() {
        let mut m = exemplo();
        m.arquivos[0].caminho = "../config/senhas".into();
        assert!(Manifesto::ler(&m.texto()).is_err());
        let mut m = exemplo();
        m.arquivos[1].conteudo = Conteudo::Ligado("bin/nada".into());
        assert!(Manifesto::ler(&m.texto()).is_err());
    }
}
