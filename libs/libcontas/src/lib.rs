//! `libcontas`: as contas do Upaon (Etapa 7).
//!
//! - `/config/contas.toml` (todos leem): uma linha por conta,
//!   `nome = "uid grupos pasta"`, com o grupo principal primeiro, e uma
//!   por grupo, `grupo.nome = "gid"`.
//! - `/config/senhas` (só a raiz lê): `nome = "hash"`, com o hash Argon2id
//!   da senha, ou `"!"` para uma conta que não entra pelo `login` (a raiz).
//! - `/config/elevar.toml`: quem pode usar o `elevar`, e para quais
//!   comandos.
//!
//! As senhas (feature `senhas`) ficam de fora dos programas que só leem
//! as contas, como o `base`.

#![no_std]

extern crate alloc;

#[cfg(feature = "senhas")]
pub mod senhas;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libupaon::Erro;
use libupaon::arquivos::{self, Arquivo};

pub const ARQUIVO_CONTAS: &str = "/config/contas.toml";
pub const ARQUIVO_SENHAS: &str = "/config/senhas";
pub const ARQUIVO_ELEVAR: &str = "/config/elevar.toml";
/// Onde ficam as pastas pessoais.
pub const PASTA_USUARIOS: &str = "/usuarios";
/// O primeiro número das contas de pessoas (abaixo, as do sistema).
pub const PRIMEIRO_UID: u32 = 1000;

/// Lê linhas `chave = "valor"`, sem os comentários (`#`).
pub fn ler_pares(texto: &str) -> Vec<(String, String)> {
    let mut pares = Vec::new();
    for linha in texto.lines() {
        let linha = linha.split('#').next().unwrap_or("").trim();
        let Some((chave, valor)) = linha.split_once('=') else {
            continue;
        };
        let valor = valor.trim();
        if let Some(valor) = valor.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            pares.push((chave.trim().to_string(), valor.to_string()));
        }
    }
    pares
}

