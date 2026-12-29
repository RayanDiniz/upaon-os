//! Compila o núcleo, os programas e o gerenciador de boot e monta a imagem
//! de boot `upaon-<arq>.iso` (UEFI).
//!
//! A imagem tem uma partição EFI (FAT) com o gerenciador de boot do Upaon
//! (`boot/arranque`) como `EFI/BOOT/BOOTX64.EFI` (ou `BOOTAA64.EFI`), o
//! núcleo, o initrd, a configuração (`boot/arranque.toml`) e o Limine de
//! reserva (`EFI/UPAON/LIMINE.EFI`, com o `boot/limine/limine.conf`).
//!
//! Monta também `upaon-<arq>-monitor.iso`, igual, mas que já inicia no
//! monitor do núcleo (sem o farol). Os testes automáticos usam essa para
//! os testes do núcleo e a tela de erro.
//!
//! No x86_64, copia a imagem para `upaon-desktop-x86_64.iso` (Etapa 11): a
//! imagem do Desktop, para pendrive, VirtualBox e QEMU.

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
    // Sem as informações de depuração: o núcleo vai para a partição de boot
    // e para o pacote `nucleo` de cada geração.
    for perfil in ["DEV", "RELEASE"] {
        cmd.env(format!("CARGO_PROFILE_{perfil}_DEBUG"), "0");
        cmd.env(format!("CARGO_PROFILE_{perfil}_STRIP"), "debuginfo");
    }
    executar(&mut cmd)?;
    let perfil = if release { "release" } else { "debug" };
    Ok(caminhos::raiz()
        .join("target")
        .join(arq.alvo_nucleo())
        .join(perfil)
        .join("nucleo"))
}

/// Compila o gerenciador de boot e devolve o caminho do `.efi`.
pub fn compilar_arranque(arq: Arq, release: bool) -> Result<PathBuf, String> {
    let mut cmd = cargo();
    cmd.args([
        "build",
        "--package",
        "arranque",
        "--target",
        arq.alvo_uefi(),
    ]);
    if release {
        cmd.arg("--release");
    }
    cmd.env("UPAON_CHAVE_RAIZ", crate::pacotes::chave_raiz_publica()?);
    executar(&mut cmd)?;
    let perfil = if release { "release" } else { "debug" };
    Ok(caminhos::raiz()
        .join("target")
        .join(arq.alvo_uefi())
        .join(perfil)
        .join("arranque.efi"))
}

/// A configuração do gerenciador de boot (`boot/arranque.toml`). Na
/// imagem (`imagem`), o menu mostra também "Testar o Upaon" e "Instalar o
/// Upaon" (Etapa 12d); o sistema instalado recebe a versão sem isso.
fn configuracao(padrao: &str, imagem: bool) -> Vec<u8> {
    let mut texto = format!(
        "# Gerenciador de boot do Upaon (ver docs/16-gerenciador-de-boot.md).\n\
         # Segundos com o menu na tela antes de ligar a entrada padrão.\n\
         espera = 3\n\
         # upaon (o sistema), monitor (o prompt do núcleo, para testes) ou limine.\n\
         padrao = \"{padrao}\"\n"
    );
    if imagem {
        texto += "# A imagem de instalação (o pendrive ou a ISO): o menu oferece\n\
                  # testar o Upaon sem instalar ou instalar.\n\
                  imagem = true\n";
    }
    texto.into_bytes()
}

/// As entradas do Limine (o boot sem UEFI) que só a imagem tem: testar
/// ou instalar (Etapa 12d). Ficam no fim, para o `default_entry` das outras
/// não mudar.
const LIMINE_TESTAR_OU_INSTALAR: &str = "
# Etapa 12d: experimentar o Upaon sem instalar (nada no computador muda) ou
# abrir só o instalador. Só a imagem de instalação tem estas entradas.
/Testar o Upaon
    comment: Sem instalar: os arquivos ficam na memória até desligar
    protocol: limine
    path: boot():/boot/nucleo.elf
    kaslr: yes
    cmdline: modo=teste
    module_path: boot():/boot/initrd.tar

/Instalar o Upaon
    comment: Abre o instalador na tela inteira
    protocol: limine
    path: boot():/boot/nucleo.elf
    kaslr: yes
    cmdline: modo=instalar
    module_path: boot():/boot/initrd.tar
";

