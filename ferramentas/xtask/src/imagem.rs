//! Compila o núcleo e os programas e monta a imagem de boot
//! `upaon-<arq>.iso` (UEFI), com o núcleo e o initrd.
//!
//! Monta também `upaon-<arq>-monitor.iso`, igual, mas que já inicia na
//! segunda entrada do menu (o monitor do núcleo, sem o farol). Os testes
//! automáticos usam essa para os testes do núcleo e a tela de erro.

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
    crate::pacotes::empacotar_compilados(arq, &programas::pasta_compilados(arq, release))?;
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
    montar_iso(&raiz_iso, &iso)?;

    let conf = fs::read_to_string(caminhos::raiz().join("imagem/limine.conf"))
        .map_err(|e| format!("lendo imagem/limine.conf: {e}"))?;
    fs::write(
        raiz_iso.join("boot/limine/limine.conf"),
        format!("default_entry: 2\n{conf}"),
    )
    .map_err(|e| format!("gravando o limine.conf do monitor: {e}"))?;
    montar_iso(&raiz_iso, &iso_monitor(arq))?;
    Ok(iso)
}

/// A imagem que inicia direto no monitor do núcleo (gerada junto com a
/// principal por `gerar`).
pub fn iso_monitor(arq: Arq) -> PathBuf {
    caminhos::saida().join(format!("upaon-{arq}-monitor.iso"))
}

fn montar_iso(raiz_iso: &Path, iso: &Path) -> Result<(), String> {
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
            .arg(raiz_iso)
            .arg("-o")
            .arg(iso),
    )
    .map_err(|e| {
        format!("{e}\nO xorriso está instalado? (apt install xorriso / brew install xorriso)")
    })?;
    Ok(())
}

fn copiar(de: &Path, para: &Path) -> Result<(), String> {
    if let Some(pasta) = para.parent() {
        fs::create_dir_all(pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    }
    fs::copy(de, para)
        .map_err(|e| format!("copiando {} para {}: {e}", de.display(), para.display()))?;
    Ok(())
}

/// O disco de dados do `rodar`, que guarda os arquivos entre uma vez e
/// outra. É criado vazio se não existir; para começar do zero, é só apagar
/// o arquivo.
pub fn disco_de_dados(arq: Arq) -> Result<PathBuf, String> {
    let caminho = caminhos::saida().join(format!("dados-{arq}.img"));
    if !caminho.exists() {
        gravar_disco_novo(&caminho)?;
        println!("Disco de dados novo: {}", caminho.display());
    }
    Ok(caminho)
}

/// Um disco de dados vazio só para os testes, refeito a cada vez.
pub fn disco_de_teste(arq: Arq) -> Result<PathBuf, String> {
    let caminho = caminhos::saida().join(format!("dados-teste-{arq}.img"));
    gravar_disco_novo(&caminho)?;
    Ok(caminho)
}

fn gravar_disco_novo(caminho: &Path) -> Result<(), String> {
    fs::create_dir_all(caminhos::saida()).map_err(|e| format!("criando a pasta de saída: {e}"))?;
    fs::write(caminho, crate::ext2::criar(TAMANHO_DISCO_MIB)?)
        .map_err(|e| format!("gravando {}: {e}", caminho.display()))
}

/// Tamanho do disco de dados do QEMU.
const TAMANHO_DISCO_MIB: usize = 32;
