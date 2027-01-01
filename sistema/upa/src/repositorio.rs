//! O repositório de pacotes: `chaves.toml`, `chaves.sig`, `indice.toml`,
//! `indice.sig` e os `.upa`, numa pasta (o disco `upaon-pacotes`) ou num
//! endereço `https://` (ou `http://`), conforme `/config/upa/repositorio.toml`:
//!
//! ```toml
//! endereco = "https://exemplo.com/upaon/{arquitetura}"   # ou
//! pasta = "/repositorio/{arquitetura}"
//! ```
//!
//! Sem o arquivo, a pasta padrão. Pela internet não muda nada na
//! segurança: as assinaturas e o SHA-256 são conferidos do mesmo jeito; o
//! HTTPS só esconde o que se baixa e dificulta segurar as atualizações.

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

/// O maior arquivo que o `upa` baixa (um `.upa` ou o índice).
const MAIOR_ARQUIVO: usize = 64 * 1024 * 1024;

/// De onde vêm os arquivos do repositório.
pub enum Origem {
    Pasta(String),
    Endereco(String),
}

impl core::fmt::Display for Origem {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Origem::Pasta(p) | Origem::Endereco(p) => f.write_str(p),
        }
    }
}

impl Origem {
    /// O conteúdo de um arquivo do repositório.
    pub fn ler(&self, nome: &str) -> Result<Vec<u8>, String> {
        match self {
            Origem::Pasta(pasta) => {
                let caminho = format!("{pasta}/{nome}");
                arquivos::ler_arquivo(&caminho).map_err(|e| format!("{caminho}: {e}"))
            }
            Origem::Endereco(endereco) => {
                libhttp::baixar(&format!("{endereco}/{nome}"), "Upaon-upa", MAIOR_ARQUIVO)
            }
        }
    }

    pub fn ler_texto(&self, nome: &str) -> Result<String, String> {
        String::from_utf8(self.ler(nome)?).map_err(|_| format!("{nome} não é texto"))
    }
}

pub struct Repositorio {
    pub origem: Origem,
    pub indice: Indice,
    /// Onde fica o último número de índice aceito (o do sistema e o da
    /// loja são separados); `None` num repositório de desenvolvedor.
    pub versao_vista: Option<&'static str>,
}

/// A origem configurada em `/config/upa/repositorio.toml` (`endereco` vale
/// mais que `pasta`), com `{arquitetura}` trocado.
pub fn origem() -> Origem {
    let blocos = arquivos::ler_arquivo(CONFIG)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| libupa::texto::ler(&t).ok());
    let campo = |nome: &str| {
        blocos
            .as_ref()
            .and_then(|b| b[0].texto(nome))
            .map(|t| t.replace("{arquitetura}", ARQUITETURA))
    };
    if let Some(endereco) = campo("endereco") {
        return Origem::Endereco(String::from(endereco.trim_end_matches('/')));
    }
    Origem::Pasta(
        campo("pasta").unwrap_or_else(|| PASTA_PADRAO.replace("{arquitetura}", ARQUITETURA)),
    )
}

/// Grava a origem em `/config/upa/repositorio.toml`.
pub fn configurar(origem: &Origem) -> Result<(), String> {
    let texto = match origem {
        Origem::Endereco(e) => format!(
            "# De onde o upa baixa os pacotes (ver o comando upa repositorio).\nendereco = \"{e}\"\n"
        ),
        Origem::Pasta(p) => format!(
            "# De onde o upa lê os pacotes (ver o comando upa repositorio).\npasta = \"{p}\"\n"
        ),
    };
    let _ = arquivos::criar_pasta("/config/upa");
    Arquivo::criar(CONFIG)
        .and_then(|a| a.escrever(texto.as_bytes()))
        .map_err(|e| format!("{CONFIG}: {e}"))
}

/// Abre o repositório e confere a cadeia de assinaturas e o número do
/// índice. Um repositório que não passa não é usado.
/// A chave raiz gravada no `upa`.
pub fn chave_raiz() -> Result<assinatura::ChavePublica, String> {
    CHAVE_RAIZ.and_then(assinatura::ler_chave).ok_or_else(|| {
        String::from("este upa foi compilado sem a chave raiz; não confio em nenhum repositório")
    })
}