/// A partição EFI da imagem.
fn particao_efi(
    arq: Arq,
    arranque: &Path,
    boot: &[(String, Vec<u8>)],
    limine: &Path,
    padrao: &str,
    conf_limine: &str,
) -> Result<Vec<u8>, String> {
    let ler = |p: &Path| fs::read(p).map_err(|e| format!("lendo {}: {e}", p.display()));
    let efi = format!("EFI/BOOT/{}", arq.efi_limine());
    let mut arquivos: Vec<(&str, Vec<u8>)> = vec![
        (efi.as_str(), ler(arranque)?),
        ("EFI/UPAON/LIMINE.EFI", ler(&limine.join(arq.efi_limine()))?),
        ("boot/arranque.toml", configuracao(padrao, true)),
        (
            "boot/limine/limine.conf",
            format!("{conf_limine}{LIMINE_TESTAR_OU_INSTALAR}").into_bytes(),
        ),
    ];
    arquivos.extend(boot.iter().map(|(c, d)| (c.as_str(), d.clone())));
    let (lista, repositorio) = instalacao(arq, &arquivos)?;
    arquivos.push(("boot/instalacao.lista", lista));
    arquivos.push((
        "boot/instalacao/arranque.toml",
        configuracao("upaon", false),
    ));
    arquivos.push((
        "boot/instalacao/limine.conf",
        conf_limine.as_bytes().to_vec(),
    ));
    arquivos.push(("boot/instalacao/repositorio.tar", repositorio));
    let efi = crate::fat::criar(&arquivos)?;
    // O catálogo El Torito guarda o tamanho da partição em setores de 512
    // bytes, num número de 16 bits. Passou disso, o firmware do VirtualBox
    // (e o de muitos PCs) não acha a partição no CD.
    if efi.len() > MAXIMO_EL_TORITO {
        return Err(format!(
            "a partição de boot ficou com {} KiB; o CD só aceita até {} KiB",
            efi.len() / 1024,
            MAXIMO_EL_TORITO / 1024
        ));
    }
    Ok(efi)
}

/// O maior tamanho da partição de boot que o catálogo El Torito descreve:
/// 65535 setores de 512 bytes.
pub const MAXIMO_EL_TORITO: usize = 65535 * 512;

