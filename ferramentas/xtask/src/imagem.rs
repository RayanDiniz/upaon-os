//! Compila o núcleo e monta a imagem de boot `upaon.iso` (UEFI).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::comandos::executar;
use crate::{caminhos, limine};

pub const ALVO_NUCLEO: &str = "x86_64-unknown-none";

/// Compila o núcleo e devolve o caminho do ELF gerado.
pub fn compilar_nucleo(release: bool) -> Result<PathBuf, String> {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(caminhos::raiz()).args([
        "build",
        "--package",
        "nucleo",
        "--target",
        ALVO_NUCLEO,
    ]);
    if release {
        cmd.arg("--release");
    }
    executar(&mut cmd)?;
    let perfil = if release { "release" } else { "debug" };
    Ok(caminhos::raiz()
        .join("target")
        .join(ALVO_NUCLEO)
        .join(perfil)
        .join("nucleo"))
}

/// Compila tudo e gera a imagem. Devolve o caminho da `upaon.iso`.
pub fn gerar(release: bool) -> Result<PathBuf, String> {
    let nucleo = compilar_nucleo(release)?;
    let limine = limine::preparar()?;

    let saida = caminhos::saida();
    let raiz_iso = saida.join("raiz-iso");
    if raiz_iso.exists() {
        fs::remove_dir_all(&raiz_iso)
            .map_err(|e| format!("limpando {}: {e}", raiz_iso.display()))?;
    }

    copiar(&nucleo, &raiz_iso.join("boot/nucleo.elf"))?;
    copiar(
        &caminhos::raiz().join("imagem/limine.conf"),
        &raiz_iso.join("boot/limine/limine.conf"),
    )?;
    copiar(
        &limine.join("limine-uefi-cd.bin"),
        &raiz_iso.join("boot/limine/limine-uefi-cd.bin"),
    )?;
    copiar(
        &limine.join("LICENSE"),
        &raiz_iso.join("boot/limine/LICENSE-limine"),
    )?;
    copiar(
        &limine.join("BOOTX64.EFI"),
        &raiz_iso.join("EFI/BOOT/BOOTX64.EFI"),
    )?;

    let iso = saida.join("upaon.iso");
    executar(
        Command::new("xorriso")
            .args(["-as", "mkisofs", "-quiet", "-R", "-r", "-J", "-hfsplus"])
            .args(["-apm-block-size", "2048"])
            .args(["--efi-boot", "boot/limine/limine-uefi-cd.bin"])
            .args([
                "-efi-boot-part",
                "--efi-boot-image",
                "--protective-msdos-label",
            ])
            .arg(&raiz_iso)
            .arg("-o")
            .arg(&iso),
    )
    .map_err(|e| {
        format!("{e}\nO xorriso está instalado? (apt install xorriso / brew install xorriso)")
    })?;
    Ok(iso)
}

fn copiar(de: &Path, para: &Path) -> Result<(), String> {
    if let Some(pasta) = para.parent() {
        fs::create_dir_all(pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    }
    fs::copy(de, para)
        .map_err(|e| format!("copiando {} para {}: {e}", de.display(), para.display()))?;
    Ok(())
}