pub fn abrir() -> Result<Repositorio, String> {
    let origem = origem();
    let raiz = CHAVE_RAIZ
        .and_then(assinatura::ler_chave)
        .ok_or("este upa foi compilado sem a chave raiz; não confio em nenhum repositório")?;
    let indice_texto = origem.ler_texto("indice.toml").map_err(|e| match origem {
        Origem::Pasta(_) => format!(
            "não achei o repositório ({e}); o disco upaon-pacotes está montado em /repositorio?"
        ),
        Origem::Endereco(_) => format!("não consegui baixar o índice do repositório: {e}"),
    })?;
    let ler = |nome: &str| origem.ler_texto(nome);
    let indice = assinatura::conferir_repositorio(
        &raiz,
        &ler("chaves.toml")?,
        &ler("chaves.sig")?,
        &indice_texto,
        &ler("indice.sig")?,
    )
    .map_err(|e| format!("recusei o repositório {origem}: {e}"))?;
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
    Ok(Repositorio {
        origem,
        indice,
        versao_vista: Some(VERSAO_VISTA),
    })
}

/// Abre o repositório de um desenvolvedor numa pasta: a lista de chaves
/// tem de estar assinada por uma das `confiaveis` (nome, chave). Devolve o
/// repositório e o nome da chave; sem chave confiável, o erro traz a chave
/// que assinou, para a pessoa decidir se confia nela.
pub fn abrir_do_desenvolvedor(
    pasta: &str,
    confiaveis: &[(String, assinatura::ChavePublica)],
) -> Result<(Repositorio, String), DoDesenvolvedor> {
    let origem = Origem::Pasta(String::from(pasta.trim_end_matches('/')));
    let ler = |nome: &str| origem.ler_texto(nome).map_err(DoDesenvolvedor::Erro);
    let chaves = ler("chaves.toml")?;
    let chaves_sig = ler("chaves.sig")?;
    let indice_texto = ler("indice.toml")?;
    let indice_sig = ler("indice.sig")?;
    let Some((nome, raiz)) = confiaveis
        .iter()
        .find(|(_, chave)| assinatura::confere(chave, chaves.as_bytes(), &chaves_sig))
    else {
        let lista = assinatura::ler_chaves(&chaves).map_err(DoDesenvolvedor::Erro)?;
        return match lista.into_iter().next() {
            Some(c) => Err(DoDesenvolvedor::Desconhecida(c.nome, c.publica)),
            None => Err(DoDesenvolvedor::Erro("a lista de chaves está vazia".into())),
        };
    };
    let indice =
        assinatura::conferir_repositorio(raiz, &chaves, &chaves_sig, &indice_texto, &indice_sig)
            .map_err(|e| DoDesenvolvedor::Erro(format!("recusei o repositório {origem}: {e}")))?;
    if indice.arquitetura != ARQUITETURA {
        return Err(DoDesenvolvedor::Erro(format!(
            "o repositório é de {}, e este sistema é {ARQUITETURA}",
            indice.arquitetura
        )));
    }
    Ok((
        Repositorio {
            origem,
            indice,
            versao_vista: None,
        },
        nome.clone(),
    ))
}

/// Por que o repositório de um desenvolvedor não abriu.
pub enum DoDesenvolvedor {
    /// Assinado por uma chave que este Upaon ainda não confia: o nome que o
    /// desenvolvedor deu e a chave.
    Desconhecida(String, assinatura::ChavePublica),
    Erro(String),
}

fn versao_vista() -> Option<u64> {
    versao_vista_em(VERSAO_VISTA)
}

fn versao_vista_em(arquivo: &str) -> Option<u64> {
    let bytes = arquivos::ler_arquivo(arquivo).ok()?;
    core::str::from_utf8(&bytes).ok()?.trim().parse().ok()
}

// ---- A loja (Etapa 15) ----

