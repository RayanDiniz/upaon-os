//! O `indice.toml` de um repositório: o número do índice e, para cada
//! pacote, a versão, o arquivo `.upa` e o SHA-256 dele. O índice é o que se
//! assina (`indice.sig`); como ele traz o SHA-256 de cada `.upa`, basta
//! conferir o hash do pacote contra o índice.
//!
//! ```toml
//! versao = 3
//! arquitetura = "x86_64"
//!
//! [[pacote]]
//! nome = "editar"
//! versao = "0.1.0"
//! arquivo = "editar-0.1.0-x86_64.upa"
//! sha256 = "..."
//! tamanho = 41234
//! descricao = "Editor de texto de tela cheia"
//! essencial = true
//! dependencias = { base = ">=0.1" }
//! ```
//!
//! No índice da loja (Etapa 15), cada app traz também `titulo`,
//! `desenvolvedor` e `permissoes` (como `["rede"]`), para a loja mostrar
//! sem baixar o pacote.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::manifesto::ler_dependencias;
use crate::texto::{self, Valor, aspas, chave};
use crate::versao::{Requisito, Versao};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    pub nome: String,
    pub versao: Versao,
    pub arquivo: String,
    pub sha256: String,
    pub tamanho: u64,
    pub descricao: String,
    pub essencial: bool,
    pub dependencias: Vec<(String, Requisito)>,
    /// Só na loja: o nome do app no Início, a conta de quem publicou e as
    /// permissões que o app pode pedir. Vazios nos outros índices.
    pub titulo: String,
    pub desenvolvedor: String,
    pub permissoes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Indice {
    /// Cresce a cada publicação. O `upa` recusa um índice mais velho que o
    /// último que já viu.
    pub versao: u64,
    pub arquitetura: String,
    pub pacotes: Vec<Entrada>,
}