/// O que o instalador grava no disco (Etapa 11). O gerenciador de boot
/// monta o `tar` na memória (ver `boot/arranque/src/instalacao.rs`), para a
/// partição de boot não guardar duas cópias do núcleo e do initrd. Devolve
/// a lista (`esp/<caminho> <caminho na partição>`, com todos os arquivos da
/// partição e o boot normal como padrão) e o `tar` com `repositorio/`, o
/// repositório local de pacotes que o `farol` do sistema instalado usa no
/// primeiro boot.
fn instalacao(arq: Arq, esp: &[(&str, Vec<u8>)]) -> Result<(Vec<u8>, Vec<u8>), String> {
    use crate::tar::Entrada;
    let mut lista = String::new();
    for (caminho, _) in esp {
        // O sistema instalado não tem as entradas de testar e instalar.
        let origem = match *caminho {
            "boot/arranque.toml" => "boot/instalacao/arranque.toml",
            "boot/limine/limine.conf" => "boot/instalacao/limine.conf",
            _ => caminho,
        };
        lista.push_str(&format!("esp/{caminho} {origem}\n"));
    }
    let mut entradas = Vec::new();
    let pasta = caminhos::saida().join("pacotes").join(arq.to_string());
    let mut nomes: Vec<_> = fs::read_dir(&pasta)
        .map_err(|e| format!("lendo {}: {e}", pasta.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    nomes.sort();
    for nome in nomes {
        let dados = fs::read(pasta.join(&nome)).map_err(|e| format!("lendo {nome}: {e}"))?;
        entradas.push(Entrada::Arquivo(
            format!("repositorio/{arq}/{nome}"),
            dados,
            0o644,
        ));
    }
    Ok((lista.into_bytes(), crate::tar::montar(&entradas)?))
}

/// Compila tudo e gera a imagem. Devolve o caminho da `upaon-<arq>.iso`.
pub fn gerar(arq: Arq, release: bool) -> Result<PathBuf, String> {
    compilar_nucleo(arq, release)?;
    let arranque = compilar_arranque(arq, release)?;
    programas::gerar_initrd(arq, release)?;
    let compilados = programas::pasta_compilados(arq, release);
    crate::pacotes::empacotar_compilados(arq, &compilados)?;
    let boot = crate::pacotes::arquivos_de_boot(arq, &compilados)?;
    let limine = limine::preparar()?;

    let saida = caminhos::saida();
    let raiz_iso = saida.join(format!("raiz-iso-{arq}"));
    if raiz_iso.exists() {
        fs::remove_dir_all(&raiz_iso)
            .map_err(|e| format!("limpando {}: {e}", raiz_iso.display()))?;
    }
    let conf = fs::read_to_string(caminhos::raiz().join("imagem/limine.conf"))
        .map_err(|e| format!("lendo imagem/limine.conf: {e}"))?;
    copiar(
        &limine.join("LICENSE"),
        &raiz_iso.join("boot/limine/LICENSE-limine"),
    )?;

    // No x86_64, a imagem também liga em computadores sem UEFI (e no
    // VirtualBox com o EFI desmarcado): o BIOS liga o Limine, que lê o
    // núcleo e o initrd do próprio CD (ISO 9660). Pelo BIOS não há a
    // conferência da assinatura nem as gerações do disco.
    let bios = arq == Arq::X86_64;
    if bios {
        for nome in ["limine-bios-cd.bin", "limine-bios.sys"] {
            copiar(&limine.join(nome), &raiz_iso.join("boot/limine").join(nome))?;
        }
        for (caminho, dados) in &boot {
            if caminho == "boot/nucleo.elf" || caminho == "boot/initrd.tar" {
                fs::write(raiz_iso.join(caminho), dados)
                    .map_err(|e| format!("gravando {caminho}: {e}"))?;
            }
        }
    }
    let gravar_efi = |padrao: &str, conf_limine: &str| -> Result<(), String> {
        let efi = particao_efi(arq, &arranque, &boot, &limine, padrao, conf_limine)?;
        if bios {
            fs::write(
                raiz_iso.join("boot/limine/limine.conf"),
                format!("{conf_limine}{LIMINE_TESTAR_OU_INSTALAR}"),
            )
            .map_err(|e| format!("gravando o limine.conf: {e}"))?;
        }
        fs::write(raiz_iso.join("boot/efi.img"), efi)
            .map_err(|e| format!("gravando a partição EFI: {e}"))
    };
    gravar_efi("upaon", &conf)?;
    let iso = saida.join(format!("upaon-{arq}.iso"));
    montar_iso(&raiz_iso, &iso, bios)?;

    gravar_efi("monitor", &format!("default_entry: 2\n{conf}"))?;
    montar_iso(&raiz_iso, &iso_monitor(arq), bios)?;
    // Etapa 11: no x86_64, a mesma imagem é a do Desktop, para pendrive,
    // VirtualBox e QEMU.
    if arq == Arq::X86_64 {
        let desktop = saida.join(nome_publicado(arq));
        fs::copy(&iso, &desktop)
            .map_err(|e| format!("copiando para {}: {e}", desktop.display()))?;
    }
    Ok(iso)
}

/// O nome da imagem na página de baixar: a do Desktop no x86_64 e a de
/// teste no QEMU no aarch64 (até a edição Móvel, Etapa 13).
pub fn nome_publicado(arq: Arq) -> String {
    match arq {
        Arq::X86_64 => "upaon-desktop-x86_64.iso".into(),
        Arq::Aarch64 => format!("upaon-qemu-{arq}.iso"),
    }
}

/// A imagem que inicia direto no monitor do núcleo (gerada junto com a
/// principal por `gerar`).
pub fn iso_monitor(arq: Arq) -> PathBuf {
    caminhos::saida().join(format!("upaon-{arq}-monitor.iso"))
}

fn montar_iso(raiz_iso: &Path, iso: &Path, bios: bool) -> Result<(), String> {
    let mut cmd = Command::new("xorriso");
    cmd.args(["-as", "mkisofs", "-quiet", "-R", "-r", "-J"]);
    if bios {
        cmd.args(["-b", "boot/limine/limine-bios-cd.bin", "-no-emul-boot"])
            .args(["-boot-load-size", "4", "-boot-info-table"]);
    }
    // Sem o mapa de partição da Apple (-hfsplus e -apm-block-size): com
    // ele, o UEFI do VirtualBox 7.2 não acha o CD ("Not Found").
    executar(
        cmd.args(["--efi-boot", "boot/efi.img"])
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
const TAMANHO_DISCO_MIB: usize = 64;
