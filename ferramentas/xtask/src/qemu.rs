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

/// A porta do computador que leva à porta do `cais` (o `ponte shell`) no
/// `cargo xtask rodar`.
pub const PORTA_PONTE: u16 = 5555;
/// A porta em que o `cais` escuta, dentro do Upaon.
const PORTA_CAIS: u16 = 5555;

/// Monta o comando do QEMU, com a imagem de boot, o disco de dados e a
/// placa de rede. As variáveis do UEFI são copiadas do firmware uma vez
/// por execução do `xtask` (e no `rodar`, só se ainda não existem): entre
/// uma partida e outra elas continuam, como num aparelho de verdade, porque
/// o gerenciador de boot conta nelas as tentativas de boot.
///
/// A rede é a "user" do QEMU: o Upaon fica em 10.0.2.15 (pelo DHCP), o
/// computador aparece como 10.0.2.2 e o DNS do QEMU é 10.0.2.3. A porta
/// `porta_ponte` do computador (só em 127.0.0.1) leva à 5555 do Upaon.
/// Os dispositivos da máquina emulada.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hardware {
    /// Os do QEMU: disco, rede, entropia, vídeo, teclado e toque virtio.
    Virtio,
    /// Os de um PC e do VirtualBox (Etapa 11, só no x86_64): a tela que o
    /// UEFI deixa pronta, o disco SATA (AHCI), a placa Intel PRO/1000 e o
    /// teclado e o mouse PS/2.
    Pc,
    /// Um PC de hoje (Etapa 11, parte 2): o disco NVMe e o USB (xHCI) com
    /// teclado e tablet (como o VirtualBox com o tablet USB), sem o
    /// controlador PS/2.
    Usb,
    /// O mesmo, com teclado e mouse USB. O QEMU manda o clique para o tablet
    /// quando os dois estão ligados, então o mouse fica numa partida própria.
    UsbMouse,
    /// Os do QEMU com uma tela de toque de vários dedos
    /// (`virtio-multitouch-pci`, Etapa 12) no lugar do tablet.
    VariosDedos,
    /// Os do QEMU, para o `rodar` (com janela): o som não vai para um WAV.
    Janela,
    /// Os do QEMU, sem o UEFI: o BIOS liga o Limine pelo CD (a imagem do
    /// x86_64 é híbrida, como pede o VirtualBox com o EFI desmarcado).
    Bios,
    /// Um celular (Etapa 13): os do QEMU com a tela em pé do PinePhone
    /// (720x1440) e a tela de toque de vários dedos.
    Celular,
    /// Um tablet (Etapa 14): os do QEMU com a tela deitada do PineTab 2
    /// (1280x800) e a tela de toque de vários dedos.
    Tablet,
    /// Um PC com o disco num pendrive (Etapa 12c): o mesmo de `Pc`, mas o
    /// disco é um pendrive USB atrás de um hub, como o pendrive em que se
    /// instala o Upaon para levar de um PC para outro.
    PcPendrive,
}

fn comando(
    arq: Arq,
    iso: &Path,
    disco: &Path,
    porta_ponte: u16,
    hardware: Hardware,
) -> Result<Command, String> {
    let (codigo, vars_original) = achar_firmware(arq)?;
    let vars = caminhos::saida().join(format!("uefi-vars-{arq}.fd"));
    static COPIADAS: std::sync::Mutex<Vec<Arq>> = std::sync::Mutex::new(Vec::new());
    let mut copiadas = COPIADAS.lock().unwrap();
    if !copiadas.contains(&arq) || !vars.exists() {
        fs::copy(&vars_original, &vars)
            .map_err(|e| format!("copiando {}: {e}", vars_original.display()))?;
        copiadas.push(arq);
    }
    drop(copiadas);

    let mut cmd = Command::new(arq.qemu());
    cmd.args(arq.argumentos_maquina()).arg("-no-reboot");
    if hardware != Hardware::Bios {
        cmd.arg("-drive")
            .arg(format!(
                "if=pflash,format=raw,readonly=on,file={}",
                codigo.display()
            ))
            .arg("-drive")
            .arg(format!("if=pflash,format=raw,file={}", vars.display()));
    }
    // Sem imagem (o caminho vazio), liga pelo disco: o sistema instalado.
    if !iso.as_os_str().is_empty() {
        cmd.args(arq.argumentos_disco(&iso.display().to_string()));
    }
    cmd.arg("-drive").arg(format!(
        "if=none,id=dados,format=raw,file={}",
        disco.display()
    ));
    if hardware == Hardware::PcPendrive {
        // O pendrive atrás de um hub para instalar. Sem a imagem, ele vai
        // para uma porta do controlador e entra na ordem de boot do
        // firmware, como o pendrive escolhido no menu de boot de um PC (nem
        // toda versão do firmware do QEMU acha o caminho de boot de um
        // pendrive atrás de um hub).
        let pendrive = if iso.as_os_str().is_empty() {
            "usb-storage,bus=usb.0,port=2,drive=dados,bootindex=1"
        } else {
            "usb-storage,bus=usb.0,port=1.1,drive=dados"
        };
        // E a rede pelo USB, no mesmo hub: a placa do QEMU fala RNDIS, como
        // um celular Android ancorado.
        cmd.args(["-vga", "std"])
            .args(["-device", "qemu-xhci,id=usb"])
            .args(["-device", "usb-hub,bus=usb.0,port=1"])
            .args(["-device", pendrive])
            .args(["-nic", "none", "-netdev"])
            .arg(format!(
                "user,id=rede,hostfwd=tcp:127.0.0.1:{porta_ponte}-:{PORTA_CAIS}"
            ))
            .args(["-device", "usb-net,bus=usb.0,port=1.2,netdev=rede"]);
        return Ok(cmd);
    }
    if hardware == Hardware::Pc {
        // A placa de vídeo comum (a tela é a que o UEFI deixa pronta), o
        // disco de dados no controlador SATA da máquina q35 e a placa
        // Intel PRO/1000. O teclado e o mouse PS/2 já vêm na máquina.
        // Sem a imagem, o disco entra na ordem de boot do firmware, como o
        // "Disco rígido" na ordem de boot do VirtualBox.
        let disco_sata = if iso.as_os_str().is_empty() {
            "ide-hd,drive=dados,bus=ide.1,bootindex=1"
        } else {
            "ide-hd,drive=dados,bus=ide.1"
        };
        cmd.args(["-vga", "std"])
            .args(["-device", disco_sata])
            .args(["-nic", "none", "-netdev"])
            .arg(format!(
                "user,id=rede,hostfwd=tcp:127.0.0.1:{porta_ponte}-:{PORTA_CAIS}"
            ))
            .args(["-device", "e1000,netdev=rede,romfile="]);
        return Ok(cmd);
    }
    if matches!(hardware, Hardware::Usb | Hardware::UsbMouse) {
        // O teclado direto numa porta do controlador e o tablet ou o mouse
        // atrás de um hub (Etapa 12c), como as portas internas de muitas
        // placas-mãe.
        let ponteiro = if hardware == Hardware::Usb {
            "usb-tablet,bus=usb.0,port=2.1"
        } else {
            "usb-mouse,bus=usb.0,port=2.1"
        };
        // A rede de um PC de mesa (Etapa 12c): o Intel 82574 (a família do
        // I219) com o tablet, o Intel 82576 (a família do I210) com o mouse.
        let placa = if hardware == Hardware::Usb {
            "e1000e,netdev=rede,romfile="
        } else {
            "igb,netdev=rede,romfile="
        };
        cmd.args(["-machine", "i8042=off", "-vga", "std"])
            .args(["-device", "qemu-xhci,id=usb"])
            .args(["-device", "usb-kbd,bus=usb.0,port=1"])
            .args(["-device", "usb-hub,bus=usb.0,port=2"])
            .args(["-device", ponteiro])
            .args([
                "-device",
                // Sem a imagem, o NVMe entra na ordem de boot do firmware
                // (o sistema instalado pelo instalador com telas).
                if iso.as_os_str().is_empty() {
                    "nvme,serial=upaon,drive=dados,bootindex=1"
                } else {
                    "nvme,serial=upaon,drive=dados"
                },
            ])
            .args(["-nic", "none", "-netdev"])
            .arg(format!(
                "user,id=rede,hostfwd=tcp:127.0.0.1:{porta_ponte}-:{PORTA_CAIS}"
            ))
            .args(["-device", placa]);
        return Ok(cmd);
    }
    // O disco de dados (ext2), num virtio-blk nas duas arquiteturas.
    cmd.args(["-device", "virtio-blk-pci,drive=dados"]);
    // O repositório local de pacotes (ext2, só para leitura), se já foi
    // montado pelo `cargo xtask empacotar` (o `compilar` faz isso).
    let repositorio = crate::pacotes::repositorio(arq);
    if repositorio.exists() {
        cmd.arg("-drive")
            .arg(format!(
                "if=none,id=pacotes,format=raw,readonly=on,file={}",
                repositorio.display()
            ))
            .args(["-device", "virtio-blk-pci,drive=pacotes"]);
    }
    // O disco do desenvolvedor (Etapa 15), com o app que o teste criou com
    // o SDK, como o emulador do SDK liga.
    let desenvolvedor = crate::sdk::disco_do_desenvolvedor();
    if desenvolvedor.exists() {
        cmd.arg("-drive")
            .arg(format!(
                "if=none,id=dev,format=raw,readonly=on,file={}",
                desenvolvedor.display()
            ))
            .args(["-device", "virtio-blk-pci,drive=dev"]);
    }
    cmd
        // Só a placa virtio: sem as placas que a máquina põe sozinha, e sem
        // a ROM de boot pela rede (o boot é pelo disco).
        .args(["-nic", "none", "-netdev"])
        .arg(format!(
            "user,id=rede,hostfwd=tcp:127.0.0.1:{porta_ponte}-:{PORTA_CAIS}"
        ))
        .args(["-device", "virtio-net-pci,netdev=rede,romfile="])
        // A fonte de entropia do computador, para o sorteio do núcleo.
        .args(["-device", "virtio-rng-pci"])
        // Etapa 10: a placa de vídeo, o teclado e o toque virtio. O tablet
        // manda a posição absoluta do ponteiro, como uma tela de toque.
        // Etapa 12e: duas saídas, para o teste dos vários monitores; no
        // celular, uma só, em pé.
        .args([
            "-device",
            match hardware {
                Hardware::Celular => "virtio-gpu-pci,xres=720,yres=1440,id=video",
                Hardware::Tablet => "virtio-gpu-pci,xres=1280,yres=800,id=video",
                _ => "virtio-gpu-pci,max_outputs=2,id=video",
            },
        ])
        .args(["-device", "virtio-keyboard-pci,id=teclado"])
        // Etapa 12: o som pelo Intel HDA. Nos testes, gravado num WAV; no
        // `rodar`, pela saída que `UPAON_SOM` disser (por exemplo, `pa` ou
        // `pipewire` no Linux, `coreaudio` no macOS), ou mudo.
        .arg("-audiodev")
        .arg(match std::env::var("UPAON_SOM") {
            Ok(saida) if !saida.is_empty() => format!("{saida},id=som"),
            _ if hardware == Hardware::Janela => "none,id=som".to_string(),
            _ => format!("wav,id=som,path={}", arquivo_do_som(arq).display()),
        })
        .args(["-device", "intel-hda", "-device", "hda-duplex,audiodev=som"]);
    if hardware == Hardware::Tablet {
        // Etapa 14: a caneta, pela mesa digitalizadora USB que o QEMU imita
        // (a PenPartner da Wacom); o teclado acoplável entra e sai pelo QMP.
        cmd.args(["-device", "qemu-xhci,id=usb"])
            .args(["-device", "usb-wacom-tablet,bus=usb.0,port=1"]);
    }
    if matches!(
        hardware,
        Hardware::VariosDedos | Hardware::Celular | Hardware::Tablet
    ) {
        cmd.args(["-device", "virtio-multitouch-pci,id=toque"]);
    } else {
        cmd.args(["-device", "virtio-tablet-pci,id=toque"]);
    }
    Ok(cmd)
}

/// Abre o Upaon no QEMU com janela. A serial aparece neste terminal.
pub fn rodar(arq: Arq, iso: &Path, disco: &Path) -> Result<(), String> {
    let mut cmd = comando(arq, iso, disco, PORTA_PONTE, Hardware::Janela)?;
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

/// O que chega da serial: uma linha inteira, ou o pedaço de linha que já
/// chegou sem o fim. Programas de tela cheia, como o `editar`, e os prompts
/// escrevem sem pular linha, e só o pedaço mostra que já estão na tela.
enum Serial {
    Linha(String),
    Pedaco(String),
}

/// Lê a serial do QEMU numa thread: cada linha inteira e, quando a leitura
/// para no meio de uma linha, o pedaço que já chegou.
fn ler_serial(mut saida: impl std::io::Read + Send + 'static) -> mpsc::Receiver<Serial> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut pendente: Vec<u8> = Vec::new();
        let mut bloco = [0u8; 4096];
        while let Ok(n) = saida.read(&mut bloco) {
            if n == 0 {
                break;
            }
            pendente.extend_from_slice(&bloco[..n]);
            while let Some(fim) = pendente.iter().position(|&b| b == b'\n') {
                let linha: Vec<u8> = pendente.drain(..=fim).collect();
                let linha = String::from_utf8_lossy(&linha[..linha.len() - 1]).into_owned();
                if tx.send(Serial::Linha(linha)).is_err() {
                    return;
                }
            }
            if !pendente.is_empty() {
                let pedaco = String::from_utf8_lossy(&pendente).into_owned();
                if tx.send(Serial::Pedaco(pedaco)).is_err() {
                    return;
                }
            }
        }
    });
    rx
}

/// Um Upaon ligado no QEMU, controlado pela serial.
struct Sessao {
    qemu: std::process::Child,
    entrada: std::process::ChildStdin,
    rx: mpsc::Receiver<Serial>,
    /// Se um pânico do núcleo é o esperado (testes da tela de erro).
    aceita_panico: bool,
    /// O arquivo do QMP desta máquina (tela, toque e teclado).
    qmp: PathBuf,
    /// As linhas do `vitral` que passaram enquanto o teste esperava outra
    /// coisa: a área de trabalho abre no boot, junto com o login do console.
    do_vitral: std::collections::VecDeque<String>,
}

impl Sessao {
    fn abrir(arq: Arq, iso: &Path, disco: &Path, porta_ponte: u16) -> Result<Self, String> {
        Self::abrir_com(arq, iso, disco, porta_ponte, Hardware::Virtio)
    }

    fn abrir_com(
        arq: Arq,
        iso: &Path,
        disco: &Path,
        porta_ponte: u16,
        hardware: Hardware,
    ) -> Result<Self, String> {
        let mut cmd = comando(arq, iso, disco, porta_ponte, hardware)?;
        let qmp = caminhos::saida().join(format!("qmp-{arq}.sock"));
        let _ = fs::remove_file(&qmp);
        cmd.args(["-display", "none", "-monitor", "none", "-serial", "stdio"])
            .arg("-qmp")
            .arg(format!("unix:{},server=on,wait=off", qmp.display()))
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
        let rx = ler_serial(qemu.stdout.take().expect("stdout do QEMU"));
        Ok(Self {
            qemu,
            entrada,
            rx,
            aceita_panico: false,
            qmp,
            do_vitral: std::collections::VecDeque::new(),
        })
    }

