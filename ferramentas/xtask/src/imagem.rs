//! Compila o núcleo e os programas e monta a imagem de boot
//! `upaon-<arq>.iso` (UEFI), com o núcleo e o initrd.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::arq::Arq;
use crate::comandos::{cargo, executar};
use crate::{caminhos, limine, programas};

/// Compila o núcleo e devolve o caminho do ELF gerado.
pub fn compilar_nucleo(arq: Arq, release: bool) -> Result<PathBuf, String> {
    let mut cmd = cargo();
    cmd.args([
        "build",
        "--package",
        "nucleo",
        "--target",
        arq.alvo_nucleo(),
    ]);
    if release {
        cmd.arg("--release");
    }
    executar(&mut cmd)?;
    let perfil = if release { "release" } else { "debug" };
    Ok(caminhos::raiz()
        .join("target")
        .join(arq.alvo_nucleo())
        .join(perfil)
        .join("nucleo"))
}

/// Compila tudo e gera a imagem. Devolve o caminho da `upaon-<arq>.iso`.
pub fn gerar(arq: Arq, release: bool) -> Result<PathBuf, String> {
    let nucleo = compilar_nucleo(arq, release)?;
    let initrd = programas::gerar_initrd(arq, release)?;
    let limine = limine::preparar()?;

    let saida = caminhos::saida();
    let raiz_iso = saida.join(format!("raiz-iso-{arq}"));
    if raiz_iso.exists() {
        fs::remove_dir_all(&raiz_iso)
            .map_err(|e| format!("limpando {}: {e}", raiz_iso.display()))?;
    }

    copiar(&nucleo, &raiz_iso.join("boot/nucleo.elf"))?;
    copiar(&initrd, &raiz_iso.join("boot/initrd.tar"))?;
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
        &limine.join(arq.efi_limine()),
        &raiz_iso.join("EFI/BOOT").join(arq.efi_limine()),
    )?;

    let iso = saida.join(format!("upaon-{arq}.iso"));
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
