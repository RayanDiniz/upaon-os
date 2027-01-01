//! `upaon-sdk emular`: liga o Upaon no QEMU, com o app instalado, como o
//! emulador do Android (Etapa 15).
//!
//! O SDK traz, para cada arquitetura, a imagem do Upaon e o repositório dos
//! pacotes do sistema (`imagens/<arq>/upaon.iso` e `repositorio.img`). O
//! emulador junta mais dois discos, na pasta `target/upaon/emulador/` do
//! app:
//!
//! - `dados.img`, o disco de dados (`upaon-dados`), criado na primeira vez
//!   com o modo desenvolvedor ligado e a chave do desenvolvedor confiável;
//!   no celular, também com a Edição Móvel (`/config/edicao.toml`). Ele
//!   continua entre uma vez e outra; `--novo` começa do zero;
//! - `desenvolvedor.img`, refeito a cada vez com o repositório do app
//!   (`upaon-dev`). No boot, o `farol` pede ao `upa` para instalar os apps
//!   dele, e o app aparece no Início (ou na tela inicial do celular).
//!
//! Na primeira vez, o Upaon instala o sistema do repositório. A conta é a
//! da imagem de desenvolvimento: usuário `upaon`, senha `upaon`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::sdk::{self, App, Arq, Chave, Sdk};

/// Que aparelho o emulador imita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edicao {
    Desktop,
    Movel,
}

impl Edicao {
    pub fn de_nome(nome: &str) -> Option<Edicao> {
        match nome {
            "desktop" | "pc" => Some(Edicao::Desktop),
            "movel" | "móvel" | "celular" => Some(Edicao::Movel),
            _ => None,
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Edicao::Desktop => "desktop",
            Edicao::Movel => "movel",
        }
    }
}

/// O nome do volume do disco do desenvolvedor (o `farol` monta em
/// `/desenvolvedor`).
pub const ROTULO_DESENVOLVEDOR: &str = "upaon-dev";
const ROTULO_DADOS: &str = "upaon-dados";
const TAMANHO_DADOS_MIB: usize = 64;

/// As opções do `emular`.
pub struct Opcoes {
    pub edicao: Edicao,
    pub arq: Arq,
    pub novo: bool,
    /// Sem janela, com a serial num arquivo (para testes).
    pub serial: Option<PathBuf>,
    pub porta: u16,
}

/// Empacota o app e liga o emulador. Volta quando o QEMU fecha.
pub fn emular(sdk: &Sdk, app: &Path, o: &Opcoes) -> Result<(), String> {
    let dados = App::da_pasta(app)?;
    let imagens = sdk.raiz.join("imagens").join(o.arq.nome());
    let iso = imagens.join("upaon.iso");
    let repositorio = imagens.join("repositorio.img");
    for arquivo in [&iso, &repositorio] {
        if !arquivo.exists() {
            return Err(format!(
                "falta {} (este SDK veio sem as imagens do emulador)",
                arquivo.display()
            ));
        }
    }
    sdk::empacotar(sdk, app, o.arq)?;
    let chave = Chave::do_desenvolvedor()?;
    let pasta = app
        .join("target")
        .join("upaon")
        .join("emulador")
        .join(format!("{}-{}", o.edicao.nome(), o.arq.nome()));
    fs::create_dir_all(&pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    let disco_dados = pasta.join("dados.img");
    if o.novo || !disco_dados.exists() {
        let disco = disco_de_dados(&chave, o.edicao)?;
        fs::write(&disco_dados, disco)
            .map_err(|e| format!("gravando {}: {e}", disco_dados.display()))?;
        println!("Disco de dados novo: {}", disco_dados.display());
    }
    let disco_dev = pasta.join("desenvolvedor.img");
    let arquivos = arquivos_do_repositorio(&sdk::pasta_do_repositorio(app, o.arq), o.arq)?;
    fs::write(&disco_dev, disco_do_desenvolvedor(&arquivos)?)
        .map_err(|e| format!("gravando {}: {e}", disco_dev.display()))?;
    let (codigo, vars_original) = achar_firmware(o.arq)?;
    let vars = pasta.join("uefi-vars.fd");
    if o.novo || !vars.exists() {
        fs::copy(&vars_original, &vars)
            .map_err(|e| format!("copiando {}: {e}", vars_original.display()))?;
    }
    let mut cmd = comando_qemu(
        o,
        &iso,
        &repositorio,
        &disco_dados,
        &disco_dev,
        &codigo,
        &vars,
    );
    println!(
        "Ligando o Upaon {} ({}) com o app {} {}...",
        o.edicao.nome(),
        o.arq.nome(),
        dados.nome,
        dados.versao
    );
    let estado = cmd.status().map_err(|e| {
        format!(
            "não consegui rodar o {} ({e}). Instale o QEMU: {}",
            qemu(o.arq),
            dica_instalacao(o.arq)
        )
    })?;
    if !estado.success() {
        return Err(format!("o QEMU terminou com {estado}"));
    }
    Ok(())
}

/// O disco de dados novo: o modo desenvolvedor ligado com a chave do
/// desenvolvedor e, no celular, a Edição Móvel.
pub fn disco_de_dados(chave: &Chave, edicao: Edicao) -> Result<Vec<u8>, String> {
    let mut arquivos = vec![(
        "config/desenvolvedor.toml".to_string(),
        config_do_desenvolvedor(&chave.nome, &chave.publica_hex()).into_bytes(),
    )];
    if edicao == Edicao::Movel {
        arquivos.push((
            "config/edicao.toml".to_string(),
            b"# O emulador do SDK: a Edicao Movel.\nedicao = movel\n".to_vec(),
        ));
    }
    upaon_ext2::criar_com(TAMANHO_DADOS_MIB, ROTULO_DADOS, &arquivos)
}

/// O `/config/desenvolvedor.toml` do emulador.
pub fn config_do_desenvolvedor(nome: &str, publica: &str) -> String {
    format!(
        "# O modo desenvolvedor, ligado pelo emulador do SDK.\nligado = true\n\n[[chave]]\nnome = {}\npublica = \"{publica}\"\n",
        libupa::texto::aspas(nome)
    )
}

/// Os arquivos do repositório do desenvolvedor, em `<arq>/` no disco.
pub fn arquivos_do_repositorio(pasta: &Path, arq: Arq) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut arquivos = Vec::new();
    let lidos = fs::read_dir(pasta).map_err(|e| format!("lendo {}: {e}", pasta.display()))?;
    for entrada in lidos.filter_map(Result::ok) {
        let caminho = entrada.path();
        if !caminho.is_file() {
            continue;
        }
        let nome = entrada
            .file_name()
            .into_string()
            .map_err(|_| format!("nome estranho em {}", pasta.display()))?;
        let conteudo =
            fs::read(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
        arquivos.push((format!("{}/{nome}", arq.nome()), conteudo));
    }
    arquivos.sort();
    Ok(arquivos)
}

/// O disco do desenvolvedor, do tamanho que os arquivos pedem.
pub fn disco_do_desenvolvedor(arquivos: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let total: usize = arquivos.iter().map(|(_, d)| d.len()).sum();
    let mib = (total * 2 / (1024 * 1024) + 4).clamp(4, 128);
    upaon_ext2::criar_com(mib, ROTULO_DESENVOLVEDOR, arquivos)
}

fn qemu(arq: Arq) -> &'static str {
    match arq {
        Arq::Aarch64 => "qemu-system-aarch64",
        Arq::X86_64 => "qemu-system-x86_64",
    }
}

