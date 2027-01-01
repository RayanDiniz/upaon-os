//! Chaves e assinaturas Ed25519, numa versão simples do TUF:
//!
//! - a **chave raiz** (a pública vem gravada no `upa`) assina só a lista
//!   de chaves de publicação, `chaves.toml` (assinatura em `chaves.sig`);
//! - uma **chave de publicação** da lista assina o índice, `indice.toml`
//!   (assinatura em `indice.sig`);
//! - o índice traz o SHA-256 de cada `.upa`.
//!
//! A loja (Etapa 15) usa a mesma cadeia com uma lista de chaves própria,
//! marcada com `uso = "loja"` no começo do `chaves.toml`. Uma lista da loja
//! nunca vale para o repositório do sistema, e a do sistema nunca vale para
//! a loja: a chave da loja, que aprova os apps sozinha, não assina o
//! sistema.
//!
//! Uma assinatura é um texto:
//!
//! ```toml
//! chave = "<chave pública, 32 bytes em hexadecimal>"
//! assinatura = "<64 bytes em hexadecimal>"
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ed25519_dalek::{Signature, VerifyingKey};

use crate::indice::Indice;
use crate::texto::{self, Valor};

pub type ChavePublica = [u8; 32];

/// Lê uma chave pública em hexadecimal.
pub fn ler_chave(texto: &str) -> Option<ChavePublica> {
    crate::de_hex(texto.trim())?.try_into().ok()
}

/// Se `assinatura` (o texto do `.sig`) é de `chave` sobre `mensagem`.
pub fn confere(chave: &ChavePublica, mensagem: &[u8], assinatura: &str) -> bool {
    let Some((quem, bytes)) = ler_assinatura(assinatura) else {
        return false;
    };
    if quem != *chave {
        return false;
    }
    let Ok(publica) = VerifyingKey::from_bytes(chave) else {
        return false;
    };
    publica
        .verify_strict(mensagem, &Signature::from_bytes(&bytes))
        .is_ok()
}

/// A chave e os bytes de um `.sig`.
fn ler_assinatura(texto: &str) -> Option<(ChavePublica, [u8; 64])> {
    let blocos = texto::ler(texto).ok()?;
    let chave = ler_chave(blocos[0].texto("chave")?)?;
    let bytes: [u8; 64] = crate::de_hex(blocos[0].texto("assinatura")?)?
        .try_into()
        .ok()?;
    Some((chave, bytes))
}

/// Uma chave de publicação da lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chave {
    pub nome: String,
    pub publica: ChavePublica,
}

/// Lê o `chaves.toml`: uma lista de `[[chave]]` com `nome` e `publica`.
pub fn ler_chaves(texto: &str) -> Result<Vec<Chave>, String> {
    let blocos = texto::ler(texto)?;
    let mut chaves = Vec::new();
    for b in &blocos[1..] {
        if b.nome != "chave" || !b.lista {
            return Err(format!("seção desconhecida na lista de chaves: {}", b.nome));
        }
        chaves.push(Chave {
            nome: b.texto("nome").unwrap_or("").into(),
            publica: b
                .valor("publica")
                .and_then(Valor::texto)
                .and_then(ler_chave)
                .ok_or("chave pública inválida na lista")?,
        });
    }
    Ok(chaves)
}

/// Para que serve uma lista de chaves: o `uso` do começo do `chaves.toml`
/// (sem ele, o repositório do sistema).
pub fn uso(chaves: &str) -> Option<String> {
    texto::ler(chaves)
        .ok()
        .and_then(|b| b[0].texto("uso").map(String::from))
}

/// O texto de um `chaves.toml`.
pub fn texto_chaves(chaves: &[Chave]) -> String {
    texto_chaves_com_uso(chaves, None)
}

/// O texto de um `chaves.toml` com `uso` (como `"loja"`).
pub fn texto_chaves_com_uso(chaves: &[Chave], uso: Option<&str>) -> String {
    let mut t = String::from(
        "# Chaves de publicação do repositório. Assinado pela chave raiz em chaves.sig.\n",
    );
    if let Some(uso) = uso {
        t.push_str(&format!("uso = {}\n", texto::aspas(uso)));
    }
    for c in chaves {
        t.push_str(&format!(
            "\n[[chave]]\nnome = {}\npublica = \"{}\"\n",
            texto::aspas(&c.nome),
            crate::hex(&c.publica)
        ));
    }
    t
}

