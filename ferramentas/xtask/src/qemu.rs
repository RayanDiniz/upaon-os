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
/// O núcleo escreve isto depois de desenhar a tela de erro.
const SINAL_TELA_DE_ERRO: &str = "Tela de erro mostrada";
/// Linha de um teste do núcleo que falhou.
const SINAL_TESTE_FALHOU: &str = "FALHOU";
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

/// Um Upaon ligado no QEMU, controlado pela serial.
struct Sessao {
    qemu: std::process::Child,
    entrada: std::process::ChildStdin,
    rx: mpsc::Receiver<String>,
    /// Se um pânico do núcleo é o esperado (testes da tela de erro).
    aceita_panico: bool,
}

impl Sessao {
    fn abrir(arq: Arq, iso: &Path) -> Result<Self, String> {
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
        let entrada = qemu.stdin.take().expect("stdin do QEMU");
        let rx = ler_linhas(qemu.stdout.take().expect("stdout do QEMU"));
        Ok(Self {
            qemu,
            entrada,
            rx,
            aceita_panico: false,
        })
    }

    fn digitar(&mut self, texto: &str) -> Result<(), String> {
        self.entrada
            .write_all(texto.as_bytes())
            .and_then(|_| self.entrada.flush())
            .map_err(|e| format!("não consegui escrever na serial do QEMU: {e}"))
    }

    /// Manda um comando ao prompt (com Enter).
    fn comando(&mut self, comando: &str) -> Result<(), String> {
        println!("  >>>    | {comando}");
        self.digitar(&format!("{comando}\r"))
    }

    /// Espera uma linha com `esperado` na serial. Pânico fora de hora, teste
    /// do núcleo que falhou ou fim do QEMU viram erro.
    fn esperar(&mut self, esperado: &str, limite: Duration) -> Result<(), String> {
        let comeco = Instant::now();
        loop {
            let restante = limite.saturating_sub(comeco.elapsed());
            match self.rx.recv_timeout(restante) {
                Ok(linha) => {
                    let legivel = sem_codigos_de_terminal(linha.trim_end_matches('\r'));
                    if !legivel.trim().is_empty() {
                        println!("  serial | {legivel}");
                    }
                    if legivel.contains(SINAL_PANICO) && !self.aceita_panico {
                        return Err("o Upaon entrou em pânico (veja a serial acima)".to_string());
                    }
                    if legivel.contains(SINAL_TESTE_FALHOU) {
                        return Err("um teste do núcleo falhou (veja a serial acima)".to_string());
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

    /// Espera o núcleo terminar de iniciar e o prompt aparecer.
    fn esperar_inicio(&mut self) -> Result<(), String> {
        self.esperar(SINAL_INICIADO, TEMPO_LIMITE)?;
        // Dá tempo para o prompt aparecer antes de digitar.
        std::thread::sleep(Duration::from_millis(500));
        Ok(())
    }

    fn esperar_fim_do_qemu(&mut self, limite: Duration) -> Result<(), String> {
        let comeco = Instant::now();
        while comeco.elapsed() < limite {
            if let Ok(Some(_)) = self.qemu.try_wait() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err(format!(
            "o QEMU não fechou em {} segundos",
            limite.as_secs()
        ))
    }
}

impl Drop for Sessao {
    fn drop(&mut self) {
        let _ = self.qemu.kill();
        let _ = self.qemu.wait();
    }
}

/// Testa o Upaon pela serial, em três partidas:
///
/// 1. `ver`, `testes` (testes do núcleo), `mem` e `desligar`, que precisa
///    fechar o QEMU;
/// 2. `erro`: um pânico de propósito precisa mostrar a tela de erro;
/// 3. `erro memoria`: um acesso a memória não mapeada precisa virar
///    exceção e mostrar a tela de erro.
pub fn testar_boot(arq: Arq, iso: &Path) -> Result<(), String> {
    println!("==> [{arq}] Partida 1: comandos e testes do núcleo");
    let mut sessao = Sessao::abrir(arq, iso)?;
    sessao.esperar_inicio()?;
    sessao.comando("ver")?;
    sessao.esperar(&format!("arquitetura: {arq}"), Duration::from_secs(20))?;
    sessao.esperar("máquina: ", Duration::from_secs(5))?;
    sessao.esperar("tela: ", Duration::from_secs(5))?;
    sessao.comando("testes")?;
    sessao.esperar(" 0 falharam", Duration::from_secs(60))?;
    sessao.comando("mem")?;
    sessao.esperar("Heap do núcleo:", Duration::from_secs(10))?;
    sessao.comando("desligar")?;
    sessao.esperar("Desligando", Duration::from_secs(20))?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o comando desligar não funcionou: {e}"))?;
    drop(sessao);

    for (partida, comando, esperado) in [
        (2, "erro", "erro proposital"),
        (3, "erro memoria", "PANICO no núcleo"),
    ] {
        println!("==> [{arq}] Partida {partida}: tela de erro com \"{comando}\"");
        let mut sessao = Sessao::abrir(arq, iso)?;
        sessao.esperar_inicio()?;
        sessao.aceita_panico = true;
        sessao.comando(comando)?;
        sessao.esperar(esperado, Duration::from_secs(20))?;
        sessao.esperar(SINAL_TELA_DE_ERRO, Duration::from_secs(20))?;
    }
    Ok(())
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