fn dica_instalacao(arq: Arq) -> &'static str {
    match arq {
        Arq::Aarch64 => {
            "Debian/Ubuntu: apt install qemu-system-arm qemu-efi-aarch64 · Fedora: dnf install qemu-system-aarch64 edk2-aarch64 · macOS: brew install qemu · Windows: o instalador do qemu.org"
        }
        Arq::X86_64 => {
            "Debian/Ubuntu: apt install qemu-system-x86 ovmf · Fedora: dnf install qemu-system-x86 edk2-ovmf · macOS: brew install qemu · Windows: o instalador do qemu.org"
        }
    }
}

/// O firmware UEFI do QEMU: o das variáveis `UPAON_UEFI_CODE_<ARQ>` e
/// `UPAON_UEFI_VARS_<ARQ>`, ou um dos lugares conhecidos.
fn achar_firmware(arq: Arq) -> Result<(PathBuf, PathBuf), String> {
    let sufixo = arq.nome().to_uppercase();
    if let (Some(codigo), Some(vars)) = (
        std::env::var_os(format!("UPAON_UEFI_CODE_{sufixo}")),
        std::env::var_os(format!("UPAON_UEFI_VARS_{sufixo}")),
    ) {
        return Ok((codigo.into(), vars.into()));
    }
    let conhecidos: &[(&str, &str)] = match arq {
        Arq::Aarch64 => &[
            (
                "/usr/share/AAVMF/AAVMF_CODE.fd",
                "/usr/share/AAVMF/AAVMF_VARS.fd",
            ),
            (
                "/usr/share/edk2/aarch64/QEMU_EFI-pflash.raw",
                "/usr/share/edk2/aarch64/vars-template-pflash.raw",
            ),
            (
                "/usr/share/edk2/aarch64/QEMU_CODE.fd",
                "/usr/share/edk2/aarch64/QEMU_VARS.fd",
            ),
            (
                "/opt/homebrew/share/qemu/edk2-aarch64-code.fd",
                "/opt/homebrew/share/qemu/edk2-arm-vars.fd",
            ),
            (
                "/usr/local/share/qemu/edk2-aarch64-code.fd",
                "/usr/local/share/qemu/edk2-arm-vars.fd",
            ),
            (
                "C:\\Program Files\\qemu\\share\\edk2-aarch64-code.fd",
                "C:\\Program Files\\qemu\\share\\edk2-arm-vars.fd",
            ),
        ],
        Arq::X86_64 => &[
            (
                "/usr/share/OVMF/OVMF_CODE_4M.fd",
                "/usr/share/OVMF/OVMF_VARS_4M.fd",
            ),
            (
                "/usr/share/OVMF/OVMF_CODE.fd",
                "/usr/share/OVMF/OVMF_VARS.fd",
            ),
            (
                "/usr/share/edk2/ovmf/OVMF_CODE.fd",
                "/usr/share/edk2/ovmf/OVMF_VARS.fd",
            ),
            (
                "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
                "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
            ),
            (
                "/opt/homebrew/share/qemu/edk2-x86_64-code.fd",
                "/opt/homebrew/share/qemu/edk2-i386-vars.fd",
            ),
            (
                "/usr/local/share/qemu/edk2-x86_64-code.fd",
                "/usr/local/share/qemu/edk2-i386-vars.fd",
            ),
            (
                "C:\\Program Files\\qemu\\share\\edk2-x86_64-code.fd",
                "C:\\Program Files\\qemu\\share\\edk2-i386-vars.fd",
            ),
        ],
    };
    conhecidos
        .iter()
        .map(|(c, v)| (PathBuf::from(c), PathBuf::from(v)))
        .find(|(c, v)| c.exists() && v.exists())
        .ok_or_else(|| {
            format!(
                "não achei o firmware UEFI do QEMU para {}. Instale: {}. Ou indique os arquivos em UPAON_UEFI_CODE_{sufixo} e UPAON_UEFI_VARS_{sufixo}.",
                arq.nome(),
                dica_instalacao(arq)
            )
        })
}