    /// O QMP da máquina, para tocar na tela, apertar teclas e tirar capturas.
    fn qmp(&self) -> Result<crate::qmp::Qmp, String> {
        crate::qmp::Qmp::conectar(&self.qmp)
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
    /// Como `esperar_linha`, mas olha antes as linhas do `vitral` que já
    /// passaram.
    fn esperar_do_vitral(
        &mut self,
        descricao: &str,
        limite: Duration,
        teste: impl Fn(&str) -> bool,
    ) -> Result<String, String> {
        if let Some(i) = self.do_vitral.iter().position(|l| teste(l)) {
            let linha = self.do_vitral.remove(i).expect("a linha existe");
            self.do_vitral.drain(..i);
            return Ok(linha);
        }
        self.do_vitral.clear();
        self.esperar_linha(descricao, limite, teste)
    }

    fn esperar(&mut self, esperado: &str, limite: Duration) -> Result<(), String> {
        self.esperar_linha(&format!("\"{esperado}\""), limite, |l| l.contains(esperado))
            .map(|_| ())
    }

    /// Espera `esperado` aparecer na tela, mesmo numa linha que ainda não
    /// terminou (a tela do `editar`, um prompt). A linha inteira, quando
    /// chegar, ainda passa pelo `esperar_linha`.
    fn esperar_tela(&mut self, esperado: &str, limite: Duration) -> Result<(), String> {
        let comeco = Instant::now();
        loop {
            let restante = limite.saturating_sub(comeco.elapsed());
            match self.rx.recv_timeout(restante) {
                Ok(Serial::Pedaco(pedaco)) => {
                    if sem_codigos_de_terminal(&pedaco).contains(esperado) {
                        println!("  tela   | {esperado}");
                        return Ok(());
                    }
                }
                Ok(Serial::Linha(linha)) => {
                    let legivel = sem_prompt(sem_codigos_de_terminal(linha.trim_end_matches('\r')));
                    if !legivel.trim().is_empty() {
                        println!("  serial | {legivel}");
                    }
                    if legivel.starts_with("vitral:") {
                        self.do_vitral.push_back(legivel.clone());
                    }
                    if legivel.contains(SINAL_PANICO) && !self.aceita_panico {
                        return Err("o Upaon entrou em pânico (veja a serial acima)".to_string());
                    }
                    if legivel.contains(esperado) {
                        return Ok(());
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(format!(
                        "o Upaon não mostrou \"{esperado}\" em {} segundos",
                        limite.as_secs()
                    ));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(format!("o QEMU fechou antes de aparecer \"{esperado}\""));
                }
            }
        }
    }

    /// Espera uma linha que passe em `teste` e devolve a linha. `descricao`
    /// diz o que se esperava, para a mensagem de erro.
    fn esperar_linha(
        &mut self,
        descricao: &str,
        limite: Duration,
        teste: impl Fn(&str) -> bool,
    ) -> Result<String, String> {
        let comeco = Instant::now();
        loop {
            let restante = limite.saturating_sub(comeco.elapsed());
            match self.rx.recv_timeout(restante) {
                Ok(Serial::Pedaco(_)) => {}
                Ok(Serial::Linha(linha)) => {
                    let legivel = sem_prompt(sem_codigos_de_terminal(linha.trim_end_matches('\r')));
                    if !legivel.trim().is_empty() {
                        println!("  serial | {legivel}");
                    }
                    if legivel.contains(SINAL_PANICO) && !self.aceita_panico {
                        return Err("o Upaon entrou em pânico (veja a serial acima)".to_string());
                    }
                    if legivel.contains(SINAL_TESTE_FALHOU) {
                        return Err("um teste do núcleo falhou (veja a serial acima)".to_string());
                    }
                    if teste(&legivel) {
                        return Ok(legivel);
                    }
                    if legivel.starts_with("vitral:") {
                        self.do_vitral.push_back(legivel);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(format!(
                        "o Upaon não escreveu {descricao} em {} segundos",
                        limite.as_secs()
                    ));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(format!("o QEMU fechou antes de aparecer {descricao}"));
                }
            }
        }
    }

    /// Guarda as linhas da serial até `fim` aparecer `vezes` vezes.
    fn coletar(
        &mut self,
        fim: &str,
        vezes: usize,
        limite: Duration,
    ) -> Result<Vec<String>, String> {
        let comeco = Instant::now();
        let mut linhas = Vec::new();
        let mut achados = 0;
        while achados < vezes {
            let restante = limite.saturating_sub(comeco.elapsed());
            let linha = match self.rx.recv_timeout(restante) {
                Ok(Serial::Pedaco(_)) => continue,
                Ok(Serial::Linha(linha)) => sem_codigos_de_terminal(linha.trim_end_matches('\r')),
                Err(_) => {
                    return Err(format!(
                        "\"{fim}\" não apareceu {vezes} vez(es) em {} segundos",
                        limite.as_secs()
                    ));
                }
            };
            println!("  serial | {linha}");
            if linha.contains(SINAL_PANICO) {
                return Err("o Upaon entrou em pânico (veja a serial acima)".to_string());
            }
            if linha.contains(fim) {
                achados += 1;
            }
            linhas.push(linha);
        }
        Ok(linhas)
    }

    /// Espera o núcleo terminar de iniciar e o prompt aparecer.
    /// O endereço em que o Limine pôs o núcleo neste boot.
    fn endereco_do_nucleo(&mut self) -> Result<String, String> {
        let linha = self.esperar_linha("o endereço do núcleo", TEMPO_LIMITE, |l| {
            l.contains("Núcleo em 0x")
        })?;
        Ok(linha
            .split_whitespace()
            .find(|p| p.starts_with("0x"))
            .unwrap_or_default()
            .to_string())
    }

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

/// Uma porta TCP livre no computador, para o QEMU levar à do `cais` (os
/// testes não usam a 5555, que pode estar ocupada pelo `cargo xtask rodar`).
fn porta_livre() -> Result<u16, String> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("não achei uma porta livre: {e}"))
}

impl Drop for Sessao {
    fn drop(&mut self) {
        let _ = self.qemu.kill();
        let _ = self.qemu.wait();
    }
}

/// Testa o Upaon pela serial, em seis partidas:
///
/// 1. Na imagem normal, o `farol` (PID 1) abre o `login`, e a conta de
///    teste entra no shell `mare`: comandos
///    com os nomes em português e os do Unix, canais (`procs | busca mare`
///    e `ps | grep mare`), redirecionamento, processo ao fundo e `fecha`, o
///    farol abrindo outro `login` depois de `exit`, e `desligar`;
///    a conta comum leva "sem permissão" em `/config/senhas`, `/sistema` e
///    no processo 1, e com o `elevar` lê as senhas. Grava uma nota com o
///    `editar` na pasta pessoal, no disco de dados; o primeiro boot instala
///    o sistema em pacotes, e o `upa` instala, remove e volta, e recusa um
///    pacote adulterado;
/// 2. Liga de novo com o mesmo disco: a geração e a nota continuam lá. Copia um
///    programa para o disco e roda de lá, move e apaga, e o `e2fsck` do
///    Linux (se houver) confere o disco depois; muda as permissões de um
///    arquivo;
/// 3. A rede: endereço pelo DHCP (só com o `elevar`), `ping 10.0.2.2`, `baixar` de um
///    servidor HTTP que o próprio teste abre no computador, `conexoes`, e
///    o `ponte shell` (o programa de verdade) entrando com uma conta nova,
///    que não lê as senhas nem passa pelo `elevar`;
/// 4. Na imagem do monitor do núcleo: `ver`, `testes` (testes do núcleo),
///    os programas em modo usuário (`ola`, dois `contar` ao mesmo tempo e
///    `provas`), `mem` e `desligar`, que precisa fechar o QEMU;
/// 5. `erro`: um pânico de propósito precisa mostrar a tela de erro;
/// 6. `erro memoria`: um acesso a memória não mapeada precisa virar
///    exceção e mostrar a tela de erro.
pub fn testar_boot(
    arq: Arq,
    iso: &Path,
    iso_monitor: &Path,
    disco: &Path,
    ponte: &Path,
) -> Result<(), String> {
    let porta = porta_livre()?;
    println!("==> [{arq}] Partida 1: farol e o shell mare");
    let mut sessao = Sessao::abrir(arq, iso, disco, porta)?;
    let nucleo_1 = sessao.endereco_do_nucleo()?;
    sessao.esperar_inicio()?;
    testar_shell(&mut sessao)?;
    drop(sessao);
    conferir_som(arq)?;

    println!("==> [{arq}] Partida 2: a nota continua no disco depois de desligar");
    let mut sessao = Sessao::abrir(arq, iso, disco, porta)?;
    // KASLR: o Limine põe o núcleo num lugar diferente a cada boot.
    if sessao.endereco_do_nucleo()? == nucleo_1 {
        return Err(format!(
            "o núcleo ficou no mesmo endereço ({nucleo_1}) em dois boots: o KASLR não funcionou"
        ));
    }
    sessao.esperar_inicio()?;
    testar_disco_depois(&mut sessao)?;
    drop(sessao);
    conferir_disco(disco)?;

    println!("==> [{arq}] Partida 2b: a tela, o toque e o teclado (vitral e calculadora)");
    let mut sessao = Sessao::abrir(arq, iso, disco, porta)?;
    sessao.esperar_inicio()?;
    testar_graficos(&mut sessao)?;
    preparar_edicao_movel(&mut sessao)?;
    drop(sessao);

    println!("==> [{arq}] Partida 2p: a Edição Móvel, com a tela em pé de um celular");
    let mut sessao = Sessao::abrir_com(arq, iso, disco, porta, Hardware::Celular)?;
    testar_movel(&mut sessao)?;
    drop(sessao);

    println!("==> [{arq}] Partida 2t: a Edição Tablet, com a tela deitada de um tablet");
    let mut sessao = Sessao::abrir_com(arq, iso, disco, porta, Hardware::Tablet)?;
    testar_tablet(&mut sessao)?;
    drop(sessao);

    println!("==> [{arq}] Partida 2q: a resolução do boot sem confirmação volta sozinha");
    let mut sessao = Sessao::abrir(arq, iso, disco, porta)?;
    testar_resolucao_do_boot(&mut sessao)?;
    drop(sessao);

    println!("==> [{arq}] Partida 2i: a tela de toque de vários dedos (a pinça)");
    let mut sessao = Sessao::abrir_com(arq, iso, disco, porta, Hardware::VariosDedos)?;
    testar_pinca(&mut sessao)?;
    drop(sessao);

    if arq == Arq::X86_64 {
        println!("==> [{arq}] Partida 2j: a imagem ligando pelo BIOS (Limine)");
        let mut sessao = Sessao::abrir_com(arq, iso, disco, porta, Hardware::Bios)?;
        sessao.esperar("Carregado por Limine", TEMPO_LIMITE)?;
        sessao.esperar("Processadores: 2 ligados", TEMPO_LIMITE)?;
        sessao.esperar_inicio()?;
        drop(sessao);

        println!("==> [{arq}] Partida 2c: o hardware de um PC e do VirtualBox");
        let mut sessao = Sessao::abrir_com(arq, iso, disco, porta, Hardware::Pc)?;
        testar_pc(&mut sessao)?;
        drop(sessao);

        println!(
            "==> [{arq}] Partida 2d: o disco NVMe, o teclado e o tablet USB e a rede Intel 82574"
        );
        let mut sessao = Sessao::abrir_com(arq, iso, disco, porta, Hardware::Usb)?;
        testar_usb(&mut sessao, false)?;
        drop(sessao);

        println!("==> [{arq}] Partida 2e: o mouse USB e a rede Intel 82576");
        let mut sessao = Sessao::abrir_com(arq, iso, disco, porta, Hardware::UsbMouse)?;
        testar_usb(&mut sessao, true)?;
        drop(sessao);

        testar_instalador(arq, iso, porta)?;
    }

    println!("==> [{arq}] Partida 3: a rede e o ponte shell");
    let mut sessao = Sessao::abrir(arq, iso, disco, porta)?;
    sessao.esperar_inicio()?;
    testar_rede(&mut sessao, arq, porta, ponte)?;
    drop(sessao);

    if crate::certificados::tem_openssl() {
        testar_volta_sozinha(arq, iso, disco, porta)?;
    }

    println!("==> [{arq}] Partida 4: monitor do núcleo e testes do núcleo");
    let mut sessao = Sessao::abrir(arq, iso_monitor, disco, porta)?;
    sessao.esperar_inicio()?;
    sessao.comando("ver")?;
    sessao.esperar(&format!("arquitetura: {arq}"), Duration::from_secs(20))?;
    sessao.esperar("máquina: ", Duration::from_secs(5))?;
    sessao.esperar("tela: ", Duration::from_secs(5))?;
    sessao.comando("testes")?;
    sessao.esperar(" 0 falharam", Duration::from_secs(60))?;
    testar_programas(&mut sessao)?;
    sessao.comando("mem")?;
    sessao.esperar("Heap do núcleo:", Duration::from_secs(10))?;
    sessao.comando("desligar")?;
    sessao.esperar("Desligando", Duration::from_secs(20))?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o comando desligar não funcionou: {e}"))?;
    drop(sessao);

    for (partida, comando, esperado) in [
        (5, "erro", "erro proposital"),
        (6, "erro memoria", "PANICO no núcleo"),
    ] {
        println!("==> [{arq}] Partida {partida}: tela de erro com \"{comando}\"");
        let mut sessao = Sessao::abrir(arq, iso_monitor, disco, porta)?;
        sessao.esperar_inicio()?;
        sessao.aceita_panico = true;
        sessao.comando(comando)?;
        sessao.esperar(esperado, Duration::from_secs(20))?;
        sessao.esperar(SINAL_TELA_DE_ERRO, Duration::from_secs(20))?;
    }
    Ok(())
}

/// As partidas 2f, 2g e 2h (Etapa 11, parte 4): como no VirtualBox, a ISO
/// no leitor de CD e um disco SATA vazio de 1 GiB. O `instalar` instala no
/// disco; depois o computador liga só pelo disco (sem a ISO), o `farol`
/// instala os pacotes e cria a geração 1, e no boot seguinte o gerenciador
/// de boot liga essa geração. O `e2fsck` confere os dois `ext2` no fim.
fn testar_instalador(arq: Arq, iso: &Path, porta: u16) -> Result<(), String> {
    // Uma máquina nova: as variáveis do firmware voltam ao começo, sem as
    // opções de boot das outras partidas. No fim, voltam ao começo de novo:
    // o boot pelo disco (com a ordem de boot do QEMU) deixa o firmware sem
    // a opção do CD.
    let (_, vars_original) = achar_firmware(arq)?;
    let vars = caminhos::saida().join(format!("uefi-vars-{arq}.fd"));
    let recomecar = || {
        fs::copy(&vars_original, &vars)
            .map(|_| ())
            .map_err(|e| format!("copiando {}: {e}", vars_original.display()))
    };
    recomecar()?;
    let mut resultado = instalar_e_ligar(arq, iso, porta, Hardware::Pc);
    recomecar()?;
    if resultado.is_ok() {
        resultado = instalar_e_ligar(arq, iso, porta, Hardware::PcPendrive);
        recomecar()?;
    }
    if resultado.is_ok() {
        resultado = instalar_com_telas(arq, iso, porta);
        recomecar()?;
    }
    resultado
}

/// Os lugares de uma tela do instalador, da linha `instalador: tela <nome>;
/// avancar=x,y ...`, já com a posição da janela na tela.
struct TelaDoInstalador {
    linha: String,
    origem: (i32, i32),
}

impl TelaDoInstalador {
    fn esperar(
        sessao: &mut Sessao,
        nome: &str,
        origem: (i32, i32),
        limite: Duration,
    ) -> Result<Self, String> {
        let prefixo = format!("instalador: tela {nome};");
        let linha = sessao.esperar_linha(&format!("a tela {nome} do instalador"), limite, |l| {
            l.starts_with(&prefixo)
        })?;
        Ok(TelaDoInstalador { linha, origem })
    }

    fn lugar(&self, nome: &str) -> Result<(i32, i32), String> {
        self.linha
            .split_whitespace()
            .find_map(|campo| {
                let (n, posicao) = campo.split_once('=')?;
                let (x, y) = posicao.split_once(',')?;
                let (x, y) = (x.parse::<i32>().ok()?, y.parse::<i32>().ok()?);
                (n == nome).then_some((x + self.origem.0, y + self.origem.1))
            })
            .ok_or(format!(
                "a tela não disse onde fica \"{nome}\": {}",
                self.linha
            ))
    }
}

/// As partidas 2n e 2o (Etapa 12d, o marco): a ISO liga sozinha em
/// "Testar o Upaon" num computador sem o Upaon (o NVMe vazio, com o USB,
/// como o VirtualBox), sem senha. O ícone "Instalar o Upaon" abre o
/// instalador com telas, que o teste preenche pelo toque e pelo teclado e
/// que instala no NVMe com a conta maria. Sem a ISO, o sistema liga pelo
/// disco e entra na tela de entrada com a conta criada.
fn instalar_com_telas(arq: Arq, iso: &Path, porta: u16) -> Result<(), String> {
    let limite = Duration::from_secs(60);
    let alvo = caminhos::saida().join(format!("instalado-telas-{arq}.img"));
    let _ = fs::remove_file(&alvo);
    fs::File::create(&alvo)
        .and_then(|f| f.set_len(1 << 30))
        .map_err(|e| format!("criando {}: {e}", alvo.display()))?;
    println!(
        "==> [{arq}] Partida 2n: testar o Upaon pela ISO e instalar pelo instalador com telas"
    );
    let mut sessao = Sessao::abrir_com(arq, iso, &alvo, porta, Hardware::Usb)?;
    sessao.esperar("Upaon: Testar o Upaon", TEMPO_LIMITE)?;
    sessao.esperar(
        "farol: modo teste: os discos do computador não são usados",
        TEMPO_LIMITE,
    )?;
    let (largura, altura) = tamanho_da_tela(&mut sessao, TEMPO_LIMITE)?;
    let linha = sessao.esperar_do_vitral("o ícone de instalar", limite, |l| {
        l.starts_with("vitral: modo de teste; ícone Instalar o Upaon em ")
    })?;
    let (ix, iy) = linha
        .rsplit(' ')
        .next()
        .and_then(|p| p.split_once(','))
        .and_then(|(x, y)| Some((x.trim().parse::<i32>().ok()?, y.trim().parse::<i32>().ok()?)))
        .ok_or("o vitral não disse onde fica o ícone de instalar")?;
    let mut qmp = sessao.qmp()?;
    qmp.tocar(ix, iy, largura, altura)?;
    sessao.esperar("vitral: ícone Instalar o Upaon tocado", limite)?;
    let (jx, jy, _, _) = janela_do_vitral(&mut sessao, "instalador", "em", limite)?;
    let origem = (jx, jy);
    let avancar = |sessao: &mut Sessao,
                   qmp: &mut crate::qmp::Qmp,
                   tela: &str|
     -> Result<TelaDoInstalador, String> {
        let t = TelaDoInstalador::esperar(sessao, tela, origem, limite)?;
        let (x, y) = t.lugar("avancar")?;
        qmp.tocar(x, y, largura, altura)?;
        Ok(t)
    };
    avancar(&mut sessao, &mut qmp, "boas-vindas")?;
    avancar(&mut sessao, &mut qmp, "idioma")?;
    avancar(&mut sessao, &mut qmp, "fuso")?;
    // O disco: sem a confirmação, não avança; com ela, sim.
    avancar(&mut sessao, &mut qmp, "disco")?;
    let disco = TelaDoInstalador::esperar(&mut sessao, "disco", origem, limite)?;
    let (cx, cy) = disco.lugar("confirmar")?;
    qmp.tocar(cx, cy, largura, altura)?;
    avancar(&mut sessao, &mut qmp, "disco")?;
    // A conta, pelo teclado: o nome sugere o usuário (maria).
    let conta = TelaDoInstalador::esperar(&mut sessao, "conta", origem, limite)?;
    let (nx, ny) = conta.lugar("campo0")?;
    qmp.tocar(nx, ny, largura, altura)?;
    qmp.digitar("maria")?;
    qmp.tecla("tab")?;
    qmp.tecla("tab")?;
    qmp.digitar("segredo1")?;
    qmp.tecla("tab")?;
    qmp.digitar("segredo1")?;
    qmp.tecla("ret")?;
    avancar(&mut sessao, &mut qmp, "resumo")?;
    sessao.esperar(
        "instalador: instalando no disco0, com a conta maria",
        limite,
    )?;
    sessao.esperar(
        "instalador: 6/6 Criando a conta maria",
        Duration::from_secs(300),
    )?;
    sessao.esperar(
        "instalador: pronto, o Upaon está instalado no disco0",
        limite,
    )?;
    TelaDoInstalador::esperar(&mut sessao, "pronto", origem, limite)?;
    // O botão de energia (ACPI) desliga.
    qmp.executar(r#"{"execute":"system_powerdown"}"#)?;
    sessao.esperar_fim_do_qemu(limite)?;
    drop(qmp);
    drop(sessao);

    println!("==> [{arq}] Partida 2o: ligando pelo NVMe sem a ISO e entrando com a conta criada");
    let sem_iso = Path::new("");
    let mut sessao = Sessao::abrir_com(arq, sem_iso, &alvo, porta, Hardware::Usb)?;
    sessao.esperar(
        "ligando a imagem de boot (assinatura conferida)",
        TEMPO_LIMITE,
    )?;
    let (largura, altura) = tamanho_da_tela(&mut sessao, Duration::from_secs(240))?;
    let tela = TelaDeEntrada::esperar(&mut sessao, limite)?;
    let mut qmp = sessao.qmp()?;
    let (ux, uy) = tela.lugar("usuario")?;
    qmp.tocar(ux, uy, largura, altura)?;
    qmp.digitar("maria")?;
    qmp.tecla("tab")?;
    qmp.digitar("segredo1")?;
    qmp.tecla("ret")?;
    sessao.esperar("vitral: maria entrou", limite)?;
    sessao.esperar("vitral: área de trabalho pronta", limite)?;
    qmp.executar(r#"{"execute":"system_powerdown"}"#)?;
    sessao.esperar_fim_do_qemu(limite)?;
    drop(qmp);
    drop(sessao);
    let _ = fs::remove_file(&alvo);
    Ok(())
}

/// As partidas 2f a 2h (o disco SATA) e 2k a 2m (o pendrive, Etapa 12c):
/// instala da ISO num disco vazio e liga por ele duas vezes.
fn instalar_e_ligar(arq: Arq, iso: &Path, porta: u16, hardware: Hardware) -> Result<(), String> {
    let limite = Duration::from_secs(60);
    let pendrive = hardware == Hardware::PcPendrive;
    let (partidas, tipo) = if pendrive {
        (["2k", "2l", "2m"], "USB, QEMU QEMU HARDDISK")
    } else {
        (["2f", "2g", "2h"], "SATA")
    };
    let alvo = caminhos::saida().join(format!(
        "instalado-{arq}{}.img",
        if pendrive { "-pendrive" } else { "" }
    ));
    let _ = fs::remove_file(&alvo);
    fs::File::create(&alvo)
        .and_then(|f| f.set_len(1 << 30))
        .map_err(|e| format!("criando {}: {e}", alvo.display()))?;

    println!(
        "==> [{arq}] Partida {}: o instalador, da ISO para {}",
        partidas[0],
        if pendrive {
            "um pendrive vazio atrás de um hub USB"
        } else {
            "um disco vazio"
        }
    );
    let mut sessao = Sessao::abrir_com(arq, iso, &alvo, porta, hardware)?;
    sessao.esperar("Instalação: ", TEMPO_LIMITE)?;
    sessao.esperar(&format!("Disco disco0: {tipo}, 1024 MiB"), limite)?;
    sessao.esperar_inicio()?;
    entrar(&mut sessao, USUARIO, SENHA)?;
    sessao.comando("instalar")?;
    sessao.esperar("disco0  1024 MiB", limite)?;
    // Sem a confirmação, nada muda.
    elevar(&mut sessao, "instalar disco0", true)?;
    sessao.esperar_tela("digite \"apagar disco0\"", limite)?;
    sessao.comando("nao")?;
    sessao.esperar("Nada foi apagado.", limite)?;
    elevar(&mut sessao, "instalar disco0", false)?;
    sessao.esperar_tela("digite \"apagar disco0\"", limite)?;
    sessao.comando("apagar disco0")?;
    sessao.esperar("1/5 Gravando a tabela de partições", limite)?;
    sessao.esperar("5/5 Copiando", Duration::from_secs(300))?;
    sessao.esperar(
        "Pronto: o Upaon está instalado no disco0.",
        Duration::from_secs(300),
    )?;
    sessao.comando("instalar")?;
    sessao.esperar("disco0p3", limite)?;
    sessao.comando("desligar")?;
    sessao.esperar_fim_do_qemu(limite)?;
    drop(sessao);

    println!(
        "==> [{arq}] Partida {}: ligando pelo disco instalado, sem a ISO",
        partidas[1]
    );
    let sem_iso = Path::new("");
    let mut sessao = Sessao::abrir_com(arq, sem_iso, &alvo, porta, hardware)?;
    sessao.esperar(
        "ligando a imagem de boot (assinatura conferida)",
        TEMPO_LIMITE,
    )?;
    if pendrive {
        sessao.esperar("Rede rede0: USB (RNDIS, celular ancorado)", limite)?;
    }
    sessao.esperar("Disco disco0p3", limite)?;
    sessao.esperar_inicio()?;
    entrar(&mut sessao, USUARIO, SENHA)?;
    sessao.comando("mostra /sistema/geracao")?;
    sessao.esperar_linha("a geração 1", limite, |l| l.trim() == "1")?;
    if pendrive {
        // A rede pelo USB: o endereço pelo DHCP e a resposta do roteador.
        sessao.comando("rede")?;
        sessao.esperar("(dhcp)", limite)?;
        sessao.comando("ping -c 2 10.0.2.2")?;
        sessao.esperar("resposta de 10.0.2.2", limite)?;
    }
    sessao.comando("desligar")?;
    sessao.esperar_fim_do_qemu(limite)?;
    drop(sessao);

    println!(
        "==> [{arq}] Partida {}: o boot seguinte liga a geração 1 do disco",
        partidas[2]
    );
    let mut sessao = Sessao::abrir_com(arq, sem_iso, &alvo, porta, hardware)?;
    sessao.esperar("ligando a geração 1 (assinatura conferida)", TEMPO_LIMITE)?;
    sessao.esperar_inicio()?;
    entrar(&mut sessao, USUARIO, SENHA)?;
    sessao.comando("desligar")?;
    sessao.esperar_fim_do_qemu(limite)?;
    drop(sessao);

    // As partições 2 e 3 (pacotes e dados), pelo plano do instalador.
    let plano = libformatar::gpt::planejar((1u64 << 30) / 512)?;
    let imagem = fs::read(&alvo).map_err(|e| format!("lendo {}: {e}", alvo.display()))?;
    for (nome, (inicio, setores)) in [("pacotes", plano.pacotes), ("dados", plano.dados)] {
        let pedaco = caminhos::saida().join(format!("instalado-{nome}-{arq}.img"));
        let (de, ate) = (inicio as usize * 512, (inicio + setores) as usize * 512);
        fs::write(&pedaco, &imagem[de..ate])
            .map_err(|e| format!("gravando {}: {e}", pedaco.display()))?;
        let conferido = conferir_disco(&pedaco);
        let _ = fs::remove_file(&pedaco);
        conferido.map_err(|e| format!("partição de {nome}: {e}"))?;
    }
    let _ = fs::remove_file(&alvo);
    Ok(())
}

/// A partida 1: o shell `mare` aberto pelo `farol`. A serial também mostra
/// o que se digita, então cada teste espera algo que não está no comando.
/// A conta de teste das imagens de desenvolvimento.
const USUARIO: &str = "upaon";
const SENHA: &str = "upaon";

/// Entra pelo `login` do console e espera o shell da conta.
fn entrar(sessao: &mut Sessao, usuario: &str, senha: &str) -> Result<(), String> {
    let limite = Duration::from_secs(60);
    // O login escreve o aviso da conta de teste logo antes de perguntar. No
    // primeiro boot com um disco novo, o upa instala o sistema antes.
    sessao.esperar("Conta de teste", Duration::from_secs(240))?;
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando(usuario)?;
    sessao.comando(senha)?;
    sessao.esperar(&format!("Olá, {usuario}."), limite)?;
    sessao.esperar("mare: o shell do Upaon", limite)?;
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}

/// Roda um comando com o `elevar`. Com `pede_senha`, digita a senha logo
/// depois (o `elevar` lembra a senha por 5 minutos).
fn elevar(sessao: &mut Sessao, comando: &str, pede_senha: bool) -> Result<(), String> {
    sessao.comando(&format!("elevar {comando}"))?;
    if pede_senha {
        std::thread::sleep(Duration::from_millis(300));
        sessao.comando(SENHA)?;
    }
    Ok(())
}

/// O tamanho da tela, da linha `vitral: tela 1280x800`.
fn tamanho_da_tela(sessao: &mut Sessao, limite: Duration) -> Result<(i32, i32), String> {
    let tela = sessao.esperar_do_vitral("o tamanho da tela do vitral", limite, |l| {
        l.starts_with("vitral: tela ")
    })?;
    tela.trim_start_matches("vitral: tela ")
        .split_once('x')
        .and_then(|(l, a)| Some((l.trim().parse::<i32>().ok()?, a.trim().parse::<i32>().ok()?)))
        .ok_or("o vitral não disse o tamanho da tela".to_string())
}

/// As cores do tema que o vitral anunciou: `vitral: tema escuro;
/// fundo=.. superficie=.. destaque=.. titulo=.. barra=..` (a barra já
/// misturada com o fundo, num ponto perto do pé da tela).
struct CoresDoTema {
    escuro: bool,
    escala: u32,
    destaque: u32,
    titulo: u32,
    barra: u32,
}

fn tema_do_vitral(sessao: &mut Sessao, limite: Duration) -> Result<CoresDoTema, String> {
    let linha = sessao.esperar_do_vitral("o tema do vitral", limite, |l| {
        l.starts_with("vitral: tema ")
    })?;
    let cor = |nome: &str| -> Result<u32, String> {
        linha
            .split_whitespace()
            .find_map(|p| p.strip_prefix(&format!("{nome}=")))
            .and_then(|v| u32::from_str_radix(v, 16).ok())
            .ok_or(format!("sem {nome} em \"{linha}\""))
    };
    Ok(CoresDoTema {
        escuro: linha.starts_with("vitral: tema escuro;"),
        escala: linha
            .split_whitespace()
            .find_map(|p| p.strip_prefix("escala="))
            .and_then(|v| v.parse().ok())
            .unwrap_or(100),
        destaque: cor("destaque")?,
        titulo: cor("titulo")?,
        barra: cor("barra")?,
    })
}

/// Onde está a janela de `programa`, da linha `vitral: <programa> <verbo>
/// 40,54 440x640` (a área do app, sem a barra de título).
fn janela_do_vitral(
    sessao: &mut Sessao,
    programa: &str,
    verbo: &str,
    limite: Duration,
) -> Result<(i32, i32, i32, i32), String> {
    let prefixo = format!("vitral: {programa} {verbo} ");
    let linha = sessao.esperar_do_vitral(&format!("\"{prefixo}\""), limite, |l| {
        l.starts_with(&prefixo)
    })?;
    let numeros: Vec<i32> = linha[prefixo.len()..]
        .split([',', ' ', 'x'])
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    match numeros.as_slice() {
        [x, y, l, a] => Ok((*x, *y, *l, *a)),
        _ => Err(format!("não entendi a janela em \"{linha}\"")),
    }
}

/// O trilho da ilha `ilha` (Etapa 12b), da linha `vitral: trilho da Ilha
/// 1: calculadora 0+426, terminal 426+640`: o que vem depois dos dois
/// pontos.
fn trilho_do_vitral(sessao: &mut Sessao, ilha: usize, limite: Duration) -> Result<String, String> {
    let prefixo = format!("vitral: trilho da Ilha {ilha}: ");
    let linha = sessao.esperar_do_vitral(&format!("\"{prefixo}\""), limite, |l| {
        l.starts_with(&prefixo)
    })?;
    Ok(linha[prefixo.len()..].trim().to_string())
}

/// Espera o trilho da ilha ficar como `esperado`.
fn conferir_trilho(
    sessao: &mut Sessao,
    ilha: usize,
    esperado: &str,
    limite: Duration,
) -> Result<(), String> {
    let trilho = trilho_do_vitral(sessao, ilha, limite)?;
    if trilho != esperado {
        return Err(format!(
            "o trilho da Ilha {ilha} devia ser \"{esperado}\" e é \"{trilho}\""
        ));
    }
    Ok(())
}

/// As teclas da calculadora, da linha `calculadora: pronta; teclas: 7=x,y
/// ...`, já com a posição da janela na tela.
struct Teclas {
    linha: String,
    origem: (i32, i32),
}

impl Teclas {
    fn esperar(sessao: &mut Sessao, origem: (i32, i32), limite: Duration) -> Result<Self, String> {
        let linha = sessao.esperar_linha("a lista das teclas da calculadora", limite, |l| {
            l.starts_with("calculadora: pronta; teclas:")
        })?;
        Ok(Teclas { linha, origem })
    }

    fn tecla(&self, nome: &str) -> Result<(i32, i32), String> {
        self.linha
            .split_whitespace()
            .find_map(|campo| {
                let (n, posicao) = campo.split_once('=')?;
                let (x, y) = posicao.split_once(',')?;
                let (x, y) = (x.parse::<i32>().ok()?, y.parse::<i32>().ok()?);
                (n == nome).then_some((x + self.origem.0, y + self.origem.1))
            })
            .ok_or(format!("a calculadora não disse onde fica a tecla {nome}"))
    }
}

/// O que `abrir_calculadora` devolve: as teclas e a janela (x, y, largura,
/// altura).
type Calculadora = (Teclas, (i32, i32, i32, i32));

/// Os lugares da tela de entrada, da linha `vitral: tela de entrada
/// pronta; usuario=x,y senha=x,y entrar=x,y desligar=x,y`.
struct TelaDeEntrada {
    linha: String,
}

impl TelaDeEntrada {
    fn esperar(sessao: &mut Sessao, limite: Duration) -> Result<Self, String> {
        let linha = sessao.esperar_do_vitral("a tela de entrada do vitral", limite, |l| {
            l.starts_with("vitral: tela de entrada pronta")
        })?;
        Ok(TelaDeEntrada { linha })
    }

    fn lugar(&self, nome: &str) -> Result<(i32, i32), String> {
        self.linha
            .split_whitespace()
            .find_map(|campo| {
                let (n, posicao) = campo.split_once('=')?;
                let (x, y) = posicao.split_once(',')?;
                (n == nome).then_some((x.parse().ok()?, y.parse().ok()?))
            })
            .ok_or(format!(
                "o vitral não disse onde fica \"{nome}\" na tela de entrada"
            ))
    }
}

/// Entra na área de trabalho pelo teclado (usuário, Tab, senha, Enter) e
/// devolve o tamanho da tela.
fn entrar_na_area_de_trabalho(
    sessao: &mut Sessao,
    qmp: &mut crate::qmp::Qmp,
    limite: Duration,
) -> Result<(i32, i32), String> {
    // Num disco novo, o upa instala o sistema antes de o farol abrir a
    // área de trabalho.
    let tela = tamanho_da_tela(sessao, Duration::from_secs(240))?;
    // A Etapa 12e: o texto sai com a Inter do pacote fontes.
    sessao.esperar_do_vitral("a fonte da interface", limite, |l| {
        l == "vitral: fonte da interface: Inter Regular"
    })?;
    TelaDeEntrada::esperar(sessao, limite)?;
    std::thread::sleep(Duration::from_millis(300));
    qmp.digitar(USUARIO)?;
    qmp.tecla("tab")?;
    qmp.digitar(SENHA)?;
    qmp.tecla("ret")?;
    sessao.esperar(&format!("vitral: {USUARIO} entrou"), limite)?;
    sessao.esperar("vitral: área de trabalho pronta", limite)?;
    Ok(tela)
}

/// Abre a calculadora pelo menu, com o teclado (Ctrl+Esc, seta para baixo
/// até a Calculadora, a segunda do menu, e Enter).
fn abrir_calculadora(
    sessao: &mut Sessao,
    qmp: &mut crate::qmp::Qmp,
    limite: Duration,
) -> Result<Calculadora, String> {
    qmp.atalho(&["ctrl", "esc"])?;
    qmp.tecla("down")?;
    qmp.tecla("ret")?;
    let janela = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    let teclas = Teclas::esperar(sessao, (janela.0, janela.1), limite)?;
    sessao.esperar("vitral: calculadora pronto", limite)?;
    Ok((teclas, janela))
}

/// Fecha a janela em foco (a calculadora) com Alt+F4 e sai da sessão pelo
/// menu (Ctrl+Esc, a seta para cima vai até "Sair", Enter): a tela de
/// entrada volta.
fn sair_do_vitral(
    sessao: &mut Sessao,
    qmp: &mut crate::qmp::Qmp,
    limite: Duration,
) -> Result<TelaDeEntrada, String> {
    qmp.atalho(&["alt", "f4"])?;
    sessao.esperar("vitral: calculadora saiu", limite)?;
    qmp.atalho(&["ctrl", "esc"])?;
    qmp.tecla("up")?;
    qmp.tecla("ret")?;
    sessao.esperar(&format!("vitral: sessão de {USUARIO} encerrada"), limite)?;
    TelaDeEntrada::esperar(sessao, limite)
}

/// O app Configurações (Etapa 12e), com a calculadora aberta: abre pela
/// busca, troca para o tema escuro e de volta para o claro pela Aparência
/// (a calculadora troca junto e a barra muda de cor), desliga o "Reduzir
/// movimento" na Acessibilidade e fecha com Alt+F4.
fn testar_configuracoes(
    sessao: &mut Sessao,
    qmp: &mut crate::qmp::Qmp,
    (largura, altura): (i32, i32),
    limite: Duration,
) -> Result<(), String> {
    qmp.atalho(&["meta_l"])?;
    sessao.esperar("vitral: busca aberta", limite)?;
    qmp.digitar("config")?;
    qmp.tecla("ret")?;
    sessao.esperar("vitral: busca: Configurações", limite)?;
    let (jx, jy, _, _) = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
    let tela = |sessao: &mut Sessao, nome: &str| {
        let prefixo = format!("configuracoes: tela {nome}");
        sessao
            .esperar_linha(&format!("a tela {nome} das configurações"), limite, |l| {
                l.starts_with(&prefixo)
            })
            .map(|linha| TelaDoInstalador {
                linha,
                origem: (jx, jy),
            })
    };
    let aparencia = tela(sessao, "aparencia;")?;
    sessao.esperar("vitral: configuracoes pronto", limite)?;
    std::thread::sleep(Duration::from_millis(300));
    for (opcao, escuro) in [("escuro", true), ("claro", false)] {
        let (x, y) = aparencia.lugar(opcao)?;
        qmp.tocar(x, y, largura, altura)?;
        let faltam = std::cell::RefCell::new(vec![
            format!("calculadora: tema {opcao}"),
            format!("configuracoes: tema {opcao}"),
        ]);
        sessao.esperar_linha(&format!("os apps no tema {opcao}"), limite, |l| {
            let mut faltam = faltam.borrow_mut();
            faltam.retain(|f| !l.contains(f.as_str()));
            faltam.is_empty()
        })?;
        let cores = tema_do_vitral(sessao, limite)?;
        if cores.escuro != escuro {
            return Err(format!("as Configurações não trocaram para o tema {opcao}"));
        }
        qmp.esperar_cor(
            &caminhos::saida().join("captura.ppm"),
            4,
            altura as usize - 2,
            cores.barra,
            Duration::from_secs(5),
        )
        .map_err(|e| format!("a barra não ficou com o tema {opcao}: {e}"))?;
    }
    // A escala de 150%: a barra fica mais alta, a janela desce (a barra de
    // título cresce) e os apps refazem as medidas; depois volta a 100%.
    let mut aparencia = aparencia;
    for escala in [150, 100] {
        let (x, y) = aparencia.lugar(&format!("escala{escala}"))?;
        qmp.tocar(x, y, largura, altura)?;
        // Numa espera só, porque as linhas dos dois apps chegam em qualquer
        // ordem: o aviso de cada app e a tela nova das Configurações.
        let faltam = std::cell::RefCell::new(vec![
            format!("calculadora: tema claro, escala {escala}%"),
            format!("configuracoes: tema claro, escala {escala}%"),
        ]);
        let tela_nova = std::cell::RefCell::new(None);
        let fim = format!("escala={escala}");
        sessao.esperar_linha(&format!("os apps na escala {escala}%"), limite, |l| {
            let mut faltam = faltam.borrow_mut();
            faltam.retain(|f| !l.contains(f.as_str()));
            if l.starts_with("configuracoes: tela aparencia;") && l.ends_with(&fim) {
                *tela_nova.borrow_mut() = Some(l.to_string());
            }
            faltam.is_empty() && tela_nova.borrow().is_some()
        })?;
        let cores = tema_do_vitral(sessao, limite)?;
        if cores.escala != escala {
            return Err(format!("a escala não ficou em {escala}%"));
        }
        // A barra de título cresce com a escala, e a janela desce junto.
        let (nx, ny, _, _) = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
        let esperado = (30 * escala as i32 + 50) / 100 + 1;
        if ny != esperado {
            return Err(format!(
                "na escala {escala}%, a janela das Configurações devia começar em y={esperado} e começou em {ny}"
            ));
        }
        aparencia = TelaDoInstalador {
            linha: tela_nova.into_inner().expect("a tela chegou"),
            origem: (nx, ny),
        };
        std::thread::sleep(Duration::from_millis(500));
        // Um ponto da barra, logo abaixo da linha de cima dela.
        let barra = (40 * escala as i32 + 50) / 100;
        qmp.captura(&caminhos::saida().join("captura.ppm"))?
            .confere(2, (altura - barra + 4) as usize, cores.barra)
            .map_err(|e| {
                format!("a barra não ficou com {barra} pontos na escala {escala}%: {e}")
            })?;
    }
    // A resolução, na seção Tela: 1024x768 com Enter na pergunta fica;
    // 1280x800 sem resposta volta sozinha em 15 s; 1280x800 de novo, com
    // Enter, fica.
    let (x, y) = aparencia.lugar("tela")?;
    let item_tela = (x - aparencia.origem.0, y - aparencia.origem.1);
    qmp.tocar(x, y, largura, altura)?;
    let mut tela_atual = (largura, altura);
    let mut secao = tela(sessao, "tela;")?;
    for (pedida, confirma) in [
        ((1024, 768), true),
        ((1280, 800), false),
        ((1280, 800), true),
    ] {
        let (x, y) = secao.lugar(&format!("{}x{}", pedida.0, pedida.1))?;
        qmp.tocar(x, y, tela_atual.0, tela_atual.1)?;
        sessao.esperar_do_vitral("a tela nova", limite, |l| {
            l == format!("vitral: tela {}x{}", pedida.0, pedida.1)
        })?;
        sessao.esperar_do_vitral("a pergunta da resolução", limite, |l| {
            l.starts_with(&format!(
                "vitral: confirmar a resolução {}x{}",
                pedida.0, pedida.1
            ))
        })?;
        let antes = tela_atual;
        if confirma {
            std::thread::sleep(Duration::from_millis(300));
            qmp.tecla("ret")?;
            sessao.esperar_do_vitral("a resolução mantida", limite, |l| {
                l == format!("vitral: resolução {}x{} mantida", pedida.0, pedida.1)
            })?;
            tela_atual = pedida;
        } else {
            sessao.esperar_do_vitral("a volta sozinha", Duration::from_secs(30), |l| {
                l == "vitral: ninguém confirmou a resolução"
            })?;
            sessao.esperar_do_vitral("a tela de antes", limite, |l| {
                l == format!("vitral: tela {}x{}", antes.0, antes.1)
            })?;
        }
        // O último lugar das Configurações (a janela muda com a tela); um
        // toque na seção Tela faz o app se desenhar de novo e dizer onde
        // ficou cada resolução.
        let mut origem = None;
        while let Ok((nx, ny, _, _)) =
            janela_do_vitral(sessao, "configuracoes", "em", Duration::from_millis(1500))
        {
            origem = Some((nx, ny));
        }
        let origem = origem.ok_or("as Configurações não mudaram de lugar com a tela nova")?;
        qmp.tocar(
            origem.0 + item_tela.0,
            origem.1 + item_tela.1,
            tela_atual.0,
            tela_atual.1,
        )?;
        let linha = sessao.esperar_linha("as Configurações na tela nova", limite, |l| {
            l.starts_with("configuracoes: tela tela;")
        })?;
        secao = TelaDoInstalador { linha, origem };
        std::thread::sleep(Duration::from_millis(500));
        let c = qmp.captura(&caminhos::saida().join("captura.ppm"))?;
        if (c.largura as i32, c.altura as i32) != tela_atual {
            return Err(format!(
                "a captura tem {}x{} e a tela devia ter {}x{}",
                c.largura, c.altura, tela_atual.0, tela_atual.1
            ));
        }
    }
    // Os monitores: liga o segundo, leva as Configurações para lá com
    // Super+Shift+Direita (já estão na ponta do trilho), traz de volta com
    // Super+Shift+Esquerda e desliga o segundo.
    let origem = secao.origem;
    let item = |secao: &TelaDoInstalador, nome: &str| -> Result<(i32, i32), String> {
        let (x, y) = secao.lugar(nome)?;
        Ok((x - secao.origem.0, y - secao.origem.1))
    };
    let item_monitores = item(&secao, "monitores")?;
    qmp.tocar(
        origem.0 + item_monitores.0,
        origem.1 + item_monitores.1,
        tela_atual.0,
        tela_atual.1,
    )?;
    let linha = sessao.esperar_linha("os monitores nas Configurações", limite, |l| {
        l.starts_with("configuracoes: tela monitores;")
    })?;
    let monitores = TelaDoInstalador { linha, origem };
    let (x, y) = monitores.lugar("monitor2-1280x800")?;
    qmp.tocar(x, y, tela_atual.0, tela_atual.1)?;
    sessao.esperar_do_vitral("os dois monitores", limite, |l| {
        l == "vitral: monitores: 1280x800 em 0,0; 1280x800 em 1280,0"
    })?;
    sessao.esperar_do_vitral("o segundo monitor ligado", limite, |l| {
        l == "vitral: monitor 2 ligado em 1280x800"
    })?;
    let total = (2 * tela_atual.0, tela_atual.1);
    std::thread::sleep(Duration::from_millis(500));
    qmp.atalho(&["meta_l", "shift", "right"])?;
    sessao.esperar_do_vitral("as Configurações no monitor 2", limite, |l| {
        l == "vitral: configuracoes no monitor 2"
    })?;
    let (nx, ny, nl, na) = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
    if nx < tela_atual.0 {
        return Err(format!(
            "as Configurações deviam estar no monitor 2 (x de {} em diante), e estão em {nx},{ny}",
            tela_atual.0
        ));
    }
    std::thread::sleep(Duration::from_millis(800));
    // A barra de título das Configurações aparece no segundo monitor, na
    // cor do tema claro.
    let c = qmp.captura_da_saida(&caminhos::saida().join("captura.ppm"), 1)?;
    if (c.largura as i32, c.altura as i32) != tela_atual {
        return Err(format!(
            "a captura do monitor 2 tem {}x{} e devia ter {}x{}",
            c.largura, c.altura, tela_atual.0, tela_atual.1
        ));
    }
    qmp.esperar_cor_da_saida(
        &caminhos::saida().join("captura.ppm"),
        Some(1),
        (nx - tela_atual.0 + 300) as usize,
        (ny - 15) as usize,
        0xe6e9ed,
        Duration::from_secs(5),
    )?;
    let _ = (nl, na);
    qmp.atalho(&["meta_l", "shift", "left"])?;
    sessao.esperar_do_vitral("as Configurações de volta no monitor 1", limite, |l| {
        l == "vitral: configuracoes no monitor 1"
    })?;
    // O marco da Etapa 12e: a calculadora vai para o segundo monitor
    // arrastada pela barra de título, e volta com Super+Shift+Esquerda (a
    // segunda vez devolve a coluna para antes das Configurações).
    // A calculadora fica à esquerda das Configurações, na mesma altura.
    let (nx, ny, _, _) = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
    let (cx, cy, cl) = (1, ny, nx - 2);
    let titulo = (cx + cl / 2, cy - 15);
    qmp.arrastar(
        titulo,
        (tela_atual.0 + tela_atual.0 / 2, tela_atual.1 / 2),
        total.0,
        total.1,
    )?;
    sessao.esperar_do_vitral("a calculadora no monitor 2", limite, |l| {
        l == "vitral: calculadora no monitor 2"
    })?;
    let (cx, cy, _, _) = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if cx < tela_atual.0 {
        return Err(format!(
            "a calculadora devia estar no monitor 2, e está em {cx},{cy}"
        ));
    }
    qmp.esperar_cor_da_saida(
        &caminhos::saida().join("captura.ppm"),
        Some(1),
        (cx - tela_atual.0 + 200) as usize,
        (cy - 15) as usize,
        0xe6e9ed,
        Duration::from_secs(5),
    )?;
    qmp.atalho(&["meta_l", "shift", "left"])?;
    sessao.esperar_do_vitral("a calculadora de volta no monitor 1", limite, |l| {
        l == "vitral: calculadora no monitor 1"
    })?;
    std::thread::sleep(Duration::from_millis(300));
    qmp.atalho(&["meta_l", "shift", "left"])?;
    std::thread::sleep(Duration::from_millis(500));
    let mut configuracoes = None;
    while let Ok(lugar) =
        janela_do_vitral(sessao, "configuracoes", "em", Duration::from_millis(1500))
    {
        configuracoes = Some(lugar);
    }
    let (nx, ny, _, _) = configuracoes.ok_or("não achei onde as Configurações estão")?;
    let origem = (nx, ny);
    qmp.tocar(
        origem.0 + item_monitores.0,
        origem.1 + item_monitores.1,
        total.0,
        total.1,
    )?;
    let linha = sessao.esperar_linha("os monitores de novo", limite, |l| {
        l.starts_with("configuracoes: tela monitores;")
    })?;
    let monitores = TelaDoInstalador { linha, origem };
    let (x, y) = monitores.lugar("desligar2")?;
    qmp.tocar(x, y, total.0, total.1)?;
    sessao.esperar_do_vitral("o segundo monitor desligado", limite, |l| {
        l == "vitral: monitor 2 desligado"
    })?;
    std::thread::sleep(Duration::from_millis(500));
    let c = qmp.captura(&caminhos::saida().join("captura.ppm"))?;
    if (c.largura as i32, c.altura as i32) != tela_atual {
        return Err(format!(
            "com um monitor, a captura tem {}x{} e devia ter {}x{}",
            c.largura, c.altura, tela_atual.0, tela_atual.1
        ));
    }
    // As Configurações não mudam de lugar ao desligar o segundo monitor:
    // um toque na Aparência traz as medidas de lá.
    let item_aparencia = item(&secao, "aparencia")?;
    qmp.tocar(
        origem.0 + item_aparencia.0,
        origem.1 + item_aparencia.1,
        tela_atual.0,
        tela_atual.1,
    )?;
    let linha = sessao.esperar_linha("a Aparência de novo", limite, |l| {
        l.starts_with("configuracoes: tela aparencia;")
    })?;
    let aparencia = TelaDoInstalador { linha, origem };
    // O "Reduzir movimento" ficou ligado pela busca: a Acessibilidade mostra
    // ligado, e um toque desliga.
    let (x, y) = aparencia.lugar("acessibilidade")?;
    qmp.tocar(x, y, largura, altura)?;
    let acessibilidade = tela(sessao, "acessibilidade (reduzir ligado);")?;
    let (x, y) = acessibilidade.lugar("reduzir")?;
    qmp.tocar(x, y, largura, altura)?;
    // O app redesenha antes ou depois do vitral escrever a troca: espera a
    // tela primeiro, porque as linhas do vitral ficam guardadas.
    tela(sessao, "acessibilidade (reduzir desligado);")?;
    sessao.esperar_do_vitral("o reduzir movimento desligado", limite, |l| {
        l == "vitral: reduzir movimento desligado"
    })?;
    // O modo clássico (Etapa 15b), pela Aparência.
    let (x, y) = acessibilidade.lugar("aparencia")?;
    qmp.tocar(x, y, largura, altura)?;
    let aparencia = tela(sessao, "aparencia;")?;
    // A cor de destaque (Etapa 15b): roxo, e a listra da janela em foco (as
    // Configurações, no alto do trilho) fica roxa; depois volta o azul-maré.
    let (x, y) = aparencia.lugar("destaque-roxo")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("a cor de destaque roxa", limite, |l| {
        l == "vitral: cor de destaque roxo"
    })?;
    std::thread::sleep(Duration::from_millis(1500));
    let (jx, jy) = aparencia.origem;
    let captura = qmp.captura(&caminhos::saida().join("destaque-roxo.ppm"))?;
    captura
        // A barra de título tem 30 pontos (a escala aqui é 100%), e a listra,
        // os 3 de cima.
        .confere((jx + 200) as usize, (jy - 29) as usize, 0x7438cc)
        .map_err(|e| format!("a listra da janela em foco devia ficar roxa: {e}"))?;
    let (x, y) = aparencia.lugar("destaque-mare")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("o azul-maré de volta", limite, |l| {
        l == "vitral: cor de destaque mare"
    })?;
    testar_modo_classico(sessao, qmp, (largura, altura), aparencia, limite)?;
    qmp.atalho(&["alt", "f4"])?;
    sessao.esperar("vitral: configuracoes saiu", limite)?;
    Ok(())
}

/// A última tela que as Configurações escreveram (a janela muda de tamanho,
/// e o app se desenha de novo), com a origem na área da janela.
fn ultima_tela_das_configuracoes(
    sessao: &mut Sessao,
    nome: &str,
    origem: (i32, i32),
    limite: Duration,
) -> Result<TelaDoInstalador, String> {
    let prefixo = format!("configuracoes: tela {nome}");
    let mut linha =
        sessao.esperar_linha(&format!("a tela {nome} das configurações"), limite, |l| {
            l.starts_with(&prefixo)
        })?;
    while let Ok(outra) = sessao.esperar_linha("outra tela", Duration::from_millis(1500), |l| {
        l.starts_with(&prefixo)
    }) {
        linha = outra;
    }
    Ok(TelaDoInstalador { linha, origem })
}

/// O marco da Etapa 15b: na Aparência, o modo clássico deixa as janelas
/// abertas soltas, em cascata, uma sobre a outra; a calculadora muda de
/// lugar pela barra de título e de tamanho pelo canto; o terminal abre pelo
/// ícone da área de trabalho; a dock troca a barra; e Ilhas e Trilho volta
/// com as janelas no trilho.
fn testar_modo_classico(
    sessao: &mut Sessao,
    qmp: &mut crate::qmp::Qmp,
    (largura, altura): (i32, i32),
    aparencia: TelaDoInstalador,
    limite: Duration,
) -> Result<(), String> {
    let (x, y) = aparencia.lugar("classico")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("o modo clássico", limite, |l| {
        l == "vitral: área de trabalho clássica, com a barra"
    })?;
    let (cx, cy, cl, ca) = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    let (nx, ny, nl, na) = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
    let classico = sessao.esperar_do_vitral("os ícones e a barra", limite, |l| {
        l.starts_with("vitral: clássico: ícones ") && l.contains(" | barra ")
    })?;
    let classico = TelaDoInstalador {
        linha: classico,
        origem: (0, 0),
    };
    classico.lugar("configuracoes")?;
    let sobrepostas = cx < nx + nl && nx < cx + cl && cy < ny + na && ny < cy + ca;
    if !sobrepostas {
        return Err(format!(
            "no modo clássico, as janelas deviam se sobrepor: calculadora {cx},{cy} {cl}x{ca}, configurações {nx},{ny} {nl}x{na}"
        ));
    }
    std::thread::sleep(Duration::from_millis(800));
    let _ = qmp.captura(&caminhos::saida().join("classico-barra.ppm"))?;

    // A calculadora muda de lugar pela barra de título (a ponta esquerda
    // dela não fica embaixo das Configurações). No meio do arraste ela fica
    // translúcida, e a parte de baixo balança.
    qmp.arrastar_sem_soltar(
        (cx + 12, cy - 15),
        (cx + 12 + 300, cy - 15 + 40),
        largura,
        altura,
    )?;
    sessao.esperar_do_vitral("a calculadora arrastada", limite, |l| {
        l.starts_with("vitral: calculadora arrastada: translúcida, ")
    })?;
    // O vitral ainda pode estar andando com a janela (o QEMU é lento).
    std::thread::sleep(Duration::from_millis(1500));
    let _ = qmp.captura(&caminhos::saida().join("classico-arrastando.ppm"))?;
    qmp.botao(false)?;
    let (mx, my, ml, ma) = janela_do_vitral(sessao, "calculadora", "movida para", limite)?;
    if (mx, my) == (cx, cy) || (ml, ma) != (cl, ca) {
        return Err(format!(
            "a calculadora devia ter ido de {cx},{cy} para outro lugar, no mesmo tamanho, e foi para {mx},{my} {ml}x{ma}"
        ));
    }
    // ... e de tamanho pelo canto.
    qmp.arrastar(
        (mx + ml - 6, my + ma - 6),
        (mx + ml - 6 + 80, my + ma - 6 + 40),
        largura,
        altura,
    )?;
    let (_, _, rl, ra) = janela_do_vitral(sessao, "calculadora", "redimensionada para", limite)?;
    if rl <= ml || ra <= ma {
        return Err(format!(
            "a calculadora devia ter crescido de {ml}x{ma}, e ficou {rl}x{ra}"
        ));
    }

    // O terminal abre pelo ícone da área de trabalho, numa janela solta.
    let (x, y) = classico.lugar("terminal")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("o ícone do terminal", limite, |l| {
        l == "vitral: ícone terminal tocado"
    })?;
    janela_do_vitral(sessao, "terminal", "em", limite)?;
    sessao.esperar("vitral: terminal pronto", limite)?;
    std::thread::sleep(Duration::from_millis(500));
    qmp.digitar("exit")?;
    qmp.tecla("ret")?;
    sessao.esperar("vitral: terminal saiu", limite)?;

    // A dock no lugar da barra, pelas Configurações: um toque na seção
    // Aparência (no lugar novo da janela) as traz para cima e faz o app se
    // desenhar de novo, dizendo onde ficou cada botão.
    let (ax, ay) = aparencia.lugar("aparencia")?;
    let secao = (ax - aparencia.origem.0, ay - aparencia.origem.1);
    qmp.tocar(nx + secao.0, ny + secao.1, largura, altura)?;
    let aparencia = ultima_tela_das_configuracoes(sessao, "aparencia;", (nx, ny), limite)?;
    let (x, y) = aparencia.lugar("dock")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("a dock", limite, |l| {
        l == "vitral: área de trabalho clássica, com a dock"
    })?;
    let dock = sessao.esperar_do_vitral("os itens da dock", limite, |l| {
        l.starts_with("vitral: clássico: ícones ") && l.contains(" | dock ")
    })?;
    let dock = TelaDoInstalador {
        linha: dock,
        origem: (0, 0),
    };
    std::thread::sleep(Duration::from_millis(800));
    let _ = qmp.captura(&caminhos::saida().join("classico-dock.ppm"))?;
    // A calculadora vem para a frente pela dock, e as Configurações também.
    let (x, y) = dock.lugar("calculadora*")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("a calculadora pela dock", limite, |l| {
        l == "vitral: dock: calculadora"
    })?;
    let (x, y) = dock.lugar("configuracoes*")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("as Configurações pela dock", limite, |l| {
        l == "vitral: dock: configuracoes"
    })?;
    std::thread::sleep(Duration::from_millis(300));

    // De volta a Ilhas e Trilho: as duas janelas no trilho.
    let (x, y) = aparencia.lugar("ilhas")?;
    qmp.tocar(x, y, largura, altura)?;
    sessao.esperar_do_vitral("Ilhas e Trilho de volta", limite, |l| {
        l == "vitral: área de trabalho Ilhas e Trilho"
    })?;
    let trilho = trilho_do_vitral(sessao, 1, limite)?;
    if !(trilho.contains("calculadora") && trilho.contains("configuracoes")) {
        return Err(format!(
            "de volta a Ilhas e Trilho, as duas janelas deviam estar no trilho: {trilho}"
        ));
    }
    Ok(())
}

/// A partida 2b (Etapas 10 e 12): a área de trabalho no virtio-gpu, com o
/// toque do tablet e o teclado virtio. O `farol` abre a área de trabalho no
/// boot, na tela de entrada: uma senha errada é recusada, e a certa entra.
/// A calculadora abre pelo menu e faz contas pelo toque e pelas setas; a
/// janela muda de lugar arrastando a barra de título e de tamanho pelo
/// canto, e a calculadora se arruma no tamanho novo; o terminal abre pelo
/// menu Início, roda com a conta de quem entrou e fecha com `exit`; Alt+F4
/// fecha a calculadora e "Sair" volta à tela de entrada.
fn testar_graficos(sessao: &mut Sessao) -> Result<(), String> {
    use crate::qmp::Captura;
    let limite = Duration::from_secs(30);
    let mut qmp = sessao.qmp()?;
    let captura = |qmp: &mut crate::qmp::Qmp| -> Result<Captura, String> {
        qmp.captura(&caminhos::saida().join("captura.ppm"))
    };
    let (largura, altura) = tamanho_da_tela(sessao, limite)?;
    // A Etapa 12e: o tema começa claro, e o botão Entrar tem o azul-maré.
    let claro = tema_do_vitral(sessao, limite)?;
    if claro.escuro {
        return Err("o vitral não começou com o tema claro".into());
    }
    let entrada = TelaDeEntrada::esperar(sessao, limite)?;
    let botao_entrar = |c: &Captura, entrada: &TelaDeEntrada| -> Result<(), String> {
        let (x, y) = entrada.lugar("entrar")?;
        c.confere(x as usize - 150, y as usize, claro.destaque)
    };
    std::thread::sleep(Duration::from_millis(500));
    botao_entrar(&captura(&mut qmp)?, &entrada)
        .map_err(|e| format!("a tela de entrada não apareceu: {e}"))?;

    // Pelo toque: o usuário, uma senha errada (recusada, com espera de um
    // segundo) e a certa.
    let (ux, uy) = entrada.lugar("usuario")?;
    let (sx, sy) = entrada.lugar("senha")?;
    let (ex, ey) = entrada.lugar("entrar")?;
    qmp.tocar(ux, uy, largura, altura)?;
    qmp.digitar(USUARIO)?;
    qmp.tocar(sx, sy, largura, altura)?;
    qmp.digitar("errada")?;
    qmp.tocar(ex, ey, largura, altura)?;
    sessao.esperar("vitral: usuário ou senha errados", limite)?;
    std::thread::sleep(Duration::from_millis(1200));
    qmp.digitar(SENHA)?;
    qmp.tocar(ex, ey, largura, altura)?;
    sessao.esperar(&format!("vitral: {USUARIO} entrou"), limite)?;
    sessao.esperar("vitral: área de trabalho pronta", limite)?;

    let (teclas, (jx, jy, jl, ja)) = abrir_calculadora(sessao, &mut qmp, limite)?;
    std::thread::sleep(Duration::from_millis(500));
    let c = captura(&mut qmp)?;
    let (ix, iy) = teclas.tecla("igual")?;
    c.confere(ix as usize - 60, iy as usize, 0xe32636)
        .map_err(|e| format!("a tecla = não apareceu vermelha: {e}"))?;
    c.confere(4, altura as usize - 2, claro.barra)
        .map_err(|e| format!("a barra de tarefas não apareceu: {e}"))?;
    c.confere(jx as usize + 5, jy as usize - 15, claro.titulo)
        .map_err(|e| format!("a barra de título da janela em foco não apareceu: {e}"))?;

    // Toque: 7 + 8 =.
    for nome in ["7", "mais", "8", "igual"] {
        let (x, y) = teclas.tecla(nome)?;
        qmp.tocar(x, y, largura, altura)?;
    }
    sessao.esperar("calculadora: 7+8 = 15", limite)?;
    // Setas e Enter: a primeira seta mostra o foco no 7; à direita, o 8 e
    // Enter; mais duas à direita, o × e Enter; três à esquerda, o 7 e Enter;
    // e o = do teclado.
    for codigo in [
        "right", "right", "ret", "right", "right", "ret", "left", "left", "left", "ret", "equal",
    ] {
        qmp.tecla(codigo)?;
    }
    sessao.esperar_linha("a conta 8×7 = 56", limite, |l| {
        l.starts_with("calculadora: 8") && l.ends_with("7 = 56")
    })?;

    // O trilho (Etapa 12b): a calculadora abre numa coluna de 1/3 à
    // esquerda. Super+R passa para 1/2, e as teclas vão junto.
    let terco = largura / 3;
    let metade = largura / 2;
    if (jx, jy, jl) != (1, 31, terco - 2) {
        // A barra de título tem 30 pontos, e a borda, 1.
        return Err(format!(
            "a calculadora devia abrir em 1,31 com {} de largura e abriu em {jx},{jy} com {jl}",
            terco - 2
        ));
    }
    qmp.atalho(&["meta_l", "r"])?;
    sessao.esperar("vitral: calculadora na coluna de 1/2", limite)?;
    let (mx, my, ml, ma) = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if (mx, my, ml, ma) != (jx, jy, metade - 2, ja) {
        return Err(format!(
            "com Super+R a janela devia ficar com {}x{ja} e ficou em {mx},{my} com {ml}x{ma}",
            metade - 2
        ));
    }
    let maiores = Teclas::esperar(sessao, (mx, my), limite)?;
    for nome in ["AC", "2", "mais", "2", "igual"] {
        let (x, y) = maiores.tecla(nome)?;
        qmp.tocar(x, y, largura, altura)?;
    }
    sessao.esperar("calculadora: 2+2 = 4", limite)?;

    // O canto de baixo à direita, 240 pontos para a esquerda: o tamanho
    // fixo mais perto é 1/3 de novo.
    let canto = (mx + ml - 4, my + ma - 4);
    qmp.arrastar(canto, (canto.0 - 240, canto.1 - 40), largura, altura)?;
    sessao.esperar("vitral: calculadora na coluna de 1/3", limite)?;
    let (rx, ry, rl, _) = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if rl != terco - 2 {
        return Err(format!(
            "pelo canto, a janela devia voltar a {} de largura e ficou com {rl}",
            terco - 2
        ));
    }
    let menores = Teclas::esperar(sessao, (rx, ry), limite)?;
    for nome in ["AC", "3", "vezes", "3", "igual"] {
        let (x, y) = menores.tecla(nome)?;
        qmp.tocar(x, y, largura, altura)?;
    }
    sessao.esperar_linha("a conta 3×3 = 9", limite, |l| {
        l.starts_with("calculadora: 3") && l.ends_with("3 = 9")
    })?;

    // O menu Início abre o terminal (o primeiro item). O menu tem os quatro
    // apps (Terminal, Calculadora, Configurações e Loja), "Desligar" e
    // "Sair".
    qmp.tocar(60, altura - 20, largura, altura)?;
    let menu_y = altura - 40 - (6 * 36 + 16);
    qmp.tocar(130, menu_y + 8 + 18, largura, altura)?;
    janela_do_vitral(sessao, "terminal", "em", limite)?;
    sessao.esperar("terminal: pronto", limite)?;
    // O terminal entra à direita da calculadora, lado a lado, sem nenhum
    // redimensionamento.
    let lado_a_lado = format!("calculadora 0+{terco}, terminal {terco}+{metade}");
    conferir_trilho(sessao, 1, &lado_a_lado, limite)?;
    // Pelo teclado, Super+Shift+PgDn leva o terminal para uma ilha nova, e a
    // tela vai junto.
    qmp.atalho(&["meta_l", "shift", "pgdn"])?;
    sessao.esperar("vitral: terminal levada para a Ilha 2", limite)?;
    conferir_trilho(sessao, 2, &format!("terminal 0+{metade}"), limite)?;
    let (tx, ty, _, _) = janela_do_vitral(sessao, "terminal", "em", limite)?;
    // O terminal entra na ilha nova deslizando de baixo (o nível leve).
    sessao.esperar("vitral: animação de 1 janela(s)", limite)?;
    // Pelo toque, arrastar a barra de título até o botão da Ilha 1 na barra
    // o traz de volta, no fim do trilho de lá.
    let ilha_1 = (4 + 112 + 8 + 15, altura - 20);
    qmp.arrastar((tx + 60, ty - 15), ilha_1, largura, altura)?;
    sessao.esperar("vitral: terminal levada para a Ilha 1", limite)?;
    conferir_trilho(sessao, 1, &lado_a_lado, limite)?;
    janela_do_vitral(sessao, "terminal", "em", limite)?;
    // A camada flutuante: Super+F tira o terminal do trilho (a calculadora
    // fica sozinha nele), a janela flutuante vai junto com o dedo, e Super+F
    // a devolve ao trilho, de novo ao lado da calculadora.
    qmp.atalho(&["meta_l", "f"])?;
    sessao.esperar("vitral: terminal flutuante", limite)?;
    let (fx, fy, _, _) = janela_do_vitral(sessao, "terminal", "em", limite)?;
    conferir_trilho(sessao, 1, &format!("calculadora 0+{terco}"), limite)?;
    qmp.arrastar((fx + 60, fy - 15), (fx + 160, fy + 25), largura, altura)?;
    let (gx, gy, _, _) = janela_do_vitral(sessao, "terminal", "movida para", limite)?;
    if (gx, gy) != (fx + 100, fy + 40) {
        return Err(format!(
            "a janela flutuante devia ir para {},{} e foi para {gx},{gy}",
            fx + 100,
            fy + 40
        ));
    }
    qmp.atalho(&["meta_l", "f"])?;
    sessao.esperar("vitral: terminal no trilho", limite)?;
    conferir_trilho(sessao, 1, &lado_a_lado, limite)?;
    // A busca: a tecla do sistema sozinha abre; "calc" acha a calculadora
    // aberta, e "termnal", com uma letra a menos, o terminal.
    for (digitado, achado) in [
        ("calc", "Calculadora (Ilha 1)"),
        ("reduzir", "Reduzir movimento: ligar"),
        ("termnal", "Terminal (Ilha 1)"),
    ] {
        qmp.atalho(&["meta_l"])?;
        sessao.esperar("vitral: busca aberta", limite)?;
        qmp.digitar(digitado)?;
        qmp.tecla("ret")?;
        sessao.esperar(&format!("vitral: busca: {achado}"), limite)?;
    }
    sessao.esperar_do_vitral("o reduzir movimento", limite, |l| {
        l == "vitral: reduzir movimento ligado"
    })?;
    // O tema escuro pela busca: os apps abertos trocam junto e a barra muda
    // de cor; depois volta ao claro, que fica guardado para as próximas
    // partidas.
    for (digitado, achado, apps_escuro) in [
        ("tema escuro", "Tema escuro", true),
        ("modo claro", "Tema claro", false),
    ] {
        qmp.atalho(&["meta_l"])?;
        sessao.esperar("vitral: busca aberta", limite)?;
        qmp.digitar(digitado)?;
        qmp.tecla("ret")?;
        sessao.esperar(&format!("vitral: busca: {achado}"), limite)?;
        // Os dois apps avisam em qualquer ordem, e a linha do vitral fica
        // guardada enquanto isso.
        let nome = if apps_escuro { "escuro" } else { "claro" };
        let faltam = std::cell::RefCell::new(vec![
            format!("calculadora: tema {nome}"),
            format!("terminal: tema {nome}"),
        ]);
        sessao.esperar_linha(&format!("os apps no tema {nome}"), limite, |l| {
            let mut faltam = faltam.borrow_mut();
            faltam.retain(|f| !l.contains(f.as_str()));
            faltam.is_empty()
        })?;
        let cores = tema_do_vitral(sessao, limite)?;
        if cores.escuro != apps_escuro {
            return Err(format!("\"{achado}\" não trocou o tema"));
        }
        qmp.esperar_cor(
            &caminhos::saida().join("captura.ppm"),
            4,
            altura as usize - 2,
            cores.barra,
            Duration::from_secs(5),
        )
        .map_err(|e| format!("a barra não ficou com o tema {nome}: {e}"))?;
    }
    std::thread::sleep(Duration::from_millis(500));
    qmp.digitar("diz ola-do-terminal")?;
    qmp.tecla("ret")?;
    sessao.esperar("terminal| ola-do-terminal", limite)?;
    // O terminal roda com a conta de quem entrou, não com a raiz.
    qmp.digitar("quem")?;
    qmp.tecla("ret")?;
    sessao.esperar_linha("o quem no terminal", limite, |l| {
        l.starts_with("terminal| ") && l.contains(USUARIO) && !l.contains('$')
    })?;
    // Uma senha digitada no terminal não aparece: nem na tela, nem nas
    // linhas que o terminal escreve nos erros.
    qmp.digitar("senha")?;
    qmp.tecla("ret")?;
    std::thread::sleep(Duration::from_millis(500));
    qmp.digitar("segredo-errado")?;
    qmp.tecla("ret")?;
    let pergunta = sessao.esperar_linha("a pergunta da senha no terminal", limite, |l| {
        l.starts_with("terminal| senha atual:")
    })?;
    if pergunta.contains("segredo") {
        return Err(format!("o terminal mostrou a senha: {pergunta}"));
    }
    sessao.esperar("terminal| senha: a senha atual está errada", limite)?;
    qmp.digitar("exit")?;
    qmp.tecla("ret")?;
    sessao.esperar("vitral: terminal saiu", limite)?;
    testar_configuracoes(sessao, &mut qmp, (largura, altura), limite)?;

    // A calculadora volta ao foco; Alt+F4 a fecha e "Sair" volta à tela de
    // entrada.
    let entrada = sair_do_vitral(sessao, &mut qmp, limite)?;
    std::thread::sleep(Duration::from_millis(500));
    botao_entrar(&captura(&mut qmp)?, &entrada)
        .map_err(|e| format!("a tela de entrada não voltou depois de Sair: {e}"))?;
    // O login do console, que espera desde o boot, segue pela serial.
    sessao.comando(USUARIO)?;
    sessao.comando(SENHA)?;
    sessao.esperar(&format!("Olá, {USUARIO}."), limite)?;
    sessao.esperar("mare: o shell do Upaon", limite)?;
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando("quem")?;
    sessao.esperar_linha("o shell do console", limite, |l| {
        l.contains("upaon") && !l.contains('$')
    })?;
    Ok(())
}

/// Liga a Edição Móvel no disco para a partida seguinte: o shell do console
/// (já com a conta de teste) escreve `/config/edicao.toml`.
fn preparar_edicao_movel(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    sessao.comando("diz edicao = movel > /usuarios/upaon/edicao.toml")?;
    std::thread::sleep(Duration::from_millis(300));
    elevar(
        sessao,
        "copia /usuarios/upaon/edicao.toml /config/edicao.toml",
        true,
    )?;
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando("mostra /config/edicao.toml")?;
    sessao.esperar_linha("a Edição Móvel ligada no disco", limite, |l| {
        l.trim() == "edicao = movel"
    })?;
    // Etapa 15: o modo desenvolvedor, ligado e com a chave do app que o
    // teste criou com o SDK. Na partida 2p, o farol instala o app do disco
    // do desenvolvedor, e a tela inicial o abre.
    sessao.comando("upa desenvolvedor ligar")?;
    sessao.esperar("upa: só a raiz muda o sistema", limite)?;
    elevar(sessao, "upa desenvolvedor ligar", false)?;
    sessao.esperar("Modo desenvolvedor ligado.", limite)?;
    let (nome, chave) = crate::sdk::chave_do_teste()?;
    elevar(
        sessao,
        &format!("upa desenvolvedor confiar {nome} {chave}"),
        false,
    )?;
    sessao.esperar(
        &format!("Passei a aceitar os apps da chave {nome}."),
        limite,
    )?;
    sessao.comando("upa desenvolvedor")?;
    sessao.esperar_linha("a chave confiável", limite, |l| {
        l.trim_start().starts_with(&nome) && l.contains(&chave)
    })?;
    Ok(())
}

/// O app que o teste cria com o `upaon-sdk novo` e instala pelo `upa`.
pub const APP_DO_SDK: &str = "ola-sdk";

/// A partida 2p (Etapa 13, parte 1): a Edição Móvel numa tela em pé de
/// 720x1440. Na tela inicial, um toque abre a calculadora na tela toda; a
/// conta sai pelo toque e pelo teclado na tela ("x", "3", Enter); a pílula
/// volta para a tela inicial, e o "×" do app aberto o fecha. No fim, o
/// shell do console apaga `/config/edicao.toml`, para as outras partidas.
fn testar_movel(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    sessao.esperar_inicio()?;
    // O farol instala o app do disco do desenvolvedor antes da área de
    // trabalho abrir.
    sessao.esperar(
        &format!("upa: modo desenvolvedor: instalei {APP_DO_SDK}"),
        Duration::from_secs(120),
    )?;
    let mut qmp = sessao.qmp()?;
    let (largura, altura) = entrar_na_area_de_trabalho(sessao, &mut qmp, limite)?;
    if (largura, altura) != (720, 1440) {
        return Err(format!(
            "a tela do celular devia ter 720x1440 e tem {largura}x{altura}"
        ));
    }
    let inicio = |sessao: &mut Sessao| -> Result<TelaDoInstalador, String> {
        let linha = sessao.esperar_do_vitral("a tela inicial do celular", limite, |l| {
            l.starts_with("vitral: móvel: tela inicial;")
        })?;
        Ok(TelaDoInstalador {
            linha,
            origem: (0, 0),
        })
    };
    let tela = inicio(sessao)?;
    std::thread::sleep(Duration::from_millis(300));
    let (x, y) = tela.lugar("calculadora")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("a calculadora na tela", limite, |l| {
        l == "vitral: móvel: calculadora na tela"
    })?;
    // A 200%: a barra de status e a de gestos têm 56 pontos cada.
    let janela = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if janela != (0, 56, 720, 1328) {
        return Err(format!(
            "a calculadora devia ocupar 0,56 720x1328 e está em {janela:?}"
        ));
    }
    let teclas = Teclas::esperar(sessao, (0, 56), limite)?;
    for nome in ["4", "mais", "5", "igual"] {
        let (x, y) = teclas.tecla(nome)?;
        qmp.tocar_com_dedo(x, y, largura, altura)?;
    }
    sessao.esperar("calculadora: 4+5 = 9", limite)?;
    std::thread::sleep(Duration::from_millis(300));
    let _ = qmp.captura(&caminhos::saida().join("movel-calculadora.ppm"))?;

    // O teclado na tela: a calculadora fica menor, acima dele.
    let (x, y) = tela.lugar("teclado")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let linha = sessao.esperar_do_vitral("o teclado na tela", limite, |l| {
        l.starts_with("vitral: teclado na tela aberto;")
    })?;
    let teclado = TelaDoInstalador {
        linha,
        origem: (0, 0),
    };
    let (_, jy, _, ja) = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if jy != 56 || ja >= 1328 {
        return Err(format!(
            "com o teclado aberto, a calculadora devia ficar menor, e está com {ja} de altura"
        ));
    }
    Teclas::esperar(sessao, (0, 56), limite)?;
    std::thread::sleep(Duration::from_millis(300));
    let c = qmp.captura(&caminhos::saida().join("movel-teclado.ppm"))?;
    if (c.largura, c.altura) != (720, 1440) {
        return Err(format!(
            "a captura do celular tem {}x{}",
            c.largura, c.altura
        ));
    }
    for nome in ["x", "3", "enter"] {
        let (x, y) = teclado.lugar(nome)?;
        qmp.tocar_com_dedo(x, y, largura, altura)?;
    }
    sessao.esperar("calculadora: 9×3 = 27", limite)?;
    let (x, y) = teclado.lugar("esconder")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("o teclado fechado", limite, |l| {
        l == "vitral: teclado na tela fechado"
    })?;

    // A pílula volta para a tela inicial, agora com a calculadora aberta.
    let (x, y) = tela.lugar("pilula")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let tela = inicio(sessao)?;
    std::thread::sleep(Duration::from_millis(300));
    let _ = qmp.captura(&caminhos::saida().join("movel-inicio.ppm"))?;
    let (x, y) = tela.lugar("fechar:calculadora")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar("vitral: calculadora saiu", limite)?;
    let tela = inicio(sessao)?;
    if tela.lugar("aberto:calculadora").is_ok() {
        return Err("a calculadora continua na lista dos abertos depois de fechar".into());
    }

    // Etapa 15: o app feito fora do repositório com o SDK, instalado pelo
    // upa, aparece na tela inicial, abre na tela toda e responde ao toque.
    let app = APP_DO_SDK;
    let (x, y) = tela.lugar(app)?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    // A linha do app primeiro: as do vitral ficam guardadas enquanto isso.
    let linha = sessao.esperar_linha("a janela do app do SDK", limite, |l| {
        l.starts_with(&format!("{app}: janela aberta;"))
    })?;
    sessao.esperar_do_vitral("o app do SDK na tela", limite, |l| {
        l == format!("vitral: móvel: {app} na tela")
    })?;
    let janela_app = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    let (x, y) = janela_app.lugar("botao")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar(&format!("{app}: toques = 1"), limite)?;
    std::thread::sleep(Duration::from_millis(300));
    let _ = qmp.captura(&caminhos::saida().join("movel-app-do-sdk.ppm"))?;

    // Etapa 15, parte 3: sem a permissão, o núcleo recusa a internet ao
    // app de fora; ele pede, a pergunta aparece, e com o sim o ping
    // responde.
    let (x, y) = janela_app.lugar("internet")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar(&format!("{app}: internet = sem permissão"), limite)?;
    let linha = sessao.esperar_do_vitral("a pergunta da permissão", limite, |l| {
        l.starts_with(&format!("vitral: pergunta de {app}: rede;"))
    })?;
    let pergunta = TelaDoInstalador {
        linha,
        origem: (0, 0),
    };
    std::thread::sleep(Duration::from_millis(300));
    let _ = qmp.captura(&caminhos::saida().join("movel-permissao.ppm"))?;
    let (x, y) = pergunta.lugar("permitir")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar(&format!("{app}: permissão rede = sim"), limite)?;
    sessao.esperar(&format!("{app}: internet = resposta em"), limite)?;
    sessao.esperar_do_vitral("a permissão guardada", limite, |l| {
        l == format!("vitral: {app} pode usar rede")
    })?;
    let (x, y) = tela.lugar("pilula")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let tela_app = inicio(sessao)?;
    let (x, y) = tela_app.lugar(&format!("fechar:{app}"))?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar(&format!("vitral: {app} saiu"), limite)?;
    let tela = inicio(sessao)?;

    // Etapa 15, a loja: o app Loja lista o ola-loja, que a conta do teste
    // publicou; um toque em Instalar pede ao vitral, que roda o upa; o app
    // aparece na tela inicial, abre e responde ao toque.
    let tela = testar_loja(sessao, &mut qmp, &tela, (largura, altura))?;

    // Parte 2: o botão de energia suspende (a tela apaga) e acorda.
    qmp.executar(r#"{"execute":"system_powerdown"}"#)?;
    sessao.esperar_do_vitral("o celular suspenso", limite, |l| l == "vitral: suspenso")?;
    std::thread::sleep(Duration::from_millis(500));
    qmp.executar(r#"{"execute":"system_powerdown"}"#)?;
    sessao.esperar_do_vitral("o celular acordado", limite, |l| l == "vitral: acordou")?;
    std::thread::sleep(Duration::from_millis(300));

    // Girar a tela pelas Configurações: a imagem fica deitada (1440x720),
    // com a barra de status na borda direita da tela em pé.
    let (x, y) = tela.lugar("configuracoes")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("as Configurações na tela", limite, |l| {
        l == "vitral: móvel: configuracoes na tela"
    })?;
    let linha = sessao.esperar_linha("as Configurações no celular", limite, |l| {
        l.starts_with("configuracoes: tela aparencia;")
    })?;
    let config = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    // Etapa 15: a seção Apps mostra a permissão que a pessoa deu, e o
    // interruptor a tira.
    let (x, y) = config.lugar("apps")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    // A lista tem também o app que a Loja instalou, que ainda não pediu.
    let linha = sessao.esperar_linha("a seção Apps", limite, |l| {
        l.starts_with("configuracoes: tela apps (") && l.contains(&format!("{app} rede sim"))
    })?;
    let apps = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    let (x, y) = apps.lugar(&format!("{app}-rede"))?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_linha("a permissão tirada", limite, |l| {
        l.starts_with("configuracoes: tela apps (") && l.contains(&format!("{app} rede não"))
    })?;
    sessao.esperar_do_vitral("a permissão tirada no vitral", limite, |l| {
        l == format!("vitral: {app} não pode usar rede")
    })?;

    // Etapa 15: a seção Desenvolvedor mostra o modo ligado (pelo shell, na
    // partida 2b); o interruptor desliga e liga de novo.
    let (x, y) = config.lugar("desenvolvedor")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let linha = sessao.esperar_linha("a seção Desenvolvedor", limite, |l| {
        l.starts_with("configuracoes: tela desenvolvedor (desenvolvedor ligado);")
    })?;
    let dev = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    let (x, y) = dev.lugar("desenvolvedor-chave")?;
    for estado in ["desligado", "ligado"] {
        qmp.tocar_com_dedo(x, y, largura, altura)?;
        sessao.esperar_linha("o interruptor do modo desenvolvedor", limite, |l| {
            l.starts_with(&format!(
                "configuracoes: tela desenvolvedor (desenvolvedor {estado});"
            ))
        })?;
        sessao.esperar_do_vitral("o modo desenvolvedor guardado", limite, |l| {
            l == format!("vitral: modo desenvolvedor {estado}")
        })?;
        std::thread::sleep(Duration::from_millis(300));
    }
    let (x, y) = config.lugar("tela")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let linha = sessao.esperar_linha("a seção Tela no celular", limite, |l| {
        l.starts_with("configuracoes: tela tela;")
    })?;
    let config = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    let (x, y) = config.lugar("girada")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("a tela girada", limite, |l| {
        l == "vitral: tela girada (deitada)"
    })?;
    let janela = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
    if janela != (0, 56, 1440, 608) {
        return Err(format!(
            "com a tela girada, as Configurações deviam ocupar 0,56 1440x608 e estão em {janela:?}"
        ));
    }
    std::thread::sleep(Duration::from_millis(800));
    let c = qmp.captura(&caminhos::saida().join("movel-girada.ppm"))?;
    if (c.largura, c.altura) != (720, 1440) {
        return Err(format!("a captura girada tem {}x{}", c.largura, c.altura));
    }
    // A cor da barra no tema claro (`barra=f2f3f6` no registro do vitral).
    c.confere(710, 700, 0xf2f3f6)?;
    // Na tela girada, o ponto (x, y) da imagem fica em (719 - y, x) na tela.
    // Um toque na seção Tela faz as Configurações dizerem os lugares novos.
    let (x, y) = config.lugar("tela")?;
    qmp.tocar_com_dedo(719 - y, x, largura, altura)?;
    let linha = sessao.esperar_linha("a seção Tela girada", limite, |l| {
        l.starts_with("configuracoes: tela tela;")
    })?;
    let config = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    let (x, y) = config.lugar("normal")?;
    qmp.tocar_com_dedo(719 - y, x, largura, altura)?;
    sessao.esperar_do_vitral("a tela de volta em pé", limite, |l| {
        l == "vitral: tela normal (em pé)"
    })?;
    let janela = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
    if janela != (0, 56, 720, 1328) {
        return Err(format!(
            "de volta em pé, as Configurações deviam ocupar 0,56 720x1328 e estão em {janela:?}"
        ));
    }

    // O shell do console troca a Edição Móvel pela Tablet, para a partida
    // 2t.
    sessao.comando(USUARIO)?;
    sessao.comando(SENHA)?;
    sessao.esperar(&format!("Olá, {USUARIO}."), limite)?;
    sessao.esperar("mare: o shell do Upaon", limite)?;
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando("diz edicao = tablet > /usuarios/upaon/edicao.toml")?;
    std::thread::sleep(Duration::from_millis(300));
    elevar(
        sessao,
        "copia /usuarios/upaon/edicao.toml /config/edicao.toml",
        true,
    )?;
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando("mostra /config/edicao.toml")?;
    sessao.esperar_linha("a Edição Tablet ligada no disco", limite, |l| {
        l.trim() == "edicao = tablet"
    })?;
    Ok(())
}

/// A partida 2t (Etapa 14, o marco no QEMU): a Edição Tablet numa tela
/// deitada de 1280x800, a 125%. A calculadora abre pela tela inicial; o
/// botão de dividir volta para a tela inicial, e as Configurações abrem do
/// outro lado, com os dois apps rodando lado a lado (a conta sai na
/// calculadora). O divisor encaixa em 2/3; com a tela girada (em pé), um
/// app fica em cima do outro; e o botão de dividir deixa um app só.
fn testar_tablet(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    sessao.esperar_inicio()?;
    let mut qmp = sessao.qmp()?;
    let (largura, altura) = entrar_na_area_de_trabalho(sessao, &mut qmp, limite)?;
    if (largura, altura) != (1280, 800) {
        return Err(format!(
            "a tela do tablet devia ter 1280x800 e tem {largura}x{altura}"
        ));
    }
    let inicio = |sessao: &mut Sessao| -> Result<TelaDoInstalador, String> {
        let linha = sessao.esperar_do_vitral("a tela inicial do tablet", limite, |l| {
            l.starts_with("vitral: móvel: tela inicial;")
        })?;
        Ok(TelaDoInstalador {
            linha,
            origem: (0, 0),
        })
    };
    let lado_a_lado = |sessao: &mut Sessao, divisao: u32| -> Result<String, String> {
        let prefixo = format!("vitral: tablet: lado a lado ({divisao}%): ");
        sessao.esperar_do_vitral(
            &format!("os dois apps lado a lado ({divisao}%)"),
            limite,
            |l| l.starts_with(&prefixo),
        )
    };
    let tela = inicio(sessao)?;
    std::thread::sleep(Duration::from_millis(300));
    let (x, y) = tela.lugar("calculadora")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("a calculadora na tela", limite, |l| {
        l == "vitral: móvel: calculadora na tela"
    })?;
    // A 125%: a barra de status e a de gestos têm 35 pontos cada.
    let janela = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if janela != (0, 35, 1280, 730) {
        return Err(format!(
            "a calculadora devia ocupar 0,35 1280x730 e está em {janela:?}"
        ));
    }
    Teclas::esperar(sessao, (0, 35), limite)?;

    // Dividir: a tela inicial pede o outro lado, e as Configurações abrem
    // à direita.
    let (x, y) = tela.lugar("dividir")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("o pedido do outro lado", limite, |l| {
        l == "vitral: tablet: escolha o app do outro lado"
    })?;
    let tela = inicio(sessao)?;
    std::thread::sleep(Duration::from_millis(300));
    let (x, y) = tela.lugar("configuracoes")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let linha = lado_a_lado(sessao, 50)?;
    let esperado = "calculadora 0,35 632x730 | configuracoes 647,35 633x730; divisor=639,400";
    if !linha.ends_with(esperado) {
        return Err(format!(
            "os dois apps deviam ficar em \"{esperado}\": {linha}"
        ));
    }
    // A calculadora diz onde ficaram as teclas na metade esquerda, e as
    // Configurações, onde ficou cada coisa na direita.
    let teclas = Teclas::esperar(sessao, (0, 35), limite)?;
    let aparencia = ultima_tela_das_configuracoes(sessao, "aparencia;", (647, 35), limite)?;
    // A calculadora continua fazendo contas.
    for nome in ["4", "mais", "5", "igual"] {
        let (x, y) = teclas.tecla(nome)?;
        qmp.tocar_com_dedo(x, y, largura, altura)?;
    }
    sessao.esperar("calculadora: 4+5 = 9", limite)?;
    std::thread::sleep(Duration::from_millis(800));
    let _ = qmp.captura(&caminhos::saida().join("tablet-lado-a-lado.ppm"))?;

    // A tela girada (em pé): as Configurações, à direita, giram a tela pela
    // seção Tela, e um app fica em cima do outro (elas embaixo).
    let (x, y) = aparencia.lugar("tela")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let linha = sessao.esperar_linha("a seção Tela no tablet", limite, |l| {
        l.starts_with("configuracoes: tela tela;")
    })?;
    let config = TelaDoInstalador {
        linha,
        origem: (647, 35),
    };
    let (x, y) = config.lugar("girada")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    // (O registro diz "vitral: tela girada (em pé)"; a arrumação dos dois
    // apps, que vem junto, é o que o teste confere.)
    let linha = lado_a_lado(sessao, 50)?;
    if !linha.contains("calculadora 0,35 800x597 | configuracoes 0,647 800x598") {
        return Err(format!(
            "com a tela em pé, um app devia ficar em cima do outro: {linha}"
        ));
    }
    std::thread::sleep(Duration::from_millis(800));
    let c = qmp.captura(&caminhos::saida().join("tablet-em-pe.ppm"))?;
    if (c.largura, c.altura) != (1280, 800) {
        return Err(format!("a captura girada tem {}x{}", c.largura, c.altura));
    }
    // Na tela girada, o ponto (x, y) da imagem fica em (1279 - y, x) na
    // tela. Um toque na seção Tela faz as Configurações dizerem os lugares
    // novos, e "Normal" volta a tela a ficar deitada.
    let origem = (0, 647);
    let tela_em_pe = ultima_tela_das_configuracoes(sessao, "tela;", origem, limite)?;
    let (x, y) = tela_em_pe.lugar("tela")?;
    qmp.tocar_com_dedo(1279 - y, x, largura, altura)?;
    let linha = sessao.esperar_linha("a seção Tela com a tela em pé", limite, |l| {
        l.starts_with("configuracoes: tela tela;")
    })?;
    let config = TelaDoInstalador { linha, origem };
    let (x, y) = config.lugar("normal")?;
    qmp.tocar_com_dedo(1279 - y, x, largura, altura)?;
    let linha = lado_a_lado(sessao, 50)?;
    if !linha.contains("calculadora 0,35 632x730 | configuracoes 647,35 633x730") {
        return Err(format!(
            "com a tela deitada de novo, os apps deviam voltar lado a lado: {linha}"
        ));
    }

    // O divisor, arrastado até perto de 2/3, encaixa em 2/3.
    qmp.arrastar_com_dedo(
        &[(639, 400), (720, 400), (800, 400), (880, 400)],
        Duration::from_millis(60),
        largura,
        altura,
    )?;
    let linha = lado_a_lado(sessao, 67)?;
    if !linha.contains("calculadora 0,35 847x730 | configuracoes 862,35 418x730") {
        return Err(format!("com o divisor em 2/3: {linha}"));
    }

    // O botão de dividir deixa só o app em foco (as Configurações).
    let (x, y) = tela.lugar("dividir")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("um app só", limite, |l| l == "vitral: tablet: um app só")?;
    // As Configurações na tela toda, para a caneta (parte 2).
    let config = ultima_tela_das_configuracoes(sessao, "tela;", (0, 35), limite)?;
    let janela = janela_do_vitral(sessao, "configuracoes", "em", limite)?;
    if janela != (0, 35, 1280, 730) {
        return Err(format!(
            "as Configurações deviam ocupar a tela toda (0,35 1280x730) e estão em {janela:?}"
        ));
    }
    sessao.esperar_do_vitral("as Configurações na tela toda", limite, |l| {
        l == "vitral: móvel: configuracoes na tela"
    })?;
    std::thread::sleep(Duration::from_millis(800));
    let _ = qmp.captura(&caminhos::saida().join("tablet-um-app.ppm"))?;

    // A caneta (parte 2): um toque dela na seção Aparência faz o mesmo que
    // o dedo, e o registro diz a pressão (a mesa do QEMU manda a ponta
    // apertada com 127 de 255).
    let (x, y) = config.lugar("aparencia")?;
    qmp.escolher_mouse("PenPartner")?;
    qmp.tocar_com_caneta(x, y, largura, altura)?;
    let linha = sessao.esperar_do_vitral("o toque da caneta", limite, |l| {
        l.starts_with("vitral: caneta em ")
    })?;
    if !linha.ends_with(", pressão 127") {
        return Err(format!("a caneta devia tocar com a pressão 127: {linha}"));
    }
    sessao.esperar_linha("a seção Aparência pela caneta", limite, |l| {
        l.starts_with("configuracoes: tela aparencia;")
    })?;

    // O teclado acoplável (parte 2): com o teclado na tela aberto, um
    // teclado USB ligado o fecha, e o botão dele some; solto, o botão volta.
    let (x, y) = tela.lugar("teclado")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar_do_vitral("o teclado na tela aberto", limite, |l| {
        l.starts_with("vitral: teclado na tela aberto;")
    })?;
    qmp.executar(
        r#"{"execute":"device_add","arguments":{"driver":"usb-kbd","bus":"usb.0","port":"2","id":"teclado-do-tablet"}}"#,
    )?;
    sessao.esperar_do_vitral("o teclado acoplado", limite, |l| {
        l == "vitral: tablet: teclado acoplado"
    })?;
    sessao.esperar_do_vitral("o teclado na tela fechado", limite, |l| {
        l == "vitral: teclado na tela fechado"
    })?;
    std::thread::sleep(Duration::from_millis(800));
    let _ = qmp.captura(&caminhos::saida().join("tablet-teclado-acoplado.ppm"))?;
    qmp.executar(r#"{"execute":"device_del","arguments":{"id":"teclado-do-tablet"}}"#)?;
    sessao.esperar_do_vitral("o teclado solto", limite, |l| {
        l == "vitral: tablet: teclado solto"
    })?;

    // O shell do console desliga a Edição Tablet para as outras partidas.
    sessao.comando(USUARIO)?;
    sessao.comando(SENHA)?;
    sessao.esperar(&format!("Olá, {USUARIO}."), limite)?;
    sessao.esperar("mare: o shell do Upaon", limite)?;
    std::thread::sleep(Duration::from_millis(300));
    elevar(sessao, "apaga /config/edicao.toml", true)?;
    std::thread::sleep(Duration::from_millis(500));
    sessao.comando("apaga /usuarios/upaon/edicao.toml")?;
    // Para a partida 2q: uma resolução escolhida para o próximo boot que
    // ainda espera confirmação, como o vitral grava onde a troca só vale
    // depois de reiniciar (o VirtualBox, os PCs).
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando("diz resolucao = 1024x768 > /usuarios/upaon/tela.toml")?;
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando("diz confirmar_antes = 1280x800 >> /usuarios/upaon/tela.toml")?;
    std::thread::sleep(Duration::from_millis(300));
    elevar(
        sessao,
        "copia /usuarios/upaon/tela.toml /config/tela.toml",
        false,
    )?;
    std::thread::sleep(Duration::from_millis(500));
    sessao.comando("apaga /usuarios/upaon/tela.toml")?;
    // Só depois de o shell responder a um comando seguinte os dois acima
    // terminaram (numa máquina lenta, o QEMU fechava antes).
    sessao.comando("diz tablet-desligado")?;
    sessao.esperar_linha("o shell depois de apagar a Edição Tablet", limite, |l| {
        l.trim() == "tablet-desligado"
    })?;
    Ok(())
}

/// A loja no celular (Etapa 15, parte 4). Devolve a tela inicial no fim,
/// com os apps fechados.
fn testar_loja(
    sessao: &mut Sessao,
    qmp: &mut crate::qmp::Qmp,
    tela: &TelaDoInstalador,
    (largura, altura): (i32, i32),
) -> Result<TelaDoInstalador, String> {
    let limite = Duration::from_secs(30);
    let app = crate::sdk::APP_DA_LOJA;
    let inicio = |sessao: &mut Sessao| -> Result<TelaDoInstalador, String> {
        let linha = sessao.esperar_do_vitral("a tela inicial do celular", limite, |l| {
            l.starts_with("vitral: móvel: tela inicial;")
        })?;
        Ok(TelaDoInstalador {
            linha,
            origem: (0, 0),
        })
    };
    if tela.lugar(app).is_ok() {
        return Err(format!(
            "o {app} já estava na tela inicial antes de instalar"
        ));
    }
    let (x, y) = tela.lugar("loja")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let linha = sessao.esperar_linha("a Loja", Duration::from_secs(60), |l| {
        l.starts_with(&format!("loja: tela ({app} não instalado);"))
    })?;
    sessao.esperar_do_vitral("a Loja na tela", limite, |l| {
        l == "vitral: móvel: loja na tela"
    })?;
    let loja = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    std::thread::sleep(Duration::from_millis(300));
    let _ = qmp.captura(&caminhos::saida().join("movel-loja.ppm"))?;
    let (x, y) = loja.lugar(app)?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar(&format!("loja: instalando {app}"), limite)?;
    sessao.esperar(
        &format!("upa: loja: instalei {app}"),
        Duration::from_secs(180),
    )?;
    sessao.esperar(&format!("loja: {app} instalado"), limite)?;
    sessao.esperar_linha("a Loja depois de instalar", Duration::from_secs(60), |l| {
        l.starts_with(&format!("loja: tela ({app} instalado);"))
    })?;
    sessao.esperar_do_vitral("o pedido da loja no vitral", limite, |l| {
        l == format!("vitral: loja: instalar {app} terminou")
    })?;
    std::thread::sleep(Duration::from_millis(300));
    let _ = qmp.captura(&caminhos::saida().join("movel-loja-instalado.ppm"))?;

    // O app novo, na tela inicial.
    let (x, y) = tela.lugar("pilula")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let com_o_app = inicio(sessao)?;
    let (x, y) = com_o_app.lugar(app)?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let linha = sessao.esperar_linha("a janela do app da loja", limite, |l| {
        l.starts_with(&format!("{app}: janela aberta;"))
    })?;
    sessao.esperar_do_vitral("o app da loja na tela", limite, |l| {
        l == format!("vitral: móvel: {app} na tela")
    })?;
    let janela = TelaDoInstalador {
        linha,
        origem: (0, 56),
    };
    let (x, y) = janela.lugar("botao")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    sessao.esperar(&format!("{app}: toques = 1"), limite)?;

    // Fecha o app e a Loja pela tela inicial.
    let (x, y) = tela.lugar("pilula")?;
    qmp.tocar_com_dedo(x, y, largura, altura)?;
    let mut abertos = inicio(sessao)?;
    for fechado in [app, "loja"] {
        let (x, y) = abertos.lugar(&format!("fechar:{fechado}"))?;
        qmp.tocar_com_dedo(x, y, largura, altura)?;
        sessao.esperar(&format!("vitral: {fechado} saiu"), limite)?;
        abertos = inicio(sessao)?;
    }
    Ok(abertos)
}

/// A partida 2q: a resolução 1024x768, escolhida para este boot e ainda sem
/// confirmação (a partida 2p gravou), liga com a pergunta "Manter esta
/// resolução?"; sem resposta em 15 s, o vitral guarda a de antes
/// (1280x800) e reinicia, e o QEMU fecha (`-no-reboot`).
fn testar_resolucao_do_boot(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    sessao.esperar_inicio()?;
    sessao.esperar_do_vitral(
        "a pergunta da resolução do boot",
        Duration::from_secs(120),
        |l| l == "vitral: confirmar a resolução 1024x768 do boot (volta para 1280x800 em 15 s)",
    )?;
    let mut qmp = sessao.qmp()?;
    std::thread::sleep(Duration::from_millis(500));
    let captura = qmp.captura(&caminhos::saida().join("resolucao-do-boot.ppm"))?;
    if (captura.largura, captura.altura) != (1024, 768) {
        return Err(format!(
            "a tela do boot devia ter 1024x768 e tem {}x{}",
            captura.largura, captura.altura
        ));
    }
    sessao.esperar_do_vitral("a volta sozinha", limite, |l| {
        l == "vitral: ninguém confirmou a resolução"
    })?;
    sessao.esperar_do_vitral("a resolução de antes guardada", limite, |l| {
        l == "vitral: voltando para 1280x800; reiniciando"
    })?;
    sessao.esperar_fim_do_qemu(limite)
}

/// A partida 2i (Etapa 12): uma tela de toque de vários dedos. Um dedo faz
/// contas na calculadora como um toque comum; dois dedos que se aproximam
/// diminuem a janela, a partir do meio dela; e um toque no botão Desligar
/// da tela de entrada desliga.
fn testar_pinca(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    sessao.esperar_linha("a tela de toque de vários dedos", TEMPO_LIMITE, |l| {
        l.contains("Entrada:") && l.to_lowercase().contains("touch")
    })?;
    sessao.esperar_inicio()?;
    let mut qmp = sessao.qmp()?;
    let (largura, altura) = entrar_na_area_de_trabalho(sessao, &mut qmp, limite)?;
    let (teclas, (jx, jy, jl, ja)) = abrir_calculadora(sessao, &mut qmp, limite)?;
    for nome in ["4", "mais", "5", "igual"] {
        let (x, y) = teclas.tecla(nome)?;
        qmp.tocar_com_dedo(x, y, largura, altura)?;
    }
    sessao.esperar("calculadora: 4+5 = 9", limite)?;

    // A pinça (Etapa 12b): dois dedos que se afastam (de 180 a 300 pontos)
    // passam a coluna para o tamanho fixo maior, 1/2; que se aproximam, de
    // volta a 1/3.
    let (cx, cy) = (jx + jl / 2, jy + ja / 2);
    qmp.pincar((cx, cy), 180, 300, largura, altura)?;
    sessao.esperar("vitral: pinça em calculadora", limite)?;
    sessao.esperar("vitral: calculadora na coluna de 1/2", limite)?;
    let (mx, _, ml, ma) = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if ml != largura / 2 - 2 {
        return Err(format!(
            "depois da pinça, a janela devia ter {} de largura e tem {ml}",
            largura / 2 - 2
        ));
    }
    qmp.pincar((mx + ml / 2, jy + ma / 2), 300, 180, largura, altura)?;
    sessao.esperar("vitral: calculadora na coluna de 1/3", limite)?;
    let (_, _, nl, _) = janela_do_vitral(sessao, "calculadora", "em", limite)?;
    if nl != largura / 3 - 2 {
        return Err(format!(
            "depois da segunda pinça, a janela devia ter {} de largura e tem {nl}",
            largura / 3 - 2
        ));
    }
    let teclas = Teclas::esperar(sessao, (1, 31), limite)?;

    // Um aviso preso à janela (F1 na calculadora): enquanto ele está
    // aberto, a calculadora não recebe o toque no 7; Enter fecha, e a conta
    // segue de onde estava (9 + 1 = 10, e não 7 + 1).
    qmp.tecla("f1")?;
    sessao.esperar("vitral: aviso de calculadora: Calculadora do Upaon", limite)?;
    let (x7, y7) = teclas.tecla("7")?;
    qmp.tocar_com_dedo(x7, y7, largura, altura)?;
    qmp.tecla("ret")?;
    sessao.esperar("vitral: aviso de calculadora fechado", limite)?;
    sessao.esperar("calculadora: aviso fechado", limite)?;
    for codigo in ["kp_add", "1", "equal"] {
        qmp.tecla(codigo)?;
    }
    sessao.esperar("calculadora: 9+1 = 10", limite)?;

    // A área de transferência e as notificações: Ctrl+C copia o 10, com uma
    // notificação no canto de cima à direita, que some com um toque; com
    // "+" e Ctrl+V, a conta vira 10 + 10.
    qmp.atalho(&["ctrl", "c"])?;
    sessao.esperar("vitral: copiado de calculadora (2 bytes)", limite)?;
    sessao.esperar("vitral: notificação de calculadora: 10 copiado", limite)?;
    qmp.tocar_com_dedo(largura - 200, 40, largura, altura)?;
    sessao.esperar("vitral: notificação tocada: 10 copiado", limite)?;
    qmp.tecla("kp_add")?;
    qmp.atalho(&["ctrl", "v"])?;
    sessao.esperar("vitral: colado em calculadora", limite)?;
    qmp.tecla("equal")?;
    sessao.esperar("calculadora: 10+10 = 20", limite)?;

    // O marco da Etapa 12b: três apps abrem lado a lado no trilho, sem
    // nenhum redimensionamento à mão.
    abrir_calculadora(sessao, &mut qmp, limite)?;
    abrir_calculadora(sessao, &mut qmp, limite)?;
    let t = largura / 3;
    conferir_trilho(
        sessao,
        1,
        &format!(
            "calculadora 0+{t}, calculadora {t}+{t}, calculadora {}+{t}",
            2 * t
        ),
        limite,
    )?;
    // Colar em outra janela: a calculadora nova recebe o 10 copiado da
    // primeira.
    qmp.atalho(&["ctrl", "v"])?;
    sessao.esperar("vitral: colado em calculadora", limite)?;
    for codigo in ["kp_add", "1", "equal"] {
        qmp.tecla(codigo)?;
    }
    sessao.esperar("calculadora: 10+1 = 11", limite)?;

    // Arrastar entre ilhas: a calculadora nova vai para a Ilha 2; de volta
    // na Ilha 1, o número do visor da primeira (20) é arrastado até o botão
    // da Ilha 2 na barra, que mostra a Ilha 2, e solto na calculadora de lá.
    qmp.atalho(&["meta_l", "shift", "pgdn"])?;
    sessao.esperar("vitral: calculadora levada para a Ilha 2", limite)?;
    let botao_da_ilha = |n: i32| (4 + 112 + 8 + (n - 1) * 34 + 15, altura - 20);
    let (b1x, b1y) = botao_da_ilha(1);
    qmp.tocar_com_dedo(b1x, b1y, largura, altura)?;
    sessao.esperar("vitral: Ilha 1", limite)?;
    let visor = teclas.tecla("visor")?;
    qmp.arrastar_com_dedo(
        &[
            visor,
            (visor.0 + 30, visor.1 + 10),
            botao_da_ilha(2),
            (largura / 6, altura / 2),
        ],
        Duration::from_millis(400),
        largura,
        altura,
    )?;
    sessao.esperar("vitral: arrastando de calculadora: 20", limite)?;
    sessao.esperar("vitral: Ilha 2", limite)?;
    sessao.esperar("vitral: solto em calculadora: 20", limite)?;
    for codigo in ["kp_add", "1", "equal"] {
        qmp.tecla(codigo)?;
    }
    sessao.esperar("calculadora: 20+1 = 21", limite)?;

    let entrada = sair_do_vitral(sessao, &mut qmp, limite)?;
    let (dx, dy) = entrada.lugar("desligar")?;
    // O QEMU pode fechar antes de o dedo sair.
    let _ = qmp.tocar_com_dedo(dx, dy, largura, altura);
    sessao.esperar("vitral: desligando", limite)?;
    sessao.esperar("Desligando", limite)?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o botão Desligar não desligou: {e}"))
}

/// A partida 2c: a mesma máquina, com o hardware de um PC e do VirtualBox.
/// O gerenciador de boot lê a geração pelo disco SATA, o núcleo acha o
/// disco, a placa de rede e o mouse, e a calculadora funciona com o mouse e
/// o teclado PS/2 na tela que o UEFI deixou pronta.
fn testar_pc(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    // Os discos ligam na ordem do barramento PCI; a placa de rede, depois
    // de todos (a rede pelo USB, se houver, tem a preferência).
    sessao.esperar("Disco disco0: SATA", TEMPO_LIMITE)?;
    sessao.esperar("Rede rede0: Intel PRO/1000", limite)?;
    sessao.esperar("Entrada: mouse PS/2", limite)?;
    // Parte 3: os dois processadores da máquina ligados.
    sessao.esperar("Processadores: 2 ligados", limite)?;
    sessao.esperar_inicio()?;
    entrar(sessao, USUARIO, SENHA)?;
    // O disco SATA é o mesmo das outras partidas: a nota da partida 2 está lá.
    sessao.comando("mostra /usuarios/upaon/programas/nota.txt")?;
    sessao.esperar_linha("a nota pelo disco SATA", limite, |l| {
        l.trim() == "Ola do disco!"
    })?;
    sessao.comando("rede")?;
    sessao.esperar("(dhcp)", limite)?;
    sessao.comando("ping -c 2 10.0.2.2")?;
    sessao.esperar("resposta de 10.0.2.2", limite)?;

    let mut qmp = sessao.qmp()?;
    // O teclado PS/2 na tela de entrada.
    let (largura, altura) = entrar_na_area_de_trabalho(sessao, &mut qmp, limite)?;
    let (teclas, (jx, jy, _, _)) = abrir_calculadora(sessao, &mut qmp, limite)?;
    let tecla = |nome: &str| teclas.tecla(nome);
    // A seta do mouse começa no meio da tela.
    let mut seta = (largura / 2, altura / 2);
    for nome in ["7", "mais", "8", "igual"] {
        let (x, y) = tecla(nome)?;
        qmp.mover(x - seta.0, y - seta.1)?;
        seta = (x, y);
        qmp.clicar()?;
    }
    sessao.esperar("calculadora: 7+8 = 15", limite)?;
    // A seta aparece na tela: leva a seta para o fundo, à direita da
    // calculadora, e procura o miolo branco perto da ponta (o mouse PS/2
    // pode errar por um ou dois pontos).
    let fundo = (largura * 3 / 4, altura / 3);
    qmp.mover(fundo.0 - seta.0, fundo.1 - seta.1)?;
    seta = fundo;
    std::thread::sleep(Duration::from_millis(300));
    let c = qmp.captura(&caminhos::saida().join("captura.ppm"))?;
    let achou = (-6i32..=8).any(|dy| {
        (-6i32..=6).any(|dx| {
            let (x, y) = ((seta.0 + dx) as usize, (seta.1 + dy) as usize);
            c.confere(x, y, 0xffffff).is_ok()
        })
    });
    if !achou {
        return Err(format!(
            "a seta do mouse não apareceu perto de {},{}",
            seta.0, seta.1
        ));
    }
    // O teclado PS/2: 9 × 3 Enter.
    for codigo in ["9", "kp_multiply", "3", "ret"] {
        qmp.tecla(codigo)?;
    }
    sessao.esperar_linha("a conta 9×3 = 27", limite, |l| {
        l.starts_with("calculadora: 9") && l.ends_with("3 = 27")
    })?;
    // Pelo mouse (Etapa 12b): arrastar a barra de título até o "+" das
    // ilhas, na barra, leva a calculadora para uma ilha nova.
    let titulo = (jx + 60, jy - 15);
    qmp.mover(titulo.0 - seta.0, titulo.1 - seta.1)?;
    qmp.botao(true)?;
    let mais = (4 + 112 + 8 + 34 + 15, altura - 20);
    qmp.mover(mais.0 - titulo.0, mais.1 - titulo.1)?;
    qmp.botao(false)?;
    seta = mais;
    sessao.esperar("vitral: calculadora levada para a Ilha 2", limite)?;
    // Sai da sessão e desliga pelo botão Desligar da tela de entrada.
    let entrada = sair_do_vitral(sessao, &mut qmp, limite)?;
    let (dx, dy) = entrada.lugar("desligar")?;
    qmp.mover(dx - seta.0, dy - seta.1)?;
    // O QEMU pode fechar antes de o botão ser solto.
    let _ = qmp.clicar();
    sessao.esperar("vitral: desligando", limite)?;
    sessao.esperar("Desligando", limite)?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o comando desligar não funcionou: {e}"))
}

/// As partidas 2d e 2e: o disco NVMe e o USB, sem o PS/2. O teclado USB
/// também serve para entrar no console; na calculadora, o tablet toca (ou,
/// com `mouse`, o mouse clica) e o teclado faz as contas.
fn testar_usb(sessao: &mut Sessao, mouse: bool) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    // A ordem depende do barramento PCI: junta o que aparecer até o início.
    let mut faltam = vec![
        "Disco disco0: NVMe",
        "USB: hub de",
        if mouse {
            "Rede rede0: Intel 82576"
        } else {
            "Rede rede0: Intel 82574"
        },
        "Entrada: teclado USB",
        if mouse {
            "Entrada: mouse USB"
        } else {
            "Entrada: tela de toque ou tablet USB"
        },
    ];
    while !faltam.is_empty() {
        let linha =
            sessao.esperar_linha("os dispositivos USB e o disco NVMe", TEMPO_LIMITE, |l| {
                faltam.iter().any(|f| l.contains(f)) || l.contains(SINAL_INICIADO)
            })?;
        if linha.contains(SINAL_INICIADO) {
            return Err(format!("o Upaon iniciou sem achar: {}", faltam.join(", ")));
        }
        faltam.retain(|f| !linha.contains(f));
    }
    sessao.esperar_inicio()?;
    let mut qmp = sessao.qmp()?;
    entrar(sessao, USUARIO, SENHA)?;
    sessao.comando("mostra /usuarios/upaon/programas/nota.txt")?;
    sessao.esperar_linha("a nota pelo disco NVMe", limite, |l| {
        l.trim() == "Ola do disco!"
    })?;
    sessao.comando("rede")?;
    sessao.esperar("(dhcp)", limite)?;
    sessao.comando("ping -c 2 10.0.2.2")?;
    sessao.esperar("resposta de 10.0.2.2", limite)?;

    if !mouse {
        // O comando `usb` e os aparelhos ligados e tirados com o sistema
        // rodando (Etapa 12c): um teclado numa porta do controlador e outro
        // no hub.
        sessao.comando("usb")?;
        // A porta do xHCI, não a do QEMU: no qemu-xhci, as portas USB 2 vêm
        // depois das quatro USB 3.
        let hub = sessao.esperar_linha("o hub no usb", limite, |l| l.contains("hub de"))?;
        let hub = hub.split_whitespace().next().unwrap_or("").to_string();
        sessao.esperar_linha("o tablet atrás do hub no usb", limite, |l| {
            l.starts_with(&format!("{hub}.1 ")) && l.contains("tablet USB")
        })?;
        let raiz: u32 = hub.parse().map_err(|_| format!("a porta do hub: {hub}"))?;
        // A porta 3 do QEMU é a do xHCI logo depois da do hub (a 2 do QEMU).
        let livre = (raiz + 1).to_string();
        let no_hub = format!("{hub}.2");
        for (id, porta_qemu, porta) in [("teclado2", "3", &livre), ("teclado3", "2.2", &no_hub)] {
            qmp.executar(&format!(
                r#"{{"execute":"device_add","arguments":{{"driver":"usb-kbd","bus":"usb.0","port":"{porta_qemu}","id":"{id}"}}}}"#
            ))?;
            sessao.esperar(
                &format!("USB: ligado na porta {porta}: teclado USB"),
                limite,
            )?;
        }
        sessao.comando("lsusb")?;
        sessao.esperar_linha("o teclado novo no hub", limite, |l| {
            l.starts_with(&format!("{no_hub} ")) && l.contains("teclado USB")
        })?;
        for (id, porta) in [("teclado3", &no_hub), ("teclado2", &livre)] {
            qmp.executar(&format!(
                r#"{{"execute":"device_del","arguments":{{"id":"{id}"}}}}"#
            ))?;
            sessao.esperar(
                &format!("USB: tirado da porta {porta}: teclado USB"),
                limite,
            )?;
        }
    }

    // O teclado USB na tela de entrada.
    let (largura, altura) = entrar_na_area_de_trabalho(sessao, &mut qmp, limite)?;
    let (teclas, _) = abrir_calculadora(sessao, &mut qmp, limite)?;
    let tecla = |nome: &str| teclas.tecla(nome);
    let botoes = ["7", "mais", "8", "igual"];
    if mouse {
        // A seta começa no meio da tela.
        let mut seta = (largura / 2, altura / 2);
        for nome in botoes {
            let (x, y) = tecla(nome)?;
            qmp.mover(x - seta.0, y - seta.1)?;
            seta = (x, y);
            qmp.clicar()?;
        }
    } else {
        for nome in botoes {
            let (x, y) = tecla(nome)?;
            qmp.tocar(x, y, largura, altura)?;
        }
    }
    sessao.esperar("calculadora: 7+8 = 15", limite)?;
    // O teclado USB: 9 × 3 Enter; Alt+F4 fecha.
    for codigo in ["9", "kp_multiply", "3", "ret"] {
        qmp.tecla(codigo)?;
    }
    sessao.esperar_linha("a conta 9×3 = 27", limite, |l| {
        l.starts_with("calculadora: 9") && l.ends_with("3 = 27")
    })?;
    sair_do_vitral(sessao, &mut qmp, limite)?;
    sessao.comando("desligar")?;
    sessao.esperar("Desligando", limite)?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o comando desligar não funcionou: {e}"))
}

/// O WAV em que o QEMU grava o som da máquina.
fn arquivo_do_som(arq: Arq) -> PathBuf {
    caminhos::saida().join(format!("som-{arq}.wav"))
}

/// Confere o WAV que o QEMU gravou na partida 1: o `som teste 1` tem de ter
/// tocado um lá, perto de 440 Hz, com volume.
fn conferir_som(arq: Arq) -> Result<(), String> {
    let caminho = arquivo_do_som(arq);
    let dados = fs::read(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    // O QEMU grava 44,1 kHz, 16 bits e dois canais; o tamanho no cabeçalho
    // pode não estar certo, então lê tudo depois dos 44 bytes.
    let taxa = dados
        .get(24..28)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .filter(|&t| t > 0)
        .unwrap_or(44_100) as usize;
    let canais = dados
        .get(22..24)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .filter(|&c| c > 0)
        .unwrap_or(2) as usize;
    let amostras: Vec<i16> = dados
        .get(44..)
        .unwrap_or(&[])
        .chunks_exact(2 * canais)
        .map(|q| i16::from_le_bytes([q[0], q[1]]))
        .collect();
    // O trecho com som: amostras acima de um limite.
    let fortes: Vec<usize> = amostras
        .iter()
        .enumerate()
        .filter(|(_, a)| a.unsigned_abs() > 2000)
        .map(|(i, _)| i)
        .collect();
    let (Some(&inicio), Some(&fim)) = (fortes.first(), fortes.last()) else {
        return Err(format!(
            "o som não saiu: o WAV do QEMU ({} amostras) só tem silêncio",
            amostras.len()
        ));
    };
    let trecho = &amostras[inicio..=fim];
    let segundos = trecho.len() as f64 / taxa as f64;
    let subidas = trecho.windows(2).filter(|p| p[0] < 0 && p[1] >= 0).count();
    let frequencia = subidas as f64 / segundos;
    println!("==> [{arq}] Som: {segundos:.2} s, perto de {frequencia:.0} Hz, no WAV do QEMU");
    if !(0.8..=1.6).contains(&segundos) || !(420.0..=460.0).contains(&frequencia) {
        return Err(format!(
            "o som devia ser um lá de 1 s (440 Hz) e foi {segundos:.2} s perto de {frequencia:.0} Hz"
        ));
    }
    Ok(())
}

fn testar_shell(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    entrar(sessao, USUARIO, SENHA)?;

    sessao.comando("diz \"Upaon\" 'em' Rust")?;
    sessao.esperar("Upaon em Rust", limite)?;

    // Etapa 12: o som. O QEMU grava num WAV o que sai do controlador HDA, e
    // `conferir_som` olha o arquivo depois que a máquina desliga.
    sessao.comando("som")?;
    sessao.esperar("Intel HDA", limite)?;
    sessao.comando("som teste 1")?;
    sessao.esperar("som: tocando 440 Hz por 1 s", limite)?;
    sessao.esperar("som: fim", limite)?;

    sessao.comando("lista /sistema/atual/bin")?;
    sessao.esperar_linha("o farol na lista", limite, |l| l.trim() == "farol")?;

    sessao.comando("ps")?;
    sessao.esperar_linha("o farol como processo 1", limite, |l| {
        let campos: Vec<&str> = l.split_whitespace().collect();
        campos.first() == Some(&"1") && campos.last() == Some(&"farol")
    })?;

    // Canais: só o shell tem "mare" no nome (o busca se chama busca).
    // Os nomes em português e os do Unix rodam o mesmo comando.
    sessao.comando("procs | busca mare | conta -l")?;
    sessao.esperar_linha("uma linha só", limite, |l| l.trim() == "1")?;
    sessao.comando("ps | grep mare | wc -l")?;
    sessao.esperar_linha("uma linha só, com os nomes do Unix", limite, |l| {
        l.trim() == "1"
    })?;

    // Redirecionamento: grava, acrescenta e lê de volta.
    sessao.comando("echo um dois > /temp/teste")?;
    sessao.comando("diz tres >> /temp/teste")?;
    sessao.comando("conta < /temp/teste")?;
    sessao.esperar_linha("2 linhas, 3 palavras e 13 bytes", limite, |l| {
        l.split_whitespace().collect::<Vec<_>>() == ["2", "3", "13"]
    })?;
    sessao.comando("mostra /temp/teste | grep tr")?;
    sessao.esperar_linha("a linha com tr", limite, |l| l.trim() == "tres")?;

    // Processo ao fundo e fecha (o kill).
    sessao.comando("espera 60 &")?;
    let linha = sessao.esperar_linha("o número do espera ao fundo", limite, |l| {
        l.starts_with('[') && l.trim_end().ends_with("] espera")
    })?;
    let pid: u32 = linha
        .trim()
        .trim_start_matches('[')
        .split(']')
        .next()
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("não entendi o número do processo em \"{linha}\""))?;
    sessao.comando(&format!("fecha {pid}"))?;
    sessao.esperar(&format!("[{pid}] espera terminou (código -1)"), limite)?;

    // O farol anota os serviços e reinicia o shell que saiu.
    sessao.comando("farol estado")?;
    sessao.esperar_linha("o console rodando", limite, |l| {
        l.starts_with("console") && l.contains("rodando")
    })?;
    // Com o exit, o shell e o login terminam, e o farol abre outro login.
    sessao.comando("exit")?;
    entrar(sessao, USUARIO, SENHA)?;
    sessao.comando("diario -s farol")?;
    sessao.esperar("console: terminou (código 0)", limite)?;

    // O disco de dados: o farol monta em /disco e liga a pasta usuarios em
    // /usuarios, e o editar grava nela.
    sessao.comando("monta")?;
    sessao.esperar_linha(
        "a pasta usuarios do disco ligada em /usuarios",
        limite,
        |l| l.starts_with("/disco/usuarios /usuarios ligada"),
    )?;
    sessao.comando("editar /usuarios/upaon/nota.txt")?;
    // As teclas só vão depois que o editar desenhou a tela: antes disso, o
    // console ainda está no modo de linha do shell.
    sessao.esperar_tela("Ctrl+Q sai", limite)?;
    // A seta para cima e End testam as teclas; Ctrl+S salva e Ctrl+Q sai.
    for teclas in [
        "Ola do disco\r",
        "segunda",
        "\x1b[A\x1b[F!",
        "\x1b[B\x1b[F linha",
    ] {
        sessao.digitar(teclas)?;
        std::thread::sleep(Duration::from_millis(300));
    }
    sessao.digitar("\x13")?;
    sessao.esperar_tela("Salvo: 2 linha(s)", limite)?;
    sessao.digitar("\x11")?;
    sessao.esperar_tela("upaon:/usuarios/upaon$", limite)?;
    sessao.comando("mostra /usuarios/upaon/nota.txt")?;
    sessao.esperar_linha("a primeira linha da nota", limite, |l| {
        l.trim() == "Ola do disco!"
    })?;
    sessao.esperar_linha("a segunda linha da nota", limite, |l| {
        l.trim() == "segunda linha"
    })?;

    // Usuários e permissões (o marco da Etapa 7): a conta comum não lê as
    // senhas, não escreve no sistema nem encerra processos da raiz; com o
    // elevar, consegue o que /config/elevar.toml deixa.
    sessao.comando("quem")?;
    sessao.esperar("upaon (número 1000), grupos: upaon, admin", limite)?;
    sessao.comando("mostra /config/senhas")?;
    sessao.esperar("mostra: /config/senhas: sem permissão", limite)?;
    sessao.comando("novo /sistema/teste")?;
    sessao.esperar("novo: /sistema/teste: sem permissão", limite)?;
    sessao.comando("novo /sistema/atual/bin/teste")?;
    sessao.esperar("novo: /sistema/atual/bin/teste: sem permissão", limite)?;
    sessao.comando("fecha 1")?;
    sessao.esperar("fecha: 1: sem permissão", limite)?;
    sessao.comando("lista -l /usuarios")?;
    sessao.esperar_linha("a pasta pessoal só do dono", limite, |l| {
        l.starts_with("prwx------ upaon") && l.trim_end().ends_with("upaon/")
    })?;
    elevar(sessao, "mostra /config/senhas", true)?;
    sessao.esperar("raiz = \"!\"", limite)?;
    // O elevar lembra a senha: o segundo não pergunta.
    elevar(sessao, "quem", false)?;
    sessao.esperar("raiz (número 0), grupos: raiz", limite)?;
    sessao.comando("diario -s elevar")?;
    sessao.esperar("upaon rodou: quem", limite)?;
    testar_pacotes(sessao)?;

    sessao.comando("desligar")?;
    sessao.esperar("Desligando", limite)?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o comando desligar não funcionou: {e}"))?;
    Ok(())
}

/// O marco da Etapa 8: o sistema instalado em pacotes no primeiro boot, e
/// `upa instalar`, `remover` e `voltar` com o repositório local; um pacote
/// adulterado é recusado.
fn testar_pacotes(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(60);
    sessao.comando("diario -s farol")?;
    sessao.esperar("sistema: geração 1 instalada", limite)?;
    sessao.comando("upa lista")?;
    sessao.esperar_linha("o upa instalado na geração 1", limite, |l| {
        l.trim_start().starts_with("upa ") && l.contains("0.1.0")
    })?;
    sessao.comando("ola")?;
    sessao.esperar("comando não encontrado: ola", limite)?;
    sessao.comando("upa instalar ola")?;
    sessao.esperar("upa: só a raiz muda o sistema", limite)?;
    // O elevar ainda lembra a senha.
    elevar(sessao, "upa instalar ola", false)?;
    sessao.esperar_tela("Continuar? [s/N]", limite)?;
    sessao.comando("s")?;
    sessao.esperar("Pronto: geração 2 em uso.", limite)?;
    sessao.comando("ola")?;
    sessao.esperar("Olá do modo usuário!", limite)?;
    elevar(sessao, "upa remover ola", false)?;
    sessao.esperar_tela("Continuar? [s/N]", limite)?;
    sessao.comando("s")?;
    sessao.esperar("Pronto: geração 3 em uso.", limite)?;
    sessao.comando("ola")?;
    sessao.esperar("comando não encontrado: ola", limite)?;
    elevar(sessao, "upa remover base", false)?;
    sessao.esperar("base faz parte do sistema", limite)?;
    elevar(sessao, "upa voltar", false)?;
    sessao.esperar("voltei para a geração 2 (antes: 3)", limite)?;
    sessao.comando("ola")?;
    sessao.esperar("Olá do modo usuário!", limite)?;
    // Um pacote alterado depois de assinado não entra, e nada muda.
    elevar(sessao, "upa instalar exemplo-adulterado", false)?;
    sessao.esperar_tela("Continuar? [s/N]", limite)?;
    sessao.comando("s")?;
    sessao.esperar("recusei exemplo-adulterado-0.1.0", limite)?;
    sessao.comando("upa geracoes")?;
    sessao.esperar_linha("a geração 2 ainda em uso", limite, |l| {
        l.starts_with("*   2  ") && l.contains("+ola")
    })?;
    // O SHA-256 de todos os arquivos da geração, no processador do QEMU
    // sem aceleração, passa de um minuto.
    sessao.comando("upa verificar")?;
    sessao.esperar(
        "Tudo certo: os arquivos da geração 2",
        Duration::from_secs(180),
    )?;
    Ok(())
}

/// A partida 2: liga de novo com o mesmo disco e confere a nota que o
/// `editar` gravou na partida 1.
fn testar_disco_depois(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    entrar(sessao, USUARIO, SENHA)?;
    // A geração 2 (com o ola) continua em uso depois de desligar.
    sessao.comando("ola")?;
    sessao.esperar("Olá do modo usuário!", limite)?;
    sessao.comando("mostra /usuarios/upaon/nota.txt")?;
    sessao.esperar_linha("a nota depois de desligar", limite, |l| {
        l.trim() == "Ola do disco!"
    })?;
    sessao.esperar_linha("a segunda linha", limite, |l| l.trim() == "segunda linha")?;
    // Arquivos grandes (com blocos indiretos) e pastas no disco.
    sessao.comando("pasta /usuarios/upaon/programas")?;
    sessao.comando("copia /sistema/atual/bin/base /usuarios/upaon/programas/base")?;
    sessao.comando("/usuarios/upaon/programas/base diz rodou do disco")?;
    sessao.esperar_linha("o programa copiado para o disco rodando", limite, |l| {
        l.trim() == "rodou do disco"
    })?;
    sessao.comando("move /usuarios/upaon/nota.txt /usuarios/upaon/programas/nota.txt")?;
    sessao.comando("apaga /usuarios/upaon/programas/base")?;
    sessao.comando("lista /usuarios/upaon/programas")?;
    sessao.esperar_linha("só a nota na pasta", limite, |l| l.trim() == "nota.txt")?;
    // Um programa sem a permissão de executar não roda, e o dono pode
    // mudar as permissões do que é dele.
    sessao.comando("permissoes 644 /usuarios/upaon/programas/nota.txt")?;
    sessao.comando("lista -l /usuarios/upaon/programas")?;
    sessao.esperar_linha("a nota com rw-r--r--", limite, |l| {
        l.starts_with("-rw-r--r-- upaon") && l.trim_end().ends_with("nota.txt")
    })?;
    sessao.comando("desligar")?;
    sessao.esperar("Desligando", limite)?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o comando desligar não funcionou: {e}"))
}

/// O arquivo pequeno que o servidor HTTP do teste entrega.
const TEXTO_HTTP: &str = "Ola do computador pela rede";
/// O tamanho do arquivo grande (vários pacotes TCP e várias leituras).
const TAMANHO_GRANDE: usize = 100_000;

/// Abre um servidor HTTP de mentira em 127.0.0.1, numa thread, e devolve a
/// porta. Dentro do QEMU, ele aparece em 10.0.2.2. Entrega
/// `/teste.txt` (`TEXTO_HTTP`), `/grande.bin` (`TAMANHO_GRANDE` bytes) e
/// 404 para o resto.
fn servidor_http() -> Result<u16, String> {
    use std::io::Read;
    let servidor = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("não consegui abrir o servidor HTTP do teste: {e}"))?;
    let porta = servidor.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::spawn(move || {
        for conexao in servidor.incoming() {
            let Ok(mut conexao) = conexao else { continue };
            let _ = conexao.set_read_timeout(Some(Duration::from_secs(10)));
            let mut pedido = Vec::new();
            let mut espaco = [0u8; 1024];
            while !pedido.windows(4).any(|j| j == b"\r\n\r\n") {
                match conexao.read(&mut espaco) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => pedido.extend_from_slice(&espaco[..n]),
                }
            }
            let pedido = String::from_utf8_lossy(&pedido);
            let caminho = pedido.split_whitespace().nth(1).unwrap_or("");
            let (situacao, corpo): (&str, Vec<u8>) = match caminho {
                "/teste.txt" => ("200 OK", format!("{TEXTO_HTTP}\n").into_bytes()),
                "/grande.bin" => (
                    "200 OK",
                    (0..TAMANHO_GRANDE).map(|i| (i * 7 % 251) as u8).collect(),
                ),
                _ => ("404 Not Found", b"nada aqui\n".to_vec()),
            };
            let cabecalho = format!(
                "HTTP/1.0 {situacao}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                corpo.len()
            );
            let _ = conexao.write_all(cabecalho.as_bytes());
            let _ = conexao.write_all(&corpo);
        }
    });
    Ok(porta)
}

/// Um servidor HTTPS de teste (o `openssl s_server`), que entrega os
/// arquivos de `target/upaon/tls/www/`. Para quando sai de cena.
struct ServidorHttps {
    processo: std::process::Child,
    porta: u16,
}

impl Drop for ServidorHttps {
    fn drop(&mut self) {
        let _ = self.processo.kill();
        let _ = self.processo.wait();
    }
}

/// Abre o servidor HTTPS com o certificado `nome` (`servidor`, assinado pela
/// autoridade de teste, ou `estranho`, que ninguém assinou), entregando os
/// arquivos de `www` (ou só o `teste.txt`).
fn servidor_https(nome: &str, www: Option<&Path>) -> Result<ServidorHttps, String> {
    let pasta = crate::certificados::preparar()?;
    let www = match www {
        Some(w) => w.to_path_buf(),
        None => {
            let www = pasta.join("www");
            std::fs::create_dir_all(&www).map_err(|e| e.to_string())?;
            std::fs::write(www.join("teste.txt"), format!("{TEXTO_HTTP}\n"))
                .map_err(|e| e.to_string())?;
            www
        }
    };
    let porta = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .map_err(|e| format!("não achei uma porta livre: {e}"))?
        .port();
    let processo = Command::new("openssl")
        .args(["s_server", "-quiet", "-WWW", "-tls1_3", "-accept"])
        .arg(format!("127.0.0.1:{porta}"))
        .arg("-cert")
        .arg(pasta.join(format!("{nome}.pem")))
        .arg("-key")
        .arg(pasta.join(format!("{nome}.chave")))
        .current_dir(&www)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("não consegui abrir o openssl s_server: {e}"))?;
    let servidor = ServidorHttps { processo, porta };
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", porta)).is_ok() {
            return Ok(servidor);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("o servidor HTTPS do teste não abriu".into())
}

/// O `baixar` por HTTPS: com o certificado da autoridade que a imagem de
/// desenvolvimento confia, baixa; com um que ninguém assinou, recusa.
fn testar_https(sessao: &mut Sessao, limite: Duration) -> Result<(), String> {
    if !crate::certificados::tem_openssl() {
        eprintln!("Aviso: sem o openssl no computador, pulei o teste do HTTPS");
        return Ok(());
    }
    let bom = servidor_https("servidor", None)?;
    sessao.comando(&format!(
        "baixar https://10.0.2.2:{}/teste.txt /temp/seguro.txt",
        bom.porta
    ))?;
    sessao.esperar(
        &format!(
            "Baixado: /temp/seguro.txt ({} bytes, por HTTPS)",
            TEXTO_HTTP.len() + 1
        ),
        limite,
    )?;
    sessao.comando("mostra /temp/seguro.txt")?;
    sessao.esperar_linha("o arquivo baixado por HTTPS", limite, |l| {
        l.trim() == TEXTO_HTTP
    })?;
    drop(bom);
    let estranho = servidor_https("estranho", None)?;
    sessao.comando(&format!(
        "baixar https://10.0.2.2:{}/teste.txt /temp/estranho.txt",
        estranho.porta
    ))?;
    sessao.esperar(
        "baixar: o certificado de 10.0.2.2 não é de uma autoridade confiável",
        limite,
    )?;
    Ok(())
}

/// O `upa atualizar` por HTTPS: o repositório atualizado (o `ola` em 0.2.0
/// e um índice mais novo) servido pelo computador entra numa geração nova.
fn testar_atualizar(sessao: &mut Sessao, arq: Arq, limite: Duration) -> Result<(), String> {
    if !crate::certificados::tem_openssl() {
        return Ok(());
    }
    let pasta = crate::pacotes::pasta_atualizada(arq);
    let repo = servidor_https("servidor", Some(&pasta))?;
    elevar(
        sessao,
        &format!("upa repositorio https://10.0.2.2:{}", repo.porta),
        false,
    )?;
    sessao.esperar("Conferido: índice", limite)?;
    sessao.comando("upa atualizar")?;
    sessao.esperar("upa: só a raiz muda o sistema", limite)?;
    elevar(sessao, "upa atualizar --sim", false)?;
    let nova = crate::pacotes::VERSAO_ATUALIZADA;
    sessao.esperar(&format!("ola 0.1.0 → {nova}"), limite)?;
    sessao.esperar(
        &format!("Pronto: geração {GERACAO_DO_UPA_ATUALIZAR} em uso."),
        Duration::from_secs(300),
    )?;
    // O repositório atualizado traz a lista de falhas conhecidas, que marca
    // a biblioteca do ola-loja (instalado pela Loja na partida 2p) como
    // grave: o upa avisa e tira a internet dele.
    let app = crate::sdk::APP_DA_LOJA;
    let biblioteca = crate::pacotes::BIBLIOTECA_DE_TESTE;
    let aviso = format!("Aviso: {app}: sem internet até ser atualizado ({biblioteca} 0.1.0");
    sessao.esperar(&aviso, limite)?;
    sessao.comando("upa lista")?;
    sessao.esperar_linha("o ola atualizado", limite, |l| {
        l.trim_start().starts_with("ola ") && l.contains(&nova.to_string())
    })?;
    sessao.comando("ola")?;
    sessao.esperar("Olá do modo usuário!", limite)?;
    elevar(sessao, "upa atualizar", false)?;
    sessao.esperar("Tudo em dia: nenhum pacote tem versão nova.", limite)?;
    sessao.esperar(&aviso, limite)?;
    sessao.comando("upa falhas")?;
    sessao.esperar("Lista de falhas 1: 1 falha(s) conhecida(s).", limite)?;
    sessao.esperar(&aviso, limite)?;
    sessao.comando("mostra /sistema/atual/restricoes.toml")?;
    sessao.esperar("tira = [\"rede\"]", limite)?;
    // A versão recompilada, com a biblioteca corrigida, vem da loja ao lado
    // do repositório atualizado e devolve a internet.
    elevar(sessao, &format!("upa loja instalar {app} --sim"), false)?;
    sessao.esperar(&format!("{app} 0.1.0 → 0.2.0"), limite)?;
    sessao.esperar(
        &format!("Pronto: geração {GERACAO_ATUALIZADA} em uso."),
        Duration::from_secs(300),
    )?;
    sessao.esperar(
        &format!("{app}: a falha foi corrigida; o app voltou ao normal."),
        limite,
    )?;
    sessao.esperar(&format!("upa: loja: instalei {app}"), limite)?;
    sessao.comando("upa falhas")?;
    sessao.esperar("Nenhum app instalado tem falha conhecida.", limite)?;
    drop(repo);
    // Para o teste da volta sozinha (partidas 3b e 3c): uma geração com um
    // núcleo que trava na entrada, assinado direitinho.
    let quebrado = servidor_https("servidor", Some(&crate::pacotes::pasta_quebrada(arq)))?;
    elevar(
        sessao,
        &format!("upa repositorio https://10.0.2.2:{}", quebrado.porta),
        false,
    )?;
    sessao.esperar("Conferido: índice", limite)?;
    elevar(sessao, "upa atualizar --sim", false)?;
    let quebrada = crate::pacotes::VERSAO_QUEBRADA;
    sessao.esperar(&format!("nucleo 0.1.0 → {quebrada}"), limite)?;
    sessao.esperar(
        &format!("Pronto: geração {GERACAO_QUEBRADA} em uso."),
        Duration::from_secs(300),
    )?;
    drop(quebrado);
    // De volta ao repositório local, para as próximas partidas.
    elevar(sessao, "upa repositorio /repositorio/{arquitetura}", false)?;
    sessao.esperar("Repositório: /repositorio/", limite)?;
    Ok(())
}

/// As gerações da partida 3: a do `upa atualizar`, a do app da loja
/// recompilado (a que fica em uso) e a do núcleo que trava. (A 4 é a do app
/// do SDK, instalada no boot da partida 2p, e a 5 a do app que a Loja
/// instala na 2p.)
const GERACAO_DO_UPA_ATUALIZAR: u32 = 6;
const GERACAO_ATUALIZADA: u32 = 7;
const GERACAO_QUEBRADA: u32 = 8;

/// As partidas 3b e 3c: a geração [`GERACAO_QUEBRADA`] (instalada na
/// partida 3) tem um núcleo que trava na entrada. O gerenciador de boot
/// tenta três vezes; na quarta, volta sozinho para a
/// [`GERACAO_ATUALIZADA`], e o `farol` passa a usar essa.
fn testar_volta_sozinha(arq: Arq, iso: &Path, disco: &Path, porta: u16) -> Result<(), String> {
    // As mensagens do gerenciador de boot passam pelo console do UEFI, que
    // no ARM troca as letras acentuadas por "?": o teste olha só o resto.
    let ligando =
        |n: u32| move |l: &str| l.contains("ligando a ger") && l.contains(&format!(" {n} ("));
    for vez in 1..=3 {
        println!(
            "==> [{arq}] Partida 3b: o núcleo da geração {GERACAO_QUEBRADA} não liga ({vez} de 3)"
        );
        let mut sessao = Sessao::abrir(arq, iso, disco, porta)?;
        sessao.esperar_linha(
            "o boot da geração quebrada",
            TEMPO_LIMITE,
            ligando(GERACAO_QUEBRADA),
        )?;
        if sessao
            .esperar(SINAL_INICIADO, Duration::from_secs(8))
            .is_ok()
        {
            return Err("o núcleo quebrado chegou a ligar".into());
        }
        drop(sessao);
    }
    println!(
        "==> [{arq}] Partida 3c: o gerenciador de boot volta sozinho para a geração {GERACAO_ATUALIZADA}"
    );
    let mut sessao = Sessao::abrir(arq, iso, disco, porta)?;
    sessao.esperar_linha("o aviso da volta", TEMPO_LIMITE, |l| {
        l.contains(&format!(" {GERACAO_QUEBRADA} n")) && l.contains("3 vezes seguidas")
    })?;
    sessao.esperar_linha(
        "o boot da geração atualizada",
        TEMPO_LIMITE,
        ligando(GERACAO_ATUALIZADA),
    )?;
    sessao.esperar_inicio()?;
    let limite = Duration::from_secs(30);
    entrar(&mut sessao, USUARIO, SENHA)?;
    sessao.comando("diario -s farol")?;
    sessao.esperar(&format!("passei a usar a {GERACAO_ATUALIZADA}"), limite)?;
    sessao.comando("upa geracoes")?;
    sessao.esperar_linha("a geração atualizada em uso", limite, |l| {
        l.starts_with(&format!("*   {GERACAO_ATUALIZADA}"))
    })?;
    drop(sessao);
    Ok(())
}

/// A partida 3: a rede, com a rede "user" do QEMU.
fn testar_rede(
    sessao: &mut Sessao,
    arq: Arq,
    porta_ponte: u16,
    ponte: &Path,
) -> Result<(), String> {
    let limite = Duration::from_secs(30);
    entrar(sessao, USUARIO, SENHA)?;
    // O farol pede o endereço no boot; o DHCP do QEMU responde rápido, mas
    // pode não ter respondido ainda quando o shell aparece. Mudar a rede é
    // da raiz: sem o elevar, não deixa.
    sessao.comando("rede dhcp rede0")?;
    sessao.esperar("rede: rede0: sem permissão", limite)?;
    elevar(sessao, "rede dhcp rede0", true)?;
    sessao.esperar("rede0: 10.0.2.15/24 pelo DHCP", limite)?;
    sessao.comando("rede")?;
    sessao.esperar("rota 10.0.2.2, DNS 10.0.2.3", limite)?;
    sessao.comando("ping -c 2 10.0.2.2")?;
    sessao.esperar("2 enviados, 2 respondidos", limite)?;

    let http = servidor_http()?;
    sessao.comando(&format!(
        "baixar http://10.0.2.2:{http}/teste.txt /temp/teste.txt"
    ))?;
    sessao.esperar("Baixado: /temp/teste.txt", limite)?;
    sessao.comando("mostra /temp/teste.txt")?;
    sessao.esperar_linha("o arquivo baixado", limite, |l| l.trim() == TEXTO_HTTP)?;
    sessao.comando(&format!(
        "wget http://10.0.2.2:{http}/grande.bin /temp/grande.bin"
    ))?;
    sessao.esperar(
        &format!("Baixado: /temp/grande.bin ({TAMANHO_GRANDE} bytes)"),
        limite,
    )?;
    sessao.comando(&format!("baixar http://10.0.2.2:{http}/nada"))?;
    sessao.esperar("o servidor respondeu 404", limite)?;
    testar_https(sessao, limite)?;
    testar_atualizar(sessao, arq, limite)?;
    sessao.comando("conexoes")?;
    sessao.esperar_linha("o cais escutando", limite, |l| {
        l.contains("*:5555") && l.contains("escutando")
    })?;

    // Uma conta comum nova, para entrar pelo ponte shell. O elevar ainda
    // lembra a senha da conta upaon.
    elevar(sessao, "contas criar maria", false)?;
    std::thread::sleep(Duration::from_millis(300));
    sessao.comando("maria123")?;
    sessao.comando("maria123")?;
    sessao.esperar("Conta maria criada (número 1001", limite)?;

    // O ponte shell, do computador, pela porta que o QEMU leva ao cais: o
    // login pede usuário e senha, e a conta comum não passa do que pode.
    let mut processo = Command::new(ponte)
        .args(["shell", &format!("127.0.0.1:{porta_ponte}")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("não consegui rodar o {}: {e}", ponte.display()))?;
    let mut entrada = processo.stdin.take().expect("stdin do ponte");
    let linhas = ler_linhas(processo.stdout.take().expect("stdout do ponte"));
    let passos: [(&str, &str); 5] = [
        // Senha errada primeiro: o login recusa e pergunta de novo.
        ("maria\nerrada\n", "Usuário ou senha errados."),
        ("maria\nmaria123\n", "Olá, maria."),
        ("quem\n", "maria (número 1001), grupos: maria"),
        (
            "mostra /config/senhas\n",
            "mostra: /config/senhas: sem permissão",
        ),
        (
            "elevar quem\n",
            "elevar: maria não pode rodar quem como raiz",
        ),
    ];
    for (enviar, esperado) in passos {
        entrada
            .write_all(enviar.as_bytes())
            .map_err(|e| format!("não consegui escrever no ponte: {e}"))?;
        let comeco = Instant::now();
        loop {
            let restante = Duration::from_secs(60).saturating_sub(comeco.elapsed());
            match linhas.recv_timeout(restante) {
                Ok(linha) => {
                    println!("  ponte  | {linha}");
                    if linha.contains(esperado) {
                        break;
                    }
                }
                Err(_) => {
                    let _ = processo.kill();
                    let erros = processo
                        .wait_with_output()
                        .map(|s| String::from_utf8_lossy(&s.stderr).into_owned())
                        .unwrap_or_default();
                    return Err(format!("o ponte shell não mostrou \"{esperado}\" {erros}"));
                }
            }
        }
    }
    entrada
        .write_all(b"exit\n")
        .map_err(|e| format!("não consegui escrever no ponte: {e}"))?;
    drop(entrada);
    // Com o exit, o Upaon fecha a conexão e o ponte termina sozinho.
    let fim = Instant::now();
    loop {
        match processo.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if fim.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            _ => {
                let _ = processo.kill();
                return Err("o ponte shell não terminou depois do exit".into());
            }
        }
    }

    // Etapa 12: no x86_64, o botão de energia do ACPI (o QEMU aperta pelo
    // QMP) desliga como o comando `desligar`.
    if arq == Arq::X86_64 {
        sessao
            .qmp()?
            .executar(r#"{"execute":"system_powerdown"}"#)?;
        sessao.esperar("Botão de energia: desligando.", limite)?;
    } else {
        sessao.comando("desligar")?;
    }
    sessao.esperar("Desligando", limite)?;
    sessao
        .esperar_fim_do_qemu(Duration::from_secs(20))
        .map_err(|e| format!("o Upaon não desligou: {e}"))
}

/// Se o `e2fsck` do Linux estiver instalado, confere que o disco que o
/// Upaon mexeu continua um ext2 sem erros.
fn conferir_disco(disco: &Path) -> Result<(), String> {
    let e2fsck = ["e2fsck", "/sbin/e2fsck", "/usr/sbin/e2fsck"]
        .into_iter()
        .find(|c| {
            Command::new(c)
                .arg("-V")
                .output()
                .is_ok_and(|s| s.status.success())
        });
    let Some(e2fsck) = e2fsck else {
        println!("  aviso  | sem e2fsck aqui; o disco não foi conferido");
        return Ok(());
    };
    let saida = Command::new(e2fsck)
        .args(["-f", "-n"])
        .arg(disco)
        .output()
        .map_err(|e| format!("rodando o e2fsck: {e}"))?;
    let texto = String::from_utf8_lossy(&saida.stdout);
    for linha in texto.lines() {
        println!("  e2fsck | {linha}");
    }
    if saida.status.success() {
        Ok(())
    } else {
        Err("o e2fsck achou erros no disco de dados (veja acima)".to_string())
    }
}

/// A parte da partida 3 que roda programas em modo usuário.
fn testar_programas(sessao: &mut Sessao) -> Result<(), String> {
    let limite = Duration::from_secs(60);
    sessao.comando("programas")?;
    sessao.esperar("ola", Duration::from_secs(10))?;

    sessao.comando("rodar ola")?;
    sessao.esperar("Olá do modo usuário!", limite)?;
    sessao.esperar("(ola) terminou com código 0", limite)?;

    sessao.comando("rodar contar contar")?;
    let linhas = sessao.coletar("(contar) terminou com código 0", 2, limite)?;
    let (contagens, trocas) = revezamento(&linhas);
    if contagens.len() != 2 || contagens.iter().any(|&(_, n)| n != 5) {
        return Err(format!(
            "os dois contar deviam escrever 5 linhas cada, e escreveram {contagens:?}"
        ));
    }
    if trocas < 3 {
        return Err(format!(
            "as linhas dos dois contar quase não se alternaram ({trocas} troca(s)): \
             o agendador não está revezando os processos"
        ));
    }
    println!("  ok     | os dois contar se alternaram {trocas} vezes");

    sessao.comando("rodar provas")?;
    // Uma prova que falha escreve "FALHOU", e `esperar` já para nisso.
    sessao.esperar(" 0 falharam", limite)?;
    sessao.esperar("(provas) foi encerrado pelo núcleo", limite)?;
    Ok(())
}

/// Nas linhas "contar <pid>: <n> de 5", quantas linhas cada processo
/// escreveu e quantas vezes a linha seguinte veio do outro processo.
fn revezamento(linhas: &[String]) -> (Vec<(u32, usize)>, usize) {
    let pids: Vec<u32> = linhas
        .iter()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("contar ")?
                .split(':')
                .next()?
                .parse()
                .ok()
        })
        .collect();
    let mut contagens: Vec<(u32, usize)> = Vec::new();
    for &pid in &pids {
        match contagens.iter_mut().find(|(p, _)| *p == pid) {
            Some((_, n)) => *n += 1,
            None => contagens.push((pid, 1)),
        }
    }
    let trocas = pids.windows(2).filter(|par| par[0] != par[1]).count();
    (contagens, trocas)
}

/// Tira da frente da linha um prompt que ficou esperando (como o
/// `usuário: ` do login do console) quando os apps gráficos escrevem
/// nos erros ao mesmo tempo.
fn sem_prompt(linha: String) -> String {
    let marcas = ["vitral: ", "terminal| ", "terminal: ", "calculadora: "];
    match marcas.iter().filter_map(|m| linha.find(m)).min() {
        Some(i) if i > 0 => linha[i..].to_string(),
        _ => linha,
    }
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
    fn conta_o_revezamento() {
        let linhas: Vec<String> = [
            "Processo 1: contar",
            "contar 1: 1 de 5",
            "contar 2: 1 de 5",
            "contar 2: 2 de 5",
            "contar 1: 2 de 5",
            "Processo 1 (contar) terminou com código 0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (contagens, trocas) = revezamento(&linhas);
        assert_eq!(contagens, vec![(1, 2), (2, 2)]);
        assert_eq!(trocas, 2);
    }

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
