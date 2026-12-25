//! A conferência do núcleo e do initrd: a chave raiz (gravada neste
//! programa na compilação, a mesma do `upa`) assina a lista de chaves de
//! publicação (`chaves.toml`), e uma delas assina a mensagem
//!
//! ```text
//! upaon-nucleo
//! <SHA-256 do núcleo>
//! <SHA-256 do initrd>
//! ```
//!
//! em `nucleo.sig`. O pacote `nucleo` traz os três arquivos ao lado do
//! núcleo; a imagem de boot também.

use alloc::format;
use alloc::string::String;

use libupa::assinatura;

/// A chave raiz pública, gravada pelo `cargo xtask` na compilação.
const CHAVE_RAIZ: Option<&str> = option_env!("UPAON_CHAVE_RAIZ");

/// A mensagem assinada para um núcleo e um initrd.
pub fn mensagem(nucleo: &[u8], initrd: &[u8]) -> String {
    format!(
        "upaon-nucleo\n{}\n{}\n",
        libupa::sha256(nucleo),
        libupa::sha256(initrd)
    )
}

pub fn conferir(
    nucleo: &[u8],
    initrd: &[u8],
    assinatura_nucleo: &str,
    chaves: &str,
    assinatura_chaves: &str,
) -> Result<(), String> {
    let raiz = CHAVE_RAIZ
        .and_then(assinatura::ler_chave)
        .ok_or("este gerenciador de boot foi compilado sem a chave raiz")?;
    if !assinatura::confere(&raiz, chaves.as_bytes(), assinatura_chaves) {
        return Err("a lista de chaves não é da chave raiz".into());
    }
    let lista = assinatura::ler_chaves(chaves).map_err(|e| format!("chaves.toml: {e}"))?;
    let texto = mensagem(nucleo, initrd);
    if lista
        .iter()
        .any(|c| assinatura::confere(&c.publica, texto.as_bytes(), assinatura_nucleo))
    {
        Ok(())
    } else {
        Err("a assinatura do núcleo não confere".into())
    }
}
