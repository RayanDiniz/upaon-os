//! Que versões instalar. Um resolvedor simples: para cada pacote pedido,
//! a maior versão do índice; para cada dependência, a versão já escolhida
//! (ou instalada) se ela serve, senão a maior que serve. Se uma escolha não
//! serve para outra dependência, para com uma explicação. Uma versão de
//! cada pacote por geração.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::indice::Indice;
use crate::versao::{Requisito, Versao};

/// O conjunto de pacotes de uma geração: nome → versão.
pub type Conjunto = BTreeMap<String, Versao>;

/// O conjunto depois de instalar `pedidos` sobre `instalados`. Um pacote
/// pedido que já está instalado passa para a maior versão do índice.
pub fn instalar(
    indice: &Indice,
    instalados: &Conjunto,
    pedidos: &[String],
) -> Result<Conjunto, String> {
    let mut escolhidos = instalados.clone();
    let mut fila: Vec<(String, Requisito, Option<String>)> = Vec::new();
    for nome in pedidos {
        let maior = indice
            .versoes(nome)
            .first()
            .map(|e| e.versao)
            .ok_or_else(|| format!("{nome} não está no repositório"))?;
        escolhidos.insert(nome.clone(), maior);
    }
    // Confere as dependências de todos os escolhidos, juntando as que
    // faltam, até não mudar mais nada.
    for (nome, versao) in escolhidos.clone() {
        empilhar_dependencias(indice, &nome, &versao, &mut fila)?;
    }
    while let Some((nome, req, quem)) = fila.pop() {
        let quem = quem.unwrap_or_default();
        if let Some(v) = escolhidos.get(&nome) {
            if req.aceita(v) {
                continue;
            }
            return Err(format!(
                "{quem} precisa de {nome} {req}, mas a geração ficaria com {nome} {v}"
            ));
        }
        let entrada = indice
            .versoes(&nome)
            .into_iter()
            .find(|e| req.aceita(&e.versao))
            .ok_or_else(|| {
                format!("{quem} precisa de {nome} {req}, que não está no repositório")
            })?;
        escolhidos.insert(nome.clone(), entrada.versao);
        empilhar_dependencias(indice, &nome, &entrada.versao, &mut fila)?;
    }
    Ok(escolhidos)
}

fn empilhar_dependencias(
    indice: &Indice,
    nome: &str,
    versao: &Versao,
    fila: &mut Vec<(String, Requisito, Option<String>)>,
) -> Result<(), String> {
    // Um pacote instalado que saiu do índice fica como está.
    if let Some(entrada) = indice.achar(nome, versao) {
        for (dep, req) in &entrada.dependencias {
            fila.push((dep.clone(), req.clone(), Some(format!("{nome} {versao}"))));
        }
    }
    Ok(())
}

/// O conjunto depois de remover `pedidos`. Recusa se outro pacote que fica
/// depende de um removido.
pub fn remover(
    indice: &Indice,
    instalados: &Conjunto,
    pedidos: &[String],
) -> Result<Conjunto, String> {
    let mut sobra = instalados.clone();
    for nome in pedidos {
        if sobra.remove(nome).is_none() {
            return Err(format!("{nome} não está instalado"));
        }
    }
    for (nome, versao) in &sobra {
        if let Some(entrada) = indice.achar(nome, versao) {
            for (dep, _) in &entrada.dependencias {
                if pedidos.contains(dep) {
                    return Err(format!("{nome} precisa de {dep}; remova os dois juntos"));
                }
            }
        }
    }
    Ok(sobra)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::indice::Entrada;

    fn entrada(nome: &str, versao: &str, deps: &[(&str, &str)]) -> Entrada {
        Entrada {
            nome: nome.into(),
            versao: Versao::ler(versao).unwrap(),
            arquivo: format!("{nome}-{versao}.upa"),
            sha256: "0".repeat(64),
            tamanho: 0,
            descricao: String::new(),
            essencial: false,
            dependencias: deps
                .iter()
                .map(|(n, r)| (String::from(*n), Requisito::ler(r).unwrap()))
                .collect(),
            titulo: String::new(),
            desenvolvedor: String::new(),
            permissoes: Vec::new(),
        }
    }

    fn indice() -> Indice {
        Indice {
            versao: 1,
            arquitetura: "x".into(),
            pacotes: alloc::vec![
                entrada("base", "0.1.0", &[]),
                entrada("base", "0.2.0", &[]),
                entrada("editar", "0.1.0", &[("base", ">=0.1, <0.2")]),
                entrada("ola", "0.1.0", &[("libnada", "*")]),
            ],
        }
    }

    fn v(t: &str) -> Versao {
        Versao::ler(t).unwrap()
    }

    #[test]
    fn escolhe_a_versao_que_serve() {
        let c = instalar(&indice(), &Conjunto::new(), &["editar".into()]).unwrap();
        assert_eq!(c.get("editar"), Some(&v("0.1.0")));
        assert_eq!(c.get("base"), Some(&v("0.1.0")));
    }

    #[test]
    fn conflito_explica() {
        let mut instalados = Conjunto::new();
        instalados.insert("base".into(), v("0.2.0"));
        let erro = instalar(&indice(), &instalados, &["editar".into()]).unwrap_err();
        assert!(erro.contains("precisa de base"), "{erro}");
    }

    #[test]
    fn dependencia_que_falta() {
        let erro = instalar(&indice(), &Conjunto::new(), &["ola".into()]).unwrap_err();
        assert!(erro.contains("libnada"), "{erro}");
        assert!(instalar(&indice(), &Conjunto::new(), &["nada".into()]).is_err());
    }

    #[test]
    fn remover_confere_quem_depende() {
        let c = instalar(&indice(), &Conjunto::new(), &["editar".into()]).unwrap();
        assert!(remover(&indice(), &c, &["base".into()]).is_err());
        let sobra = remover(&indice(), &c, &["editar".into()]).unwrap();
        assert!(sobra.contains_key("base") && !sobra.contains_key("editar"));
        assert!(remover(&indice(), &c, &["ola".into()]).is_err());
    }
}
