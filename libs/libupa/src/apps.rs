//! As regras de um app de fora (Etapa 15), o mesmo para um app do modo
//! desenvolvedor e um app da loja: o `upa` confere no aparelho, e a
//! curadoria automática da loja confere antes de publicar.
//!
//! Um app de fora só traz:
//!
//! - `bin/<nome>`, o programa, com a marca de app de fora (`APP`,
//!   `0o2000`): o núcleo só o deixa usar o que a pessoa deu;
//! - `dados/apps/<nome>.toml`, a entrada do Início, com
//!   `programa = "<nome>"` e as permissões que o app pode pedir;
//! - arquivos em `dados/<nome>/`.
//!
//! Nenhum arquivo roda como o dono, nenhum é uma ligação, e o pacote não é
//! essencial nem depende de outros.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::manifesto::{Conteudo, Manifesto};
use crate::texto;

/// A marca de app de fora no programa.
pub const MARCA_APP: u32 = 0o2000;

/// As permissões que o Upaon conhece (veja `libtela::permissoes`).
pub const PERMISSOES: &[&str] = &["rede"];

/// Confere os arquivos do pacote de um app de fora.
pub fn conferir_arquivos(nome: &str, m: &Manifesto) -> Result<(), String> {
    let programa = format!("bin/{nome}");
    let inicio = format!("dados/apps/{nome}.toml");
    let dados = format!("dados/{nome}/");
    let mut tem_programa = false;
    for a in &m.arquivos {
        let caminho = &a.caminho;
        let permitido = *caminho == programa || *caminho == inicio || caminho.starts_with(&dados);
        if !permitido || !crate::caminho_seguro(caminho) {
            return Err(format!(
                "recusei {nome}: um app de fora não pode trazer {caminho}"
            ));
        }
        let marca = if *caminho == programa {
            tem_programa = true;
            MARCA_APP
        } else {
            0
        };
        match &a.conteudo {
            Conteudo::Dados { modo, .. } if modo & 0o7000 != marca => {
                return Err(if marca == MARCA_APP {
                    format!(
                        "recusei {nome}: {caminho} não tem a marca de app ({modo:04o}; empacote com o upaon-sdk)"
                    )
                } else {
                    format!("recusei {nome}: {caminho} pede permissões especiais ({modo:04o})")
                });
            }
            Conteudo::Ligado(_) => {
                return Err(format!("recusei {nome}: {caminho} é uma ligação"));
            }
            _ => {}
        }
    }
    if !tem_programa {
        return Err(format!("recusei {nome}: falta o programa bin/{nome}"));
    }
    if m.essencial {
        return Err(format!("recusei {nome}: um app de fora não é essencial"));
    }
    if !m.dependencias.is_empty() {
        return Err(format!(
            "recusei {nome}: um app de fora não tem dependências"
        ));
    }
    Ok(())
}

/// A entrada do Início de um app de fora: o título e as permissões.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    pub titulo: String,
    pub permissoes: Vec<String>,
}

/// Lê e confere a entrada do Início do app `nome`: uma seção `[[app]]` com
/// `programa = "<nome>"` e só permissões que o Upaon conhece.
pub fn ler_entrada(nome: &str, texto: &str) -> Result<Entrada, String> {
    let blocos = texto::ler(texto).map_err(|e| format!("a entrada do Início de {nome}: {e}"))?;
    let apps: Vec<_> = blocos
        .iter()
        .filter(|b| b.nome == "app" && b.lista)
        .collect();
    let [app] = apps[..] else {
        return Err(format!(
            "a entrada do Início de {nome} precisa de uma seção [[app]]"
        ));
    };
    if app.texto("programa") != Some(nome) {
        return Err(format!("a entrada do Início de {nome} abre outro programa"));
    }
    let mut permissoes = Vec::new();
    if let Some(valor) = app.valor("permissoes") {
        let lista = valor
            .lista()
            .ok_or(format!("as permissões de {nome} precisam ser uma lista"))?;
        for p in lista {
            let p = p.texto().filter(|p| PERMISSOES.contains(p)).ok_or(format!(
                "{nome} pede uma permissão que o Upaon não conhece (conhece: {})",
                PERMISSOES.join(", ")
            ))?;
            if !permissoes.iter().any(|q| q == p) {
                permissoes.push(p.to_string());
            }
        }
    }
    Ok(Entrada {
        titulo: app
            .texto("nome")
            .filter(|t| !t.is_empty())
            .unwrap_or(nome)
            .to_string(),
        permissoes,
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::manifesto::Arquivo;
    use crate::versao::Versao;

    fn manifesto(arquivos: Vec<(&str, u32)>) -> Manifesto {
        Manifesto {
            nome: "ola".into(),
            versao: Versao::ler("0.1.0").unwrap(),
            arquitetura: "x86_64".into(),
            descricao: String::new(),
            essencial: false,
            dependencias: Vec::new(),
            bibliotecas: Vec::new(),
            arquivos: arquivos
                .into_iter()
                .map(|(c, modo)| Arquivo {
                    caminho: c.into(),
                    conteudo: Conteudo::Dados {
                        sha256: "0".repeat(64),
                        modo,
                    },
                })
                .collect(),
        }
    }

    #[test]
    fn so_o_programa_a_entrada_e_os_dados() {
        let bom = manifesto(alloc::vec![
            ("bin/ola", 0o2755),
            ("dados/apps/ola.toml", 0o644),
            ("dados/ola/som.wav", 0o644),
        ]);
        assert!(conferir_arquivos("ola", &bom).is_ok());
        let sem_marca = manifesto(alloc::vec![("bin/ola", 0o755)]);
        assert!(conferir_arquivos("ola", &sem_marca).is_err());
        let fora = manifesto(alloc::vec![("bin/ola", 0o2755), ("bin/base", 0o755)]);
        assert!(conferir_arquivos("ola", &fora).is_err());
        let como_dono = manifesto(alloc::vec![("bin/ola", 0o6755)]);
        assert!(conferir_arquivos("ola", &como_dono).is_err());
        assert!(conferir_arquivos("ola", &manifesto(Vec::new())).is_err());
    }

    #[test]
    fn a_entrada_abre_o_proprio_programa() {
        let e = ler_entrada(
            "ola",
            "[[app]]\nnome = \"Olá\"\nprograma = \"ola\"\npermissoes = [\"rede\"]\n",
        )
        .unwrap();
        assert_eq!(e.titulo, "Olá");
        assert_eq!(e.permissoes, ["rede"]);
        assert!(ler_entrada("ola", "[[app]]\nprograma = \"terminal\"\n").is_err());
        assert!(
            ler_entrada(
                "ola",
                "[[app]]\nprograma = \"ola\"\npermissoes = [\"camera\"]\n"
            )
            .is_err()
        );
    }
}
