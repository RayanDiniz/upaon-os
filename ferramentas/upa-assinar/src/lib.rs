//! As chaves dos repositórios de pacotes: uma chave secreta é a semente de
//! 32 bytes do Ed25519, gravada em hexadecimal num arquivo que só o dono
//! lê. Usado pelo `upa-assinar` e pelo `cargo xtask empacotar`.

use std::fs;
use std::path::Path;

pub use libupa::assinatura::criar::{assinar, publica};

/// Uma chave secreta nova, sorteada pelo sistema do computador.
pub fn chave_nova() -> Result<[u8; 32], String> {
    let mut semente = [0u8; 32];
    getrandom::fill(&mut semente).map_err(|e| format!("não consegui sortear a chave: {e}"))?;
    Ok(semente)
}

/// Lê uma chave secreta de um arquivo.
pub fn ler_chave(caminho: &Path) -> Result<[u8; 32], String> {
    let texto =
        fs::read_to_string(caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    libupa::de_hex(texto.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| format!("{} não tem uma chave válida", caminho.display()))
}

/// Grava uma chave secreta, que só o dono do arquivo pode ler.
pub fn gravar_chave(caminho: &Path, chave: &[u8; 32]) -> Result<(), String> {
    if let Some(pasta) = caminho.parent() {
        fs::create_dir_all(pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    }
    fs::write(caminho, format!("{}\n", libupa::hex(chave)))
        .map_err(|e| format!("gravando {}: {e}", caminho.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(caminho, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("protegendo {}: {e}", caminho.display()))?;
    }
    Ok(())
}

/// Lê a chave do arquivo, ou cria uma nova se ele não existe.
pub fn ler_ou_criar(caminho: &Path) -> Result<[u8; 32], String> {
    if caminho.exists() {
        return ler_chave(caminho);
    }
    let chave = chave_nova()?;
    gravar_chave(caminho, &chave)?;
    Ok(chave)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn grava_le_e_assina() {
        let caminho =
            std::env::temp_dir().join(format!("upa-assinar-teste-{}.chave", std::process::id()));
        let _ = fs::remove_file(&caminho);
        let chave = ler_ou_criar(&caminho).unwrap();
        assert_eq!(ler_ou_criar(&caminho).unwrap(), chave);
        let sig = assinar(&chave, b"oi");
        assert!(libupa::assinatura::confere(&publica(&chave), b"oi", &sig));
        assert!(!libupa::assinatura::confere(
            &publica(&chave),
            b"tchau",
            &sig
        ));
        fs::remove_file(&caminho).unwrap();
    }
}