/// O último número de índice da loja que o `upa` aceitou.
const VERSAO_VISTA_LOJA: &str = "/sistema/upa/loja-versao";

/// A origem da loja: `loja` em `/config/upa/repositorio.toml` ou, sem ela,
/// a pasta `loja` ao lado da do sistema (`.../upaon/x86_64` vira
/// `.../upaon/loja/x86_64`): a loja fica no mesmo lugar das atualizações.
pub fn origem_da_loja() -> Origem {
    let blocos = arquivos::ler_arquivo(CONFIG)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| libupa::texto::ler(&t).ok());
    let campo = |nome: &str| {
        blocos
            .as_ref()
            .and_then(|b| b[0].texto(nome))
            .map(String::from)
    };
    let na_loja = |modelo: &str| {
        let modelo = modelo.trim_end_matches('/');
        let caminho = match modelo.strip_suffix("{arquitetura}") {
            Some(pai) => format!("{pai}loja/{{arquitetura}}"),
            None => format!("{modelo}/loja"),
        };
        caminho.replace("{arquitetura}", ARQUITETURA)
    };
    if let Some(loja) = campo("loja") {
        let loja = loja.replace("{arquitetura}", ARQUITETURA);
        return if loja.starts_with("http://") || loja.starts_with("https://") {
            Origem::Endereco(String::from(loja.trim_end_matches('/')))
        } else {
            Origem::Pasta(loja)
        };
    }
    if let Some(endereco) = campo("endereco") {
        return Origem::Endereco(na_loja(&endereco));
    }
    Origem::Pasta(na_loja(
        &campo("pasta").unwrap_or_else(|| PASTA_PADRAO.into()),
    ))
}

/// Abre a loja e confere a cadeia de assinaturas: a lista de chaves da loja
/// (`uso = "loja"`), assinada pela mesma chave raiz do sistema, e o índice,
/// assinado pela chave da loja.
pub fn abrir_loja() -> Result<Repositorio, String> {
    let origem = origem_da_loja();
    let raiz = CHAVE_RAIZ
        .and_then(assinatura::ler_chave)
        .ok_or("este upa foi compilado sem a chave raiz; não confio em nenhuma loja")?;
    let indice_texto = origem
        .ler_texto("indice.toml")
        .map_err(|e| format!("não consegui abrir a loja ({origem}): {e}"))?;
    let ler = |nome: &str| origem.ler_texto(nome);
    let indice = assinatura::conferir_loja(
        &raiz,
        &ler("chaves.toml")?,
        &ler("chaves.sig")?,
        &indice_texto,
        &ler("indice.sig")?,
    )
    .map_err(|e| format!("recusei a loja {origem}: {e}"))?;
    if indice.arquitetura != ARQUITETURA {
        return Err(format!(
            "a loja é de {}, e este sistema é {ARQUITETURA}",
            indice.arquitetura
        ));
    }
    if let Some(vista) = versao_vista_em(VERSAO_VISTA_LOJA)
        && indice.versao < vista
    {
        return Err(format!(
            "recusei o índice {} da loja: já usei o {vista}, mais novo",
            indice.versao
        ));
    }
    Ok(Repositorio {
        origem,
        indice,
        versao_vista: Some(VERSAO_VISTA_LOJA),
    })
}

impl Repositorio {
    /// Grava o número do índice usado, para recusar um mais velho depois.
    pub fn lembrar_versao(&self) {
        let Some(arquivo) = self.versao_vista else {
            return;
        };
        if versao_vista_em(arquivo).is_none_or(|v| self.indice.versao > v)
            && let Ok(a) = Arquivo::criar(arquivo)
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
        let dados = self.origem.ler(&entrada.arquivo)?;
        if dados.len() as u64 != entrada.tamanho || libupa::sha256(&dados) != entrada.sha256 {
            return Err(format!(
                "recusei {}: o arquivo foi alterado (o SHA-256 não bate com o índice assinado). Nada mudou no sistema",
                entrada.arquivo
            ));
        }
        Ok(dados)
    }
}