/// Por que um repositório não é confiável.
#[derive(Debug, PartialEq, Eq)]
pub enum Desconfianca {
    /// `chaves.sig` não é da chave raiz.
    ListaDeChaves,
    /// `indice.sig` não é de nenhuma chave de publicação da lista.
    Indice,
    /// `falhas.sig` não é de nenhuma chave de publicação da lista.
    Falhas,
    /// A lista de chaves é de outro uso (a da loja no lugar da do sistema,
    /// ou o contrário).
    Uso,
    /// Algum dos arquivos está malformado.
    Formato(String),
}

impl core::fmt::Display for Desconfianca {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Desconfianca::ListaDeChaves => {
                f.write_str("a lista de chaves não foi assinada pela chave raiz do Upaon")
            }
            Desconfianca::Indice => {
                f.write_str("o índice não foi assinado por uma chave de publicação confiável")
            }
            Desconfianca::Falhas => f.write_str(
                "a lista de falhas não foi assinada por uma chave de publicação confiável",
            ),
            Desconfianca::Uso => f.write_str("a lista de chaves é de outro uso (sistema ou loja)"),
            Desconfianca::Formato(e) => write!(f, "arquivo malformado: {e}"),
        }
    }
}

/// Confere a cadeia toda e devolve o índice, se for confiável. Recusa uma
/// lista de chaves da loja.
pub fn conferir_repositorio(
    raiz: &ChavePublica,
    chaves: &str,
    chaves_sig: &str,
    indice: &str,
    indice_sig: &str,
) -> Result<Indice, Desconfianca> {
    conferir_com_uso(raiz, chaves, chaves_sig, indice, indice_sig, None)
}

/// Como [`conferir_repositorio`], para a loja: a lista de chaves tem de ter
/// `uso = "loja"`.
pub fn conferir_loja(
    raiz: &ChavePublica,
    chaves: &str,
    chaves_sig: &str,
    indice: &str,
    indice_sig: &str,
) -> Result<Indice, Desconfianca> {
    conferir_com_uso(raiz, chaves, chaves_sig, indice, indice_sig, Some("loja"))
}

/// Confere a lista de falhas conhecidas (`falhas.toml`): a mesma cadeia do
/// índice do sistema (a lista de chaves sem uso, assinada pela raiz, e a
/// lista de falhas assinada por uma chave de publicação dela).
pub fn conferir_falhas(
    raiz: &ChavePublica,
    chaves: &str,
    chaves_sig: &str,
    falhas: &str,
    falhas_sig: &str,
) -> Result<crate::falhas::Falhas, Desconfianca> {
    if !confere(raiz, chaves.as_bytes(), chaves_sig) {
        return Err(Desconfianca::ListaDeChaves);
    }
    if uso(chaves).is_some() {
        return Err(Desconfianca::Uso);
    }
    let lista = ler_chaves(chaves).map_err(Desconfianca::Formato)?;
    if !lista
        .iter()
        .any(|c| confere(&c.publica, falhas.as_bytes(), falhas_sig))
    {
        return Err(Desconfianca::Falhas);
    }
    crate::falhas::Falhas::ler(falhas).map_err(Desconfianca::Formato)
}

fn conferir_com_uso(
    raiz: &ChavePublica,
    chaves: &str,
    chaves_sig: &str,
    indice: &str,
    indice_sig: &str,
    esperado: Option<&str>,
) -> Result<Indice, Desconfianca> {
    if !confere(raiz, chaves.as_bytes(), chaves_sig) {
        return Err(Desconfianca::ListaDeChaves);
    }
    if uso(chaves).as_deref() != esperado {
        return Err(Desconfianca::Uso);
    }
    let lista = ler_chaves(chaves).map_err(Desconfianca::Formato)?;
    if !lista
        .iter()
        .any(|c| confere(&c.publica, indice.as_bytes(), indice_sig))
    {
        return Err(Desconfianca::Indice);
    }
    Indice::ler(indice).map_err(Desconfianca::Formato)
}

/// Assinar, no computador. A chave secreta é a semente de 32 bytes do
/// Ed25519.
#[cfg(feature = "criar")]
pub mod criar {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    pub fn publica(semente: &[u8; 32]) -> ChavePublica {
        SigningKey::from_bytes(semente).verifying_key().to_bytes()
    }

