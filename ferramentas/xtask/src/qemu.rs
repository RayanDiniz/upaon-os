//! Roda o Upaon no QEMU, com firmware UEFI (OVMF).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::arq::Arq;
use crate::caminhos;
use crate::comandos::executar;

/// Frase que o núcleo escreve na serial quando termina de iniciar.
pub const SINAL_INICIADO: &str = "Upaon iniciado";
/// Pânico do núcleo ("PANICO") ou do Limine ("PANIC").
pub const SINAL_PANICO: &str = "PANIC";
const TEMPO_LIMITE: Duration = Duration::from_secs(90);

/// Acha o firmware UEFI. Dá para escolher com UPAON_UEFI_CODE_<ARQ> e
/// UPAON_UEFI_VARS_<ARQ> (por exemplo UPAON_UEFI_CODE_AARCH64).
fn achar_firmware(arq: Arq) -> Result<(PathBuf, PathBuf), String> {
    let sufixo = arq.nome().to_uppercase();
    if let (Ok(codigo), Ok(vars)) = (
        std::env::var(format!("UPAON_UEFI_CODE_{sufixo}")),
        std::env::var(format!("UPAON_UEFI_VARS_{sufixo}")),
    ) {
        return Ok((codigo.into(), vars.into()));
    }
    arq.firmware_conhecido()
        .iter()
        .map(|(c, v)| (PathBuf::from(c), PathBuf::from(v)))
        .find(|(c, v)| c.exists() && v.exists())
        .ok_or_else(|| {
            format!(
                "não achei o firmware UEFI de {arq}. Instale: {}. \
                 Ou indique os arquivos em UPAON_UEFI_CODE_{sufixo} e UPAON_UEFI_VARS_{sufixo}.",
                arq.dica_instalacao()
            )
        })
}

/// Monta o comando do QEMU. As variáveis do UEFI são copiadas, porque o
/// firmware escreve nelas.
fn comando(arq: Arq, iso: &Path) -> Result<Command, String> {
    let (codigo, vars_original) = achar_firmware(arq)?;
    let vars = caminhos::saida().join(format!("uefi-vars-{arq}.fd"));
    fs::copy(&vars_original, &vars)
        .map_err(|e| format!("copiando {}: {e}", vars_original.display()))?;

    let mut cmd = Command::new(arq.qemu());
    cmd.args(arq.argumentos_maquina())
        .arg("-no-reboot")
        .arg("-drive")
        .arg(format!(
            "if=pflash,format=raw,readonly=on,file={}",
            codigo.display()
        ))
        .arg("-drive")
        .arg(format!("if=pflash,format=raw,file={}", vars.display()))
        .args(arq.argumentos_disco(&iso.display().to_string()));
    Ok(cmd)
}

/// Abre o Upaon no QEMU com janela. A serial aparece neste terminal.
pub fn rodar(arq: Arq, iso: &Path) -> Result<(), String> {
    let mut cmd = comando(arq, iso)?;
    cmd.args(["-serial", "stdio"]);
    executar(&mut cmd).map_err(|e| format!("{e}\nO QEMU está instalado? {}", arq.dica_instalacao()))
}

/// Lê as linhas da serial do QEMU numa thread e entrega por um canal.
fn ler_linhas(saida: impl std::io::Read + Send + 'static) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for linha in BufReader::new(saida).lines().map_while(Result::ok) {
            if tx.send(linha).is_err() {
                break;
            }
        }
    });
    rx
}

/// Espera uma linha com `esperado` na serial. Pânico ou fim do QEMU viram erro.
fn esperar(rx: &mpsc::Receiver<String>, esperado: &str, limite: Duration) -> Result<(), String> {
    let comeco = Instant::now();
    loop {
        let restante = limite.saturating_sub(comeco.elapsed());
        match rx.recv_timeout(restante) {
            Ok(linha) => {
                let legivel = sem_codigos_de_terminal(linha.trim_end_matches('\r'));
                if !legivel.trim().is_empty() {
                    println!("  serial | {legivel}");
                }
                if legivel.contains(SINAL_PANICO) {
                    return Err("o Upaon entrou em pânico (veja a serial acima)".to_string());
                }
                if legivel.contains(esperado) {
                    return Ok(());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "o Upaon não escreveu \"{esperado}\" em {} segundos",
                    limite.as_secs()
                ));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(format!("o QEMU fechou antes de aparecer \"{esperado}\""));
            }
        }
    }
}

/// Liga o Upaon sem janela e testa pela serial: espera o início, pede `ver`
/// e confere a resposta, e manda `desligar` e confere que o QEMU fecha.
pub fn testar_boot(arq: Arq, iso: &Path) -> Result<(), String> {
    let mut cmd = comando(arq, iso)?;
    cmd.args(["-display", "none", "-monitor", "none", "-serial", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut qemu = cmd.spawn().map_err(|e| {
        format!(
            "não consegui abrir o {}: {e}\nInstale: {}",
            arq.qemu(),
            arq.dica_instalacao()
        )
    })?;
    let mut entrada = qemu.stdin.take().expect("stdin do QEMU");
    let rx = ler_linhas(qemu.stdout.take().expect("stdout do QEMU"));

    let mut digitar = |texto: &str| -> Result<(), String> {
        entrada
            .write_all(texto.as_bytes())
            .and_then(|_| entrada.flush())
            .map_err(|e| format!("não consegui escrever na serial do QEMU: {e}"))
    };

    let resultado = (|| {
        esperar(&rx, SINAL_INICIADO, TEMPO_LIMITE)?;
        // Dá tempo para o prompt aparecer antes de digitar.
        std::thread::sleep(Duration::from_millis(500));
        digitar("ver\r")?;
        esperar(&rx, &format!("arquitetura: {arq}"), Duration::from_secs(20))?;
        esperar(&rx, "tela: ", Duration::from_secs(5))?;
        digitar("desligar\r")?;
        esperar(&rx, "Desligando", Duration::from_secs(20))?;
        let comeco = Instant::now();
        while comeco.elapsed() < Duration::from_secs(20) {
            if let Ok(Some(_)) = qemu.try_wait() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err("o comando desligar não fechou o QEMU em 20 segundos".to_string())
    })();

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
