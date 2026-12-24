//! Baixa e confere os binários do Limine.
//!
//! A versão e o hash ficam fixos aqui. Para atualizar o Limine, troque os
//! dois, rode `cargo xtask testar` e confira que o Upaon ainda liga.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::caminhos;
use crate::comandos::executar;

const VERSAO: &str = "12.12.0";
const SHA256: &str = "c79f417dbda8f431c6907f1306da83205fe4200130d7d5011786d290e860ff40";

fn url() -> String {
    format!(
        "https://github.com/limine-bootloader/limine/releases/download/v{VERSAO}/limine-binary.tar.gz"
    )
}

/// Garante os binários do Limine em `target/upaon/` e devolve a pasta deles.
pub fn preparar() -> Result<PathBuf, String> {
    let base = caminhos::saida().join(format!("limine-{VERSAO}"));
    let pasta = base.join("limine-binary");
    if pasta.join("BOOTX64.EFI").exists() {
        return Ok(pasta);
    }

    fs::create_dir_all(&base).map_err(|e| format!("criando {}: {e}", base.display()))?;
    let pacote = base.join("limine-binary.tar.gz");
    println!("Baixando o Limine {VERSAO}...");
    executar(
        Command::new("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--output",
            ])
            .arg(&pacote)
            .arg(url()),
    )
    .map_err(|e| format!("{e}\nO curl está instalado e há internet?"))?;

    let dados = fs::read(&pacote).map_err(|e| format!("lendo {}: {e}", pacote.display()))?;
    let hash = hex(&Sha256::digest(&dados));
    if hash != SHA256 {
        let _ = fs::remove_file(&pacote);
        return Err(format!(
            "o hash do Limine baixado não confere.\n  esperado: {SHA256}\n  recebido: {hash}"
        ));
    }

    extrair(&dados, &base)?;
    let _ = fs::remove_file(&pacote);
    if !pasta.join("BOOTX64.EFI").exists() {
        return Err("o pacote do Limine não tem BOOTX64.EFI".into());
    }
    Ok(pasta)
}

fn extrair(dados: &[u8], destino: &Path) -> Result<(), String> {
    let gz = flate2::read::GzDecoder::new(dados);
    let mut arquivo = tar::Archive::new(gz);
    // `unpack` recusa caminhos que saem da pasta de destino.
    arquivo
        .unpack(destino)
        .map_err(|e| format!("extraindo o Limine: {e}"))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn hex_de_bytes() {
        assert_eq!(hex(&[0x00, 0x0f, 0xab, 0xff]), "000fabff");
    }

    #[test]
    fn sha256_conhecido() {
        // SHA-256 de "abc", do padrão FIPS 180-2.
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn hash_fixo_tem_formato_valido() {
        assert_eq!(SHA256.len(), 64);
        assert!(SHA256.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