    /// O texto do `.sig` de `mensagem`.
    pub fn assinar(semente: &[u8; 32], mensagem: &[u8]) -> String {
        let chave = SigningKey::from_bytes(semente);
        let assinatura = chave.sign(mensagem);
        format!(
            "chave = \"{}\"\nassinatura = \"{}\"\n",
            crate::hex(&chave.verifying_key().to_bytes()),
            crate::hex(&assinatura.to_bytes())
        )
    }
}

#[cfg(all(test, feature = "criar"))]
mod testes {
    use super::criar::*;
    use super::*;

    const RAIZ: [u8; 32] = [1; 32];
    const PUBLICACAO: [u8; 32] = [2; 32];

    fn repositorio() -> (String, String, String, String) {
        let chaves = texto_chaves(&[Chave {
            nome: "publicacao".into(),
            publica: publica(&PUBLICACAO),
        }]);
        let chaves_sig = assinar(&RAIZ, chaves.as_bytes());
        let indice = String::from("versao = 1\narquitetura = \"x86_64\"\n");
        let indice_sig = assinar(&PUBLICACAO, indice.as_bytes());
        (chaves, chaves_sig, indice, indice_sig)
    }

    #[test]
    fn cadeia_confiavel() {
        let (c, cs, i, is) = repositorio();
        let indice = conferir_repositorio(&publica(&RAIZ), &c, &cs, &i, &is).unwrap();
        assert_eq!(indice.versao, 1);
    }

    #[test]
    fn indice_alterado_e_recusado() {
        let (c, cs, i, is) = repositorio();
        let alterado = i.replace("versao = 1", "versao = 2");
        assert_eq!(
            conferir_repositorio(&publica(&RAIZ), &c, &cs, &alterado, &is),
            Err(Desconfianca::Indice)
        );
    }

    #[test]
    fn outra_raiz_e_recusada() {
        let (c, cs, i, is) = repositorio();
        assert_eq!(
            conferir_repositorio(&publica(&[3; 32]), &c, &cs, &i, &is),
            Err(Desconfianca::ListaDeChaves)
        );
    }

    #[test]
    fn indice_assinado_pela_raiz_nao_vale() {
        // A raiz só assina a lista de chaves.
        let (c, cs, i, _) = repositorio();
        let is = assinar(&RAIZ, i.as_bytes());
        assert_eq!(
            conferir_repositorio(&publica(&RAIZ), &c, &cs, &i, &is),
            Err(Desconfianca::Indice)
        );
    }

    #[test]
    fn a_lista_da_loja_so_vale_para_a_loja() {
        let chaves = texto_chaves_com_uso(
            &[Chave {
                nome: "loja".into(),
                publica: publica(&PUBLICACAO),
            }],
            Some("loja"),
        );
        let cs = assinar(&RAIZ, chaves.as_bytes());
        let i = String::from("versao = 1\narquitetura = \"x86_64\"\n");
        let is = assinar(&PUBLICACAO, i.as_bytes());
        let raiz = publica(&RAIZ);
        assert_eq!(uso(&chaves).as_deref(), Some("loja"));
        assert!(conferir_loja(&raiz, &chaves, &cs, &i, &is).is_ok());
        assert_eq!(
            conferir_repositorio(&raiz, &chaves, &cs, &i, &is),
            Err(Desconfianca::Uso)
        );
        let (c, cs, i, is) = repositorio();
        assert_eq!(
            conferir_loja(&raiz, &c, &cs, &i, &is),
            Err(Desconfianca::Uso)
        );
    }

    #[test]
    fn a_lista_de_falhas_confere_pela_cadeia_do_sistema() {
        let (c, cs, _, _) = repositorio();
        let raiz = publica(&RAIZ);
        let f = String::from("versao = 3\n");
        let fs = assinar(&PUBLICACAO, f.as_bytes());
        assert_eq!(conferir_falhas(&raiz, &c, &cs, &f, &fs).unwrap().versao, 3);
        let outra = assinar(&RAIZ, f.as_bytes());
        assert_eq!(
            conferir_falhas(&raiz, &c, &cs, &f, &outra),
            Err(Desconfianca::Falhas)
        );
    }
}