impl Indice {
    pub fn ler(texto: &str) -> Result<Indice, String> {
        let blocos = texto::ler(texto)?;
        let raiz = &blocos[0];
        let mut indice = Indice {
            versao: raiz
                .valor("versao")
                .and_then(Valor::numero)
                .ok_or("o índice não tem versao")?,
            arquitetura: raiz
                .texto("arquitetura")
                .ok_or("o índice não tem arquitetura")?
                .into(),
            pacotes: Vec::new(),
        };
        for bloco in &blocos[1..] {
            if bloco.nome != "pacote" || !bloco.lista {
                return Err(format!("seção desconhecida no índice: {}", bloco.nome));
            }
            let campo = |nome: &str| {
                bloco
                    .texto(nome)
                    .map(String::from)
                    .ok_or_else(|| format!("um pacote do índice não tem {nome}"))
            };
            let nome = campo("nome")?;
            if !crate::nome_valido(&nome) {
                return Err(format!("nome de pacote inválido no índice: {nome}"));
            }
            let arquivo = campo("arquivo")?;
            if arquivo.contains('/') || !arquivo.ends_with(".upa") {
                return Err(format!("arquivo inválido no índice: {arquivo}"));
            }
            let sha256 = campo("sha256")?;
            if sha256.len() != 64 || crate::de_hex(&sha256).is_none() {
                return Err(format!("sha256 inválido para {nome}"));
            }
            let versao = Versao::ler(&campo("versao")?)
                .ok_or_else(|| format!("versão inválida para {nome}"))?;
            let dependencias = match bloco.valor("dependencias") {
                None => Vec::new(),
                Some(v) => ler_dependencias(v.tabela().ok_or("dependencias precisa ser tabela")?)?,
            };
            if indice
                .pacotes
                .iter()
                .any(|p| p.nome == nome && p.versao == versao)
            {
                return Err(format!("{nome} {versao} aparece duas vezes no índice"));
            }
            indice.pacotes.push(Entrada {
                nome,
                versao,
                arquivo,
                sha256,
                tamanho: bloco.valor("tamanho").and_then(Valor::numero).unwrap_or(0),
                descricao: bloco.texto("descricao").unwrap_or("").into(),
                essencial: bloco
                    .valor("essencial")
                    .and_then(Valor::logico)
                    .unwrap_or(false),
                dependencias,
                titulo: bloco.texto("titulo").unwrap_or("").into(),
                desenvolvedor: bloco.texto("desenvolvedor").unwrap_or("").into(),
                permissoes: bloco
                    .valor("permissoes")
                    .and_then(Valor::lista)
                    .map(|l| {
                        l.iter()
                            .filter_map(Valor::texto)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default(),
            });
        }
        Ok(indice)
    }

    pub fn texto(&self) -> String {
        let mut t = String::from("# Índice de pacotes do Upaon. Assinado em indice.sig.\n");
        t.push_str(&format!("versao = {}\n", self.versao));
        t.push_str(&format!("arquitetura = {}\n", aspas(&self.arquitetura)));
        for p in &self.pacotes {
            t.push_str("\n[[pacote]]\n");
            t.push_str(&format!("nome = {}\n", aspas(&p.nome)));
            t.push_str(&format!("versao = \"{}\"\n", p.versao));
            t.push_str(&format!("arquivo = {}\n", aspas(&p.arquivo)));
            t.push_str(&format!("sha256 = \"{}\"\n", p.sha256));
            t.push_str(&format!("tamanho = {}\n", p.tamanho));
            t.push_str(&format!("descricao = {}\n", aspas(&p.descricao)));
            t.push_str(&format!("essencial = {}\n", p.essencial));
            let deps: Vec<String> = p
                .dependencias
                .iter()
                .map(|(n, r)| format!("{} = {}", chave(n), aspas(&r.to_string())))
                .collect();
            t.push_str(&format!("dependencias = {{ {} }}\n", deps.join(", ")));
            if !p.titulo.is_empty() {
                t.push_str(&format!("titulo = {}\n", aspas(&p.titulo)));
            }
            if !p.desenvolvedor.is_empty() {
                t.push_str(&format!("desenvolvedor = {}\n", aspas(&p.desenvolvedor)));
            }
            if !p.permissoes.is_empty() {
                let lista: Vec<String> = p.permissoes.iter().map(|x| aspas(x)).collect();
                t.push_str(&format!("permissoes = [{}]\n", lista.join(", ")));
            }
        }
        t
    }

    /// As versões de um pacote, da maior para a menor.
    pub fn versoes(&self, nome: &str) -> Vec<&Entrada> {
        let mut v: Vec<&Entrada> = self.pacotes.iter().filter(|p| p.nome == nome).collect();
        v.sort_by_key(|e| core::cmp::Reverse(e.versao));
        v
    }

    pub fn achar(&self, nome: &str, versao: &Versao) -> Option<&Entrada> {
        self.pacotes
            .iter()
            .find(|p| p.nome == nome && p.versao == *versao)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ida_e_volta() {
        let i = Indice {
            versao: 7,
            arquitetura: "aarch64".into(),
            pacotes: alloc::vec![Entrada {
                nome: "ola".into(),
                versao: Versao::ler("0.1.0").unwrap(),
                arquivo: "ola-0.1.0-aarch64.upa".into(),
                sha256: "b".repeat(64),
                tamanho: 10,
                descricao: "Diz olá".into(),
                essencial: false,
                dependencias: alloc::vec![("base".into(), Requisito::ler(">=0.1").unwrap())],
                titulo: "Olá".into(),
                desenvolvedor: "maria".into(),
                permissoes: alloc::vec!["rede".into()],
            }],
        };
        let lido = Indice::ler(&i.texto()).unwrap();
        assert_eq!(lido, i);
        assert_eq!(lido.versoes("ola").len(), 1);
    }

    #[test]
    fn recusa_arquivo_fora_da_pasta() {
        let t = "versao = 1\narquitetura = \"x\"\n[[pacote]]\nnome = \"a\"\nversao = \"1.0.0\"\narquivo = \"../a.upa\"\nsha256 = \"".to_string()
            + &"c".repeat(64)
            + "\"\n";
        assert!(Indice::ler(&t).is_err());
    }
}