/// Lê um arquivo de texto inteiro.
pub fn ler_texto(caminho: &str) -> Result<String, Erro> {
    arquivos::ler_arquivo(caminho).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Grava um arquivo de texto inteiro, guardando as permissões dele.
pub fn gravar_texto(caminho: &str, texto: &str) -> Result<(), Erro> {
    Arquivo::criar(caminho)?.escrever(texto.as_bytes())
}

#[derive(Clone, Debug)]
pub struct Conta {
    pub nome: String,
    pub uid: u32,
    /// O primeiro é o grupo principal.
    pub grupos: Vec<String>,
    pub pasta: String,
}

#[derive(Clone, Debug)]
pub struct Grupo {
    pub nome: String,
    pub gid: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Contas {
    pub contas: Vec<Conta>,
    pub grupos: Vec<Grupo>,
}

/// Diz se um nome serve para conta ou grupo: começa com letra minúscula e
/// tem só letras minúsculas, números, `-` e `_`, até 32.
pub fn nome_valido(nome: &str) -> bool {
    let mut letras = nome.chars();
    matches!(letras.next(), Some('a'..='z'))
        && nome.len() <= 32
        && letras.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_'))
}

impl Contas {
    pub fn ler() -> Result<Contas, Erro> {
        Ok(Contas::de_texto(&ler_texto(ARQUIVO_CONTAS)?))
    }

    pub fn de_texto(texto: &str) -> Contas {
        let mut contas = Contas::default();
        for (chave, valor) in ler_pares(texto) {
            if let Some(nome) = chave.strip_prefix("grupo.") {
                if let Ok(gid) = valor.trim().parse() {
                    contas.grupos.push(Grupo {
                        nome: nome.to_string(),
                        gid,
                    });
                }
                continue;
            }
            let mut campos = valor.split_whitespace();
            let (Some(uid), Some(grupos), Some(pasta)) =
                (campos.next(), campos.next(), campos.next())
            else {
                continue;
            };
            let Ok(uid) = uid.parse() else { continue };
            contas.contas.push(Conta {
                nome: chave,
                uid,
                grupos: grupos.split(',').map(String::from).collect(),
                pasta: pasta.to_string(),
            });
        }
        contas
    }

    pub fn texto(&self) -> String {
        let mut texto = String::from(
            "# Contas do Upaon: nome = \"uid grupos pasta\" (o primeiro grupo é o\n\
             # principal). Mude com o comando contas.\n",
        );
        for c in &self.contas {
            texto += &format!(
                "{} = \"{} {} {}\"\n",
                c.nome,
                c.uid,
                c.grupos.join(","),
                c.pasta
            );
        }
        texto += "\n# Grupos: grupo.nome = \"gid\"\n";
        for g in &self.grupos {
            texto += &format!("grupo.{} = \"{}\"\n", g.nome, g.gid);
        }
        texto
    }

    pub fn gravar(&self) -> Result<(), Erro> {
        gravar_texto(ARQUIVO_CONTAS, &self.texto())
    }

    pub fn conta(&self, nome: &str) -> Option<&Conta> {
        self.contas.iter().find(|c| c.nome == nome)
    }

    pub fn conta_por_uid(&self, uid: u32) -> Option<&Conta> {
        self.contas.iter().find(|c| c.uid == uid)
    }

    pub fn grupo(&self, nome: &str) -> Option<&Grupo> {
        self.grupos.iter().find(|g| g.nome == nome)
    }

    pub fn grupo_por_gid(&self, gid: u32) -> Option<&Grupo> {
        self.grupos.iter().find(|g| g.gid == gid)
    }

    /// O nome de um usuário, ou o número se ele não tem conta.
    pub fn nome_do_usuario(&self, uid: u32) -> String {
        self.conta_por_uid(uid)
            .map(|c| c.nome.clone())
            .unwrap_or_else(|| uid.to_string())
    }

    pub fn nome_do_grupo(&self, gid: u32) -> String {
        self.grupo_por_gid(gid)
            .map(|g| g.nome.clone())
            .unwrap_or_else(|| gid.to_string())
    }

    /// O grupo principal e os grupos extras de uma conta, em números.
    pub fn gids(&self, conta: &Conta) -> (u32, Vec<u32>) {
        let numeros: Vec<u32> = conta
            .grupos
            .iter()
            .filter_map(|g| self.grupo(g).map(|g| g.gid))
            .collect();
        let principal = numeros.first().copied().unwrap_or(conta.uid);
        (principal, numeros.into_iter().skip(1).collect())
    }

    /// O próximo número livre para uma conta ou um grupo de pessoa.
    pub fn proximo_numero(&self) -> u32 {
        self.contas
            .iter()
            .map(|c| c.uid)
            .chain(self.grupos.iter().map(|g| g.gid))
            .filter(|&n| n >= PRIMEIRO_UID)
            .max()
            .map_or(PRIMEIRO_UID, |n| n + 1)
    }
}

/// Diz se `/config/elevar.toml` deixa a `conta` (com os `grupos`) rodar
/// `comando` como raiz. Linhas `usuario.<nome> = "comandos"` e
/// `grupo.<nome> = "comandos"`; `"todos"` deixa qualquer comando, senão
/// vão os nomes dos comandos separados por espaço.
pub fn pode_elevar(texto: &str, conta: &str, grupos: &[String], comando: &str) -> bool {
    let comando = comando.rsplit('/').next().unwrap_or(comando);
    ler_pares(texto).iter().any(|(chave, valor)| {
        let vale = match chave.split_once('.') {
            Some(("usuario", nome)) => nome == conta,
            Some(("grupo", nome)) => grupos.iter().any(|g| g == nome),
            _ => false,
        };
        vale && (valor.trim() == "todos" || valor.split_whitespace().any(|c| c == comando))
    })
}

/// As permissões em texto, como o `ls -l`: `rwxr-xr-x`, com `s` no lugar
/// do `x` do dono num programa `COMO_DONO` e `a` no lugar do `x` do grupo
/// num app de fora (a marca `APP`, Etapa 15).
pub fn texto_permissoes(modo: u32) -> String {
    let mut texto = String::new();
    for (i, letra) in "rwxrwxrwx".chars().enumerate() {
        let bit = 1 << (8 - i);
        texto.push(if modo & bit != 0 { letra } else { '-' });
    }
    if modo & 0o4000 != 0 {
        texto.replace_range(2..3, if modo & 0o100 != 0 { "s" } else { "S" });
    }
    if modo & 0o2000 != 0 {
        texto.replace_range(5..6, if modo & 0o010 != 0 { "a" } else { "A" });
    }
    texto
}
