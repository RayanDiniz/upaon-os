//! Os pacotes em `/pacotes/<nome>/<versão>/`: os arquivos e o
//! `MANIFESTO.toml`. Um pacote é desembrulhado numa pasta ao lado e só
//! renomeado para o lugar no fim, então uma pasta em `/pacotes` sempre tem
//! o pacote inteiro.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupa::manifesto::{Conteudo, Manifesto};
use libupa::versao::Versao;
use libupaon::arquivos::{self, Arquivo};

use crate::geracao::{apagar_tudo, criar_pastas_ate};
use crate::repositorio::{ARQUITETURA, Repositorio};

const PASTA: &str = "/pacotes";

pub fn pasta(nome: &str, versao: &Versao) -> String {
    format!("{PASTA}/{nome}/{versao}")
}

/// O caminho de um arquivo do pacote instalado.
pub fn caminho(nome: &str, versao: &Versao, arquivo: &str) -> String {
    format!("{}/{arquivo}", pasta(nome, versao))
}

pub fn manifesto(nome: &str, versao: &Versao) -> Result<Manifesto, String> {
    let caminho = caminho(nome, versao, "MANIFESTO.toml");
    let bytes = arquivos::ler_arquivo(&caminho).map_err(|e| format!("{caminho}: {e}"))?;
    let texto = String::from_utf8(bytes).map_err(|_| format!("{caminho} não é texto"))?;
    Manifesto::ler(&texto).map_err(|e| format!("{caminho}: {e}"))
}

/// Deixa o pacote em `/pacotes/<nome>/<versão>/`, se ainda não está:
/// baixa, confere (SHA-256 contra o índice e cada arquivo contra o
/// manifesto) e desembrulha.
pub fn preparar(repo: &Repositorio, nome: &str, versao: &Versao) -> Result<(), String> {
    let destino = pasta(nome, versao);
    if manifesto(nome, versao).is_ok() {
        return Ok(());
    }
    let upa = repo.baixar(nome, versao)?;
    let pacote = libupa::pacote::abrir(&upa).map_err(|e| format!("recusei {nome}: {e}"))?;
    let m = &pacote.manifesto;
    if m.nome != nome || m.versao != *versao || m.arquitetura != ARQUITETURA {
        return Err(format!(
            "recusei {nome}: o manifesto diz {} {} ({}), e o índice, {nome} {versao} ({ARQUITETURA})",
            m.nome, m.versao, m.arquitetura
        ));
    }
    libupaon::imprimirln!("  {nome} {versao}");
    let temporaria = format!("{destino}.parcial");
    apagar_tudo(&temporaria);
    let resultado = desembrulhar(&temporaria, m, &pacote.arquivos)
        .and_then(|_| arquivos::renomear(&temporaria, &destino).map_err(|e| format!("{e}")));
    if let Err(e) = resultado {
        apagar_tudo(&temporaria);
        return Err(format!("instalando {nome}: {e}"));
    }
    Ok(())
}

fn desembrulhar(pasta: &str, m: &Manifesto, dados: &[(String, Vec<u8>)]) -> Result<(), String> {
    criar_pastas_ate(&format!("{pasta}/"))?;
    let gravar = |caminho: &str, bytes: &[u8]| -> Result<(), String> {
        criar_pastas_ate(caminho)?;
        Arquivo::criar(caminho)
            .and_then(|a| a.escrever(bytes))
            .map_err(|e| format!("{caminho}: {e}"))
    };
    for a in &m.arquivos {
        let destino = format!("{pasta}/{}", a.caminho);
        match &a.conteudo {
            Conteudo::Dados { modo, .. } => {
                let bytes = &dados
                    .iter()
                    .find(|(c, _)| *c == a.caminho)
                    .ok_or_else(|| format!("faltam os dados de {}", a.caminho))?
                    .1;
                gravar(&destino, bytes)?;
                arquivos::mudar_permissoes(&destino, *modo)
                    .map_err(|e| format!("{destino}: {e}"))?;
            }
            Conteudo::Ligado(alvo) => {
                criar_pastas_ate(&destino)?;
                arquivos::ligar(&format!("{pasta}/{alvo}"), &destino)
                    .map_err(|e| format!("{destino}: {e}"))?;
            }
        }
    }
    gravar(&format!("{pasta}/MANIFESTO.toml"), m.texto().as_bytes())
}

/// O que não bate entre os arquivos instalados e o manifesto.
pub fn verificar(nome: &str, versao: &Versao) -> Vec<String> {
    let m = match manifesto(nome, versao) {
        Ok(m) => m,
        Err(e) => return alloc::vec![e],
    };
    let mut problemas = Vec::new();
    for a in &m.arquivos {
        let Conteudo::Dados { sha256, modo } = &a.conteudo else {
            continue;
        };
        let caminho = caminho(nome, versao, &a.caminho);
        match arquivos::ler_arquivo(&caminho) {
            Err(e) => problemas.push(format!("{}: {e}", a.caminho)),
            Ok(bytes) if libupa::sha256(&bytes) != *sha256 => {
                problemas.push(format!("{} foi alterado", a.caminho))
            }
            Ok(_) => {
                if let Ok(info) = arquivos::info(&caminho)
                    && info.modo != *modo
                {
                    problemas.push(format!(
                        "{}: permissões {:04o}, e o manifesto diz {modo:04o}",
                        a.caminho, info.modo
                    ));
                }
            }
        }
    }
    problemas
}
