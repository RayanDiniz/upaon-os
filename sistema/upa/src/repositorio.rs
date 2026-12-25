//! O repositório de pacotes: a pasta com `chaves.toml`, `chaves.sig`,
//! `indice.toml`, `indice.sig` e os `.upa`. Por enquanto só o local, de
//! `/config/upa/repositorio.toml` (até a Etapa 9 trazer o HTTPS).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupa::assinatura;
use libupa::indice::Indice;
use libupaon::arquivos::{self, Arquivo};

/// A arquitetura deste `upa`, que escolhe a pasta do repositório.
pub const ARQUITETURA: &str = if cfg!(target_arch = "aarch64") {
    "aarch64"
} else {
    "x86_64"
};

/// A chave raiz pública, gravada pelo `cargo xtask` na compilação.
const CHAVE_RAIZ: Option<&str> = option_env!("UPAON_CHAVE_RAIZ");

const CONFIG: &str = "/config/upa/repositorio.toml";
const PASTA_PADRAO: &str = "/repositorio/{arquitetura}";
/// O último número de índice que o `upa` aceitou.
const VERSAO_VISTA: &str = "/sistema/upa/indice-versao";

pub struct Repositorio {
    pub pasta: String,
    pub indice: Indice,
}

fn ler_texto(caminho: &str) -> Result<String, String> {
    let bytes = arquivos::ler_arquivo(caminho).map_err(|e| format!("{caminho}: {e}"))?;
    String::from_utf8(bytes).map_err(|_| format!("{caminho} não é texto"))
}

/// A pasta do repositório: `pasta = "..."` em `/config/upa/repositorio.toml`,
/// com `{arquitetura}` trocado.
fn pasta() -> String {
    let configurada = arquivos::ler_arquivo(CONFIG).ok().and_then(|b| {
        let texto = String::from_utf8(b).ok()?;
        let blocos = libupa::texto::ler(&texto).ok()?;
        blocos[0].texto("pasta").map(String::from)
    });
    configurada
        .unwrap_or_else(|| String::from(PASTA_PADRAO))
        .replace("{arquitetura}", ARQUITETURA)
}

/// Abre o repositório e confere a cadeia de assinaturas e o número do
/// índice. Um repositório que não passa não é usado.
pub fn abrir() -> Result<Repositorio, String> {
    let pasta = pasta();
    let raiz = CHAVE_RAIZ
        .and_then(assinatura::ler_chave)
        .ok_or("este upa foi compilado sem a chave raiz; não confio em nenhum repositório")?;
    let ler = |nome: &str| ler_texto(&format!("{pasta}/{nome}"));
    let indice_texto = ler("indice.toml").map_err(|e| {
        format!(
            "não achei o repositório ({e}); o disco upaon-pacotes está montado em /repositorio?"
        )
    })?;
    let indice = assinatura::conferir_repositorio(
        &raiz,
        &ler("chaves.toml")?,
        &ler("chaves.sig")?,
        &indice_texto,
        &ler("indice.sig")?,
    )
    .map_err(|e| format!("recusei o repositório {pasta}: {e}"))?;
    if indice.arquitetura != ARQUITETURA {
        return Err(format!(
            "o repositório é de {}, e este sistema é {ARQUITETURA}",
            indice.arquitetura
        ));
    }
    if let Some(vista) = versao_vista()
        && indice.versao < vista
    {
        return Err(format!(
            "recusei o índice {} do repositório: já usei o {vista}, mais novo (alguém pode estar servindo uma versão antiga, com falhas conhecidas)",
            indice.versao
        ));
    }
    Ok(Repositorio { pasta, indice })
}

fn versao_vista() -> Option<u64> {
    let bytes = arquivos::ler_arquivo(VERSAO_VISTA).ok()?;
    core::str::from_utf8(&bytes).ok()?.trim().parse().ok()
}

impl Repositorio {
    /// Grava o número do índice usado, para recusar um mais velho depois.
    pub fn lembrar_versao(&self) {
        if versao_vista().is_none_or(|v| self.indice.versao > v)
            && let Ok(a) = Arquivo::criar(VERSAO_VISTA)
        {
            let _ = a.escrever(format!("{}\n", self.indice.versao).as_bytes());
        }
    }

    /// Lê um `.upa` e confere o tamanho e o SHA-256 contra o índice
    /// assinado.
    pub fn baixar(&self, nome: &str, versao: &libupa::versao::Versao) -> Result<Vec<u8>, String> {
        let entrada = self
            .indice
            .achar(nome, versao)
            .ok_or_else(|| format!("{nome} {versao} não está no repositório"))?;
        let caminho = format!("{}/{}", self.pasta, entrada.arquivo);
        let dados = arquivos::ler_arquivo(&caminho).map_err(|e| format!("{caminho}: {e}"))?;
        if dados.len() as u64 != entrada.tamanho || libupa::sha256(&dados) != entrada.sha256 {
            return Err(format!(
                "recusei {}: o arquivo foi alterado (o SHA-256 não bate com o índice assinado). Nada mudou no sistema",
                entrada.arquivo
            ));
        }
        Ok(dados)
    }
}
