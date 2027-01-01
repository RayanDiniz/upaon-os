//! A loja de apps (Etapa 15): apps de outros desenvolvedores, publicados com
//! uma conta e aprovados por uma curadoria automática (veja a ferramenta
//! `upaon-loja`). A loja fica no mesmo lugar das atualizações do sistema,
//! com o índice assinado pela chave da loja, e os apps entram como os do
//! modo desenvolvedor: só o programa (com a marca de app de fora), a
//! entrada do Início e os dados. Todos são grátis.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::imprimirln;

use crate::{R, geracao, repositorio};

pub const AJUDA: &str = "\
Uso: upa loja [comando]

  (sem comando)        os apps da loja
  lista                os apps da loja, uma linha por app, para o app Loja
  instalar <app>       instala (ou atualiza) um app da loja
  remover <app>        remove um app da loja

Instalar e remover precisam da raiz (o app Loja pede ao sistema).";

pub fn comando(args: &[&str], sim: bool) -> R {
    match args {
        [] => listar(false),
        ["lista"] => listar(true),
        ["instalar", app] => instalar(app, sim),
        ["remover", app] => crate::remover(&[app], sim),
        _ => {
            imprimirln!("{AJUDA}");
            Ok(())
        }
    }
}

/// Os apps da loja, a versão mais nova de cada um, com a versão instalada.
fn listar(para_o_app: bool) -> R {
    let loja = repositorio::abrir_loja()?;
    let instalados = geracao::atual()
        .and_then(|n| geracao::pacotes(n).ok())
        .unwrap_or_default();
    let mut nomes: Vec<&str> = loja
        .indice
        .pacotes
        .iter()
        .map(|p| p.nome.as_str())
        .collect();
    nomes.sort_unstable();
    nomes.dedup();
    if nomes.is_empty() && !para_o_app {
        imprimirln!("A loja ainda não tem apps.");
    }
    let limpo = |t: &str| -> String { t.replace(['\t', '\n'], " ") };
    for nome in nomes {
        let e = loja.indice.versoes(nome)[0];
        let instalada = instalados.get(nome).map(|v| format!("{v}"));
        if para_o_app {
            imprimirln!(
                "app\t{nome}\t{}\t{}\t{}\t{}\t{}\t{}",
                e.versao,
                limpo(if e.titulo.is_empty() { nome } else { &e.titulo }),
                limpo(&e.desenvolvedor),
                e.permissoes.join(","),
                instalada.as_deref().unwrap_or("-"),
                limpo(&e.descricao),
            );
            continue;
        }
        let estado = match &instalada {
            Some(v) if *v == format!("{}", e.versao) => String::from(" (instalado)"),
            Some(v) => format!(" (instalado: {v})"),
            None => String::new(),
        };
        imprimirln!(
            "{nome} {} — {} (de {}){estado}",
            e.versao,
            if e.titulo.is_empty() { nome } else { &e.titulo },
            e.desenvolvedor
        );
        if !e.descricao.is_empty() {
            imprimirln!("    {}", e.descricao);
        }
        if !e.permissoes.is_empty() {
            imprimirln!("    pede: {}", e.permissoes.join(", "));
        }
    }
    Ok(())
}

fn instalar(app: &str, sim: bool) -> R {
    crate::precisa_de_raiz("loja")?;
    let loja = repositorio::abrir_loja()?;
    let entrou = crate::apps_de_fora::instalar(&loja, &[String::from(app)], sim, false, "loja")?;
    if !entrou.is_empty() {
        imprimirln!("upa: loja: instalei {app}");
    }
    Ok(())
}
