//! As falhas conhecidas nas bibliotecas dos apps (Etapa 15, seção 4.7 do
//! plano). O `upa atualizar` baixa a lista assinada (`falhas.toml`) do
//! repositório do sistema e guarda em [`GUARDADA`]; a cada geração nova, o
//! `upa` cruza a lista com as bibliotecas de cada pacote e escreve o que
//! cada app perde em `restricoes.toml`, na pasta da geração
//! (`/sistema/atual/restricoes.toml`), que o `vitral` e as Configurações
//! leem. Como o arquivo fica na geração, voltar para uma geração antiga
//! traz de volta as restrições dela.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupa::assinatura;
use libupa::falhas::{Falhas, Restricao};
use libupaon::arquivos::{self, Arquivo};
use libupaon::{eimprimirln, imprimirln};

use crate::repositorio::{self, Origem};
use crate::{R, geracao, instalar};

/// A última lista de falhas conferida.
const GUARDADA: &str = "/sistema/upa/falhas.toml";

/// A lista guardada (vazia se o `upa` ainda não baixou nenhuma).
pub fn guardada() -> Falhas {
    arquivos::ler_arquivo(GUARDADA)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| Falhas::ler(&t).ok())
        .unwrap_or_default()
}

/// Baixa e confere a lista do repositório do sistema. Um repositório sem
/// lista não muda nada; uma lista mais velha que a guardada é recusada.
pub fn baixar(origem: &Origem) -> R {
    let Ok(texto) = origem.ler_texto("falhas.toml") else {
        return Ok(());
    };
    let raiz = repositorio::chave_raiz()?;
    let falhas = assinatura::conferir_falhas(
        &raiz,
        &origem.ler_texto("chaves.toml")?,
        &origem.ler_texto("chaves.sig")?,
        &texto,
        &origem.ler_texto("falhas.sig")?,
    )
    .map_err(|e| format!("recusei a lista de falhas de {origem}: {e}"))?;
    let antes = guardada();
    if falhas.versao < antes.versao {
        return Err(format!(
            "recusei a lista de falhas {}: já usei a {}, mais nova",
            falhas.versao, antes.versao
        ));
    }
    if falhas.versao > antes.versao {
        // Todos leem (o `upa falhas` roda sem a raiz): a pasta também.
        let _ = arquivos::criar_pasta("/sistema/upa");
        let _ = arquivos::mudar_permissoes("/sistema/upa", 0o755);
        Arquivo::criar(GUARDADA)
            .and_then(|a| a.escrever(texto.as_bytes()))
            .and_then(|_| arquivos::mudar_permissoes(GUARDADA, 0o644))
            .map_err(|e| format!("{GUARDADA}: {e}"))?;
        crate::anotar(&format!(
            "falhas: lista {} com {} falha(s)",
            falhas.versao,
            falhas.lista.len()
        ));
    }
    Ok(())
}

fn arquivo_da_geracao(n: u32) -> String {
    format!("{}/restricoes.toml", geracao::pasta(n))
}

/// Os apps com restrição numa geração e o texto de cada um.
fn restritos(n: u32) -> Vec<(String, String)> {
    let Some(texto) = arquivos::ler_arquivo(&arquivo_da_geracao(n))
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
    else {
        return Vec::new();
    };
    let mut lista: Vec<(String, String)> = Vec::new();
    for linha in texto.lines() {
        let linha = linha.trim();
        if let Some(app) = linha.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            lista.push((app.into(), String::new()));
        } else if let Some((_, texto)) = lista.last_mut() {
            *texto += linha;
        }
    }
    lista
}

/// As restrições dos pacotes da geração `n`.
fn calcular(n: u32) -> Result<Vec<Restricao>, String> {
    let falhas = guardada();
    let mut lista = Vec::new();
    if falhas.lista.is_empty() {
        return Ok(lista);
    }
    for (nome, versao) in geracao::pacotes(n)? {
        let Ok(m) = instalar::manifesto(&nome, &versao) else {
            continue;
        };
        if let Some(r) = falhas.restricao(&nome, &m.bibliotecas, libupa::apps::PERMISSOES) {
            lista.push(r);
        }
    }
    Ok(lista)
}

/// Escreve as restrições da geração em uso e avisa o que mudou desde a
/// geração `antes` (ou desde a última conferência, se é a mesma). Com
/// `todas`, avisa também as que já existiam.
pub fn conferir(antes: Option<u32>, todas: bool) {
    let Some(n) = geracao::atual() else { return };
    let anteriores = antes.map(restritos).unwrap_or_default();
    let lista = match calcular(n) {
        Ok(l) => l,
        Err(e) => {
            eimprimirln!("upa: não consegui conferir as falhas conhecidas: {e}");
            return;
        }
    };
    let caminho = arquivo_da_geracao(n);
    let gravado = Arquivo::criar(&caminho)
        .and_then(|a| a.escrever(Restricao::texto(&lista).as_bytes()))
        .and_then(|_| arquivos::mudar_permissoes(&caminho, 0o644));
    if let Err(e) = gravado {
        eimprimirln!("upa: {caminho}: {e}");
    }
    let agora = restritos(n);
    for r in &lista {
        let igual = anteriores
            .iter()
            .any(|antes| *antes.0 == r.app && agora.contains(antes));
        if todas || !igual {
            imprimirln!("Aviso: {}", r.aviso());
            crate::anotar(&format!("falhas: {}", r.aviso()));
        }
    }
    for (app, _) in &anteriores {
        if !lista.iter().any(|r| r.app == *app) {
            imprimirln!("{app}: a falha foi corrigida; o app voltou ao normal.");
            crate::anotar(&format!("falhas: {app} corrigido"));
        }
    }
}

/// `upa falhas`: a lista guardada e o que vale para os apps instalados.
pub fn mostrar() -> R {
    let falhas = guardada();
    if falhas.versao == 0 {
        imprimirln!("Ainda não tenho a lista de falhas (ela vem com o upa atualizar).");
    } else {
        imprimirln!(
            "Lista de falhas {}: {} falha(s) conhecida(s).",
            falhas.versao,
            falhas.lista.len()
        );
    }
    let n = geracao::atual().ok_or("nenhuma geração instalada")?;
    let lista = calcular(n)?;
    if lista.is_empty() {
        imprimirln!("Nenhum app instalado tem falha conhecida.");
    }
    for r in &lista {
        imprimirln!("Aviso: {}", r.aviso());
    }
    Ok(())
}
