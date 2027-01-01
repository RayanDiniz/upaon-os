//! As gerações do sistema: `/sistema/geracoes/<n>/` tem ligações para os
//! arquivos dos pacotes (`bin/editar` → `/pacotes/editar/0.1.0/bin/editar`)
//! e um `pacotes.toml` com o nome e a versão de cada pacote. O número da
//! geração em uso fica em `/sistema/geracao`, e a pasta dela é ligada em
//! `/sistema/atual`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libupa::manifesto::Conteudo;
use libupa::resolver::Conjunto;
use libupa::texto::{self, aspas, chave};
use libupa::versao::Versao;
use libupaon::abi::tipo;
use libupaon::arquivos::{self, Arquivo};

const PASTA: &str = "/sistema/geracoes";
const EM_USO: &str = "/sistema/geracao";
const ATUAL: &str = "/sistema/atual";

/// A pasta da geração `n`.
pub fn pasta(n: u32) -> String {
    format!("{PASTA}/{n}")
}

/// A geração em uso, se a pasta dela existe.
pub fn atual() -> Option<u32> {
    let bytes = arquivos::ler_arquivo(EM_USO).ok()?;
    let n = core::str::from_utf8(&bytes).ok()?.trim().parse().ok()?;
    arquivos::info(&format!("{PASTA}/{n}/pacotes.toml")).ok()?;
    Some(n)
}

/// As gerações que existem, em ordem.
pub fn listar() -> Vec<u32> {
    let mut lista: Vec<u32> = arquivos::listar(PASTA)
        .unwrap_or_default()
        .iter()
        .filter_map(|e| e.nome.parse().ok())
        .filter(|n| arquivos::info(&format!("{PASTA}/{n}/pacotes.toml")).is_ok())
        .collect();
    lista.sort();
    lista
}

/// Os pacotes de uma geração.
pub fn pacotes(n: u32) -> Result<Conjunto, String> {
    let caminho = format!("{PASTA}/{n}/pacotes.toml");
    let bytes = arquivos::ler_arquivo(&caminho).map_err(|e| format!("{caminho}: {e}"))?;
    let texto = String::from_utf8(bytes).map_err(|_| format!("{caminho} não é texto"))?;
    let blocos = texto::ler(&texto).map_err(|e| format!("{caminho}: {e}"))?;
    let mut conjunto = Conjunto::new();
    for (nome, valor) in &blocos[0].pares {
        let versao = valor
            .texto()
            .and_then(Versao::ler)
            .ok_or_else(|| format!("{caminho}: versão inválida de {nome}"))?;
        conjunto.insert(nome.clone(), versao);
    }
    Ok(conjunto)
}

/// Cria as pastas que faltam até `caminho` (sem ele).
pub fn criar_pastas_ate(caminho: &str) -> Result<(), String> {
    let mut fim = 0;
    while let Some(i) = caminho[fim + 1..].find('/') {
        fim += 1 + i;
        let pasta = &caminho[..fim];
        if arquivos::info(pasta).is_err() {
            arquivos::criar_pasta(pasta).map_err(|e| format!("criando {pasta}: {e}"))?;
        }
    }
    Ok(())
}

/// Apaga uma pasta e tudo dentro dela.
pub fn apagar_tudo(caminho: &str) {
    if let Ok(info) = arquivos::info(caminho)
        && info.tipo == tipo::PASTA as u64
    {
        for e in arquivos::listar(caminho).unwrap_or_default() {
            apagar_tudo(&format!("{caminho}/{}", e.nome));
        }
    }
    let _ = arquivos::remover(caminho);
}

/// Monta uma geração nova com os pacotes (que já precisam estar em
/// `/pacotes`). Devolve o número dela. Ainda não é a geração em uso.
pub fn montar(pacotes: &Conjunto) -> Result<u32, String> {
    let n = listar().last().map_or(1, |u| u + 1);
    let pasta = format!("{PASTA}/{n}");
    // Uma geração que ficou pela metade (a energia caiu) é refeita.
    apagar_tudo(&pasta);
    arquivos::criar_pasta(&pasta).map_err(|e| format!("criando {pasta}: {e}"))?;
    let mut de_quem: Vec<(String, String)> = Vec::new();
    for (nome, versao) in pacotes {
        let manifesto = crate::instalar::manifesto(nome, versao)?;
        for a in &manifesto.arquivos {
            if let Some((_, outro)) = de_quem.iter().find(|(c, _)| *c == a.caminho) {
                apagar_tudo(&pasta);
                return Err(format!(
                    "{nome} e {outro} trazem o mesmo arquivo ({}); não dá para instalar os dois",
                    a.caminho
                ));
            }
            de_quem.push((a.caminho.clone(), nome.clone()));
            let origem = crate::instalar::caminho(
                nome,
                versao,
                match &a.conteudo {
                    Conteudo::Dados { .. } => &a.caminho,
                    Conteudo::Ligado(alvo) => alvo,
                },
            );
            let destino = format!("{pasta}/{}", a.caminho);
            let ligado = criar_pastas_ate(&destino)
                .and_then(|_| arquivos::ligar(&origem, &destino).map_err(|e| format!("{e}")));
            if let Err(e) = ligado {
                apagar_tudo(&pasta);
                return Err(format!("montando a geração {n}: {destino}: {e}"));
            }
        }
    }
    let mut lista = String::from("# Pacotes desta geração (nome = versão).\n");
    for (nome, versao) in pacotes {
        lista.push_str(&format!(
            "{} = {}\n",
            chave(nome),
            aspas(&versao.to_string())
        ));
    }
    // O `pacotes.toml` vai por último: sem ele, a geração não conta.
    let gravado =
        Arquivo::criar(&format!("{pasta}/pacotes.toml")).and_then(|a| a.escrever(lista.as_bytes()));
    if let Err(e) = gravado {
        apagar_tudo(&pasta);
        return Err(format!("gravando a geração {n}: {e}"));
    }
    Ok(n)
}

/// Passa a usar a geração `n`: troca o número em `/sistema/geracao` de uma
/// vez (grava ao lado e renomeia por cima) e liga a pasta em
/// `/sistema/atual`.
pub fn usar(n: u32) -> Result<(), String> {
    let novo = format!("{EM_USO}.nova");
    Arquivo::criar(&novo)
        .and_then(|a| a.escrever(format!("{n}\n").as_bytes()))
        .and_then(|_| arquivos::renomear(&novo, EM_USO))
        .map_err(|e| format!("trocando a geração em uso: {e}"))?;
    arquivos::montar(&format!("{PASTA}/{n}"), ATUAL)
        .map_err(|e| format!("a geração {n} foi gravada, mas não liguei em {ATUAL}: {e}"))
}