/// O comando do QEMU: a máquina, o firmware, os quatro discos, a rede (com
/// a porta do `ponte` só em 127.0.0.1), a tela, o teclado e o toque virtio.
fn comando_qemu(
    o: &Opcoes,
    iso: &Path,
    repositorio: &Path,
    dados: &Path,
    dev: &Path,
    codigo: &Path,
    vars: &Path,
) -> Command {
    let mut cmd = Command::new(qemu(o.arq));
    match o.arq {
        Arq::Aarch64 => cmd.args([
            "-machine",
            "virt,gic-version=2,acpi=off",
            "-cpu",
            "cortex-a76",
            "-m",
            "512M",
        ]),
        Arq::X86_64 => cmd.args([
            "-machine",
            "q35",
            "-cpu",
            "qemu64,+smep,+smap",
            "-m",
            "512M",
            "-smp",
            "2",
            "-vga",
            "none",
        ]),
    };
    cmd.arg("-drive")
        .arg(format!(
            "if=pflash,format=raw,readonly=on,file={}",
            codigo.display()
        ))
        .arg("-drive")
        .arg(format!("if=pflash,format=raw,file={}", vars.display()));
    match o.arq {
        Arq::Aarch64 => {
            cmd.arg("-drive")
                .arg(format!(
                    "if=none,id=boot,format=raw,readonly=on,file={}",
                    iso.display()
                ))
                .args(["-device", "virtio-blk-pci,drive=boot"]);
        }
        Arq::X86_64 => {
            cmd.arg("-cdrom").arg(iso);
        }
    }
    for (id, arquivo, so_leitura) in [
        ("dados", dados, false),
        ("pacotes", repositorio, true),
        ("dev", dev, true),
    ] {
        cmd.arg("-drive")
            .arg(format!(
                "if=none,id={id},format=raw{},file={}",
                if so_leitura { ",readonly=on" } else { "" },
                arquivo.display()
            ))
            .args(["-device", &format!("virtio-blk-pci,drive={id}")]);
    }
    cmd.args(["-nic", "none", "-netdev"])
        .arg(format!(
            "user,id=rede,hostfwd=tcp:127.0.0.1:{}-:5555",
            o.porta
        ))
        .args(["-device", "virtio-net-pci,netdev=rede,romfile="])
        .args(["-device", "virtio-rng-pci"])
        .args([
            "-device",
            match o.edicao {
                Edicao::Movel => "virtio-gpu-pci,xres=720,yres=1440",
                Edicao::Desktop => "virtio-gpu-pci,xres=1280,yres=800",
            },
        ])
        .args(["-device", "virtio-keyboard-pci"])
        .args([
            "-device",
            match o.edicao {
                Edicao::Movel => "virtio-multitouch-pci",
                Edicao::Desktop => "virtio-tablet-pci",
            },
        ]);
    match &o.serial {
        Some(arquivo) => {
            cmd.args(["-display", "none", "-serial"])
                .arg(format!("file:{}", arquivo.display()));
        }
        None => {
            cmd.args(["-serial", "stdio"]);
        }
    }
    cmd
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_disco_de_dados_liga_o_modo_desenvolvedor() {
        let chave = Chave {
            nome: "maria".into(),
            semente: [3; 32],
            caminho: PathBuf::new(),
        };
        let disco = disco_de_dados(&chave, Edicao::Movel).unwrap();
        assert_eq!(disco.len(), TAMANHO_DADOS_MIB * 1024 * 1024);
        let config = config_do_desenvolvedor("maria", &chave.publica_hex());
        assert!(config.contains("ligado = true") && config.contains(&chave.publica_hex()));
        assert_eq!(Edicao::de_nome("celular"), Some(Edicao::Movel));
        assert!(ROTULO_DESENVOLVEDOR.len() <= 16);
    }
}
