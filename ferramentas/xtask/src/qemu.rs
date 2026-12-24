//! Roda o Upaon no QEMU, com firmware UEFI (OVMF).

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::caminhos;
use crate::comandos::executar;

/// Frase que o núcleo escreve na serial quando termina de iniciar.
pub const SINAL_INICIADO: &str = "Upaon iniciado";
/// Pânico do núcleo ("PANICO") ou do Limine ("PANIC").
pub const SINAL_PANICO: &str = "PANIC";
const TEMPO_LIMITE: Duration = Duration::from_secs(90);

/// Pares (código, variáveis) do OVMF nas instalações mais comuns.
const OVMF_CONHECIDOS: &[(&str, &str)] = &[
    // Debian e Ubuntu
    (
        "/usr/share/OVMF/OVMF_CODE_4M.fd",
        "/usr/share/OVMF/OVMF_VARS_4M.fd",
    ),
    (
        "/usr/share/OVMF/OVMF_CODE.fd",
        "/usr/share/OVMF/OVMF_VARS.fd",
    ),
    // Fedora
    (
        "/usr/share/edk2/ovmf/OVMF_CODE.fd",
        "/usr/share/edk2/ovmf/OVMF_VARS.fd",
    ),
    // Arch
    (
        "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
        "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
    ),
    // macOS com Homebrew
    (
        "/opt/homebrew/share/qemu/edk2-x86_64-code.fd",
        "/opt/homebrew/share/qemu/edk2-i386-vars.fd",
    ),
    (
        "/usr/local/share/qemu/edk2-x86_64-code.fd",
        "/usr/local/share/qemu/edk2-i386-vars.fd",
    ),
];

/// Acha o OVMF. Dá para escolher com UPAON_OVMF_CODE e UPAON_OVMF_VARS.
fn achar_ovmf() -> Result<(PathBuf, PathBuf), String> {
    if let (Ok(codigo), Ok(vars)) = (
        std::env::var("UPAON_OVMF_CODE"),
        std::env::var("UPAON_OVMF_VARS"),
    ) {
        return Ok((codigo.into(), vars.into()));
    }
    OVMF_CONHECIDOS
        .iter()
        .map(|(c, v)| (PathBuf::from(c), PathBuf::from(v)))
        .find(|(c, v)| c.exists() && v.exists())
        .ok_or_else(|| {
            "não achei o firmware UEFI (OVMF). Instale o pacote ovmf (Debian/Ubuntu), \
             edk2-ovmf (Fedora/Arch) ou qemu (Homebrew), ou indique os arquivos em \
             UPAON_OVMF_CODE e UPAON_OVMF_VARS."
                .to_string()
        })
}

/// Monta o comando do QEMU. As variáveis do UEFI são copiadas, porque o
/// firmware escreve nelas.
fn comando(iso: &Path) -> Result<Command, String> {
    let (codigo, vars_original) = achar_ovmf()?;
    let vars = caminhos::saida().join("ovmf-vars.fd");
    fs::copy(&vars_original, &vars)
        .map_err(|e| format!("copiando {}: {e}", vars_original.display()))?;

    let mut cmd = Command::new("qemu-system-x86_64");
    cmd.args(["-machine", "q35", "-m", "256M", "-no-reboot"])
        .arg("-drive")
        .arg(format!(
            "if=pflash,format=raw,readonly=on,file={}",
            codigo.display()
        ))
        .arg("-drive")
        .arg(format!("if=pflash,format=raw,file={}", vars.display()))
        .arg("-cdrom")
        .arg(iso);
    Ok(cmd)
}

/// Abre o Upaon no QEMU com janela. A serial aparece neste terminal.
pub fn rodar(iso: &Path) -> Result<(), String> {
    let mut cmd = comando(iso)?;
    cmd.args(["-serial", "stdio"]);
    executar(&mut cmd).map_err(|e| {
        format!("{e}\nO QEMU está instalado? (apt install qemu-system-x86 / brew install qemu)")
    })
}

/// Liga o Upaon sem janela e espera a frase de início na serial.
pub fn testar_boot(iso: &Path) -> Result<(), String> {
    let mut cmd = comando(iso)?;
    cmd.args(["-display", "none", "-monitor", "none", "-serial", "stdio"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    let mut qemu = cmd
        .spawn()
        .map_err(|e| format!("não consegui abrir o QEMU: {e}\nO QEMU está instalado?"))?;

    let saida = qemu.stdout.take().expect("stdout do QEMU");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for linha in BufReader::new(saida).lines().map_while(Result::ok) {
            if tx.send(linha).is_err() {
                break;
            }
        }
    });

    let comeco = Instant::now();
    let resultado = loop {
        let restante = TEMPO_LIMITE.saturating_sub(comeco.elapsed());
        match rx.recv_timeout(restante) {
            Ok(linha) => {
                let linha = linha.trim_end_matches('\r');
                let legivel = sem_codigos_de_terminal(linha);
                if !legivel.trim().is_empty() {
                    println!("  serial | {legivel}");
                }
                if linha.contains(SINAL_PANICO) {
                    break Err("o boot entrou em pânico (veja a serial acima)".to_string());
                }
                if linha.contains(SINAL_INICIADO) {
                    break Ok(());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                break Err(format!(
                    "o Upaon não escreveu \"{SINAL_INICIADO}\" em {} segundos",
                    TEMPO_LIMITE.as_secs()
                ));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err("o QEMU fechou antes do Upaon iniciar".to_string());
            }
        }
    };

    let _ = qemu.kill();
    let _ = qemu.wait();
    resultado
}

/// Tira os códigos de cor e posição (ESC [ ... letra) que o firmware e o
/// Limine mandam pela serial, para o log ficar legível.
fn sem_codigos_de_terminal(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    let mut chars = texto.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            saida.push(c);
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tira_codigos_de_terminal() {
        assert_eq!(
            sem_codigos_de_terminal("\u{1b}[2J\u{1b}[01;01HUpaon"),
            "Upaon"
        );
        assert_eq!(
            sem_codigos_de_terminal("\u{1b}[0m\u{1b}[36mL\u{1b}[02;27Hi"),
            "Li"
        );
        assert_eq!(sem_codigos_de_terminal("sem codigos"), "sem codigos");
    }
}
