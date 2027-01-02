//! O QMP do QEMU (a interface de controle em JSON), para os testes da tela
//! e da entrada (Etapa 10): tocar num ponto da tela, apertar teclas e tirar
//! uma captura da tela para conferir as cores.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Qmp {
    leitor: BufReader<UnixStream>,
    escritor: UnixStream,
}

impl Qmp {
    /// Conecta ao QMP (o QEMU pode ainda estar abrindo o arquivo).
    pub fn conectar(caminho: &Path) -> Result<Self, String> {
        let comeco = Instant::now();
        let fluxo = loop {
            match UnixStream::connect(caminho) {
                Ok(f) => break f,
                Err(e) if comeco.elapsed() > Duration::from_secs(10) => {
                    return Err(format!("não consegui falar com o QMP do QEMU: {e}"));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        fluxo
            .set_read_timeout(Some(Duration::from_secs(20)))
            .map_err(|e| e.to_string())?;
        let escritor = fluxo.try_clone().map_err(|e| e.to_string())?;
        let mut qmp = Self {
            leitor: BufReader::new(fluxo),
            escritor,
        };
        qmp.linha()?; // a saudação
        qmp.executar(r#"{"execute":"qmp_capabilities"}"#)?;
        Ok(qmp)
    }

    fn linha(&mut self) -> Result<String, String> {
        let mut linha = String::new();
        self.leitor
            .read_line(&mut linha)
            .map_err(|e| format!("o QMP não respondeu: {e}"))?;
        if linha.is_empty() {
            return Err("o QMP fechou".into());
        }
        Ok(linha)
    }

    /// Manda um comando e devolve a resposta (os avisos no meio são pulados).
    pub fn executar(&mut self, comando: &str) -> Result<String, String> {
        writeln!(self.escritor, "{comando}").map_err(|e| e.to_string())?;
        loop {
            let linha = self.linha()?;
            if linha.contains("\"event\"") {
                continue;
            }
            if linha.contains("\"error\"") {
                return Err(format!("o QMP recusou {comando}: {}", linha.trim()));
            }
            return Ok(linha);
        }
    }

    /// Toca (clique do botão esquerdo) no ponto (x, y) de uma tela de
    /// `largura` x `altura`. O tablet virtio vai de 0 a 32767 nos dois eixos.
    pub fn tocar(&mut self, x: i32, y: i32, largura: i32, altura: i32) -> Result<(), String> {
        let vx = ((x as f64 + 0.5) * 32768.0 / largura as f64) as i32;
        let vy = ((y as f64 + 0.5) * 32768.0 / altura as f64) as i32;
        self.executar(&format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"abs","data":{{"axis":"x","value":{vx}}}}},{{"type":"abs","data":{{"axis":"y","value":{vy}}}}}]}}}}"#
        ))?;
        for apertado in [true, false] {
            self.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"btn","data":{{"down":{apertado},"button":"left"}}}}]}}}}"#
            ))?;
        }
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    /// Deixa o mouse `nome` do QEMU (como o `info mice` mostra) como o que
    /// recebe os cliques. Os botões vão para o último aparelho ligado que
    /// aceita botões, e a tela de toque virtio pode ter ligado depois da
    /// mesa digitalizadora.
    pub fn escolher_mouse(&mut self, nome: &str) -> Result<(), String> {
        let hmp = |comando: &str| {
            format!(
                r#"{{"execute":"human-monitor-command","arguments":{{"command-line":"{comando}"}}}}"#
            )
        };
        let lista = self.executar(&hmp("info mice"))?;
        let indice = lista
            // O texto vem dentro do JSON, com as quebras de linha escritas assim.
            .split("\\n")
            .find(|l| l.contains(nome))
            .and_then(|l| l.split('#').nth(1))
            .and_then(|l| l.split(':').next())
            .ok_or_else(|| format!("o QEMU não tem o mouse {nome}: {lista}"))?
            .trim()
            .to_string();
        self.executar(&hmp(&format!("mouse_set {indice}")))?;
        Ok(())
    }

    /// Toca com a caneta (a mesa digitalizadora USB, Etapa 14). A mesa
    /// manda o estado dela quando o núcleo lê, e não cada evento: a ponta
    /// fica na tela um pouco, para a leitura pegar o aperto.
    pub fn tocar_com_caneta(
        &mut self,
        x: i32,
        y: i32,
        largura: i32,
        altura: i32,
    ) -> Result<(), String> {
        let vx = ((x as f64 + 0.5) * 32768.0 / largura as f64) as i32;
        let vy = ((y as f64 + 0.5) * 32768.0 / altura as f64) as i32;
        self.executar(&format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"abs","data":{{"axis":"x","value":{vx}}}}},{{"type":"abs","data":{{"axis":"y","value":{vy}}}}}]}}}}"#
        ))?;
        std::thread::sleep(Duration::from_millis(300));
        for apertado in [true, false] {
            self.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"btn","data":{{"down":{apertado},"button":"left"}}}}]}}}}"#
            ))?;
            std::thread::sleep(Duration::from_millis(if apertado { 600 } else { 300 }));
        }
        Ok(())
    }

    /// Arrasta o dedo (o tablet) de `de` até `para`, em passos de até 40
    /// pontos, numa tela de `largura` x `altura`.
    pub fn arrastar(
        &mut self,
        de: (i32, i32),
        para: (i32, i32),
        largura: i32,
        altura: i32,
    ) -> Result<(), String> {
        self.arrastar_ate(de, para, largura, altura, true)
    }

    /// Como [`Qmp::arrastar`], mas sem soltar no fim (para ver a tela no
    /// meio do arraste); [`Qmp::botao`] com `false` solta.
    pub fn arrastar_sem_soltar(
        &mut self,
        de: (i32, i32),
        para: (i32, i32),
        largura: i32,
        altura: i32,
    ) -> Result<(), String> {
        self.arrastar_ate(de, para, largura, altura, false)
    }

    fn arrastar_ate(
        &mut self,
        de: (i32, i32),
        para: (i32, i32),
        largura: i32,
        altura: i32,
        soltar: bool,
    ) -> Result<(), String> {
        let posicao = |q: &mut Self, (x, y): (i32, i32)| {
            let vx = ((x as f64 + 0.5) * 32768.0 / largura as f64) as i32;
            let vy = ((y as f64 + 0.5) * 32768.0 / altura as f64) as i32;
            q.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"abs","data":{{"axis":"x","value":{vx}}}}},{{"type":"abs","data":{{"axis":"y","value":{vy}}}}}]}}}}"#
            ))
        };
        let botao = |q: &mut Self, apertado: bool| {
            q.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"btn","data":{{"down":{apertado},"button":"left"}}}}]}}}}"#
            ))
        };
        posicao(self, de)?;
        botao(self, true)?;
        std::thread::sleep(Duration::from_millis(60));
        let passos = ((para.0 - de.0).abs().max((para.1 - de.1).abs()) / 40).max(1);
        for i in 1..=passos {
            let x = de.0 + (para.0 - de.0) * i / passos;
            let y = de.1 + (para.1 - de.1) * i / passos;
            posicao(self, (x, y))?;
            std::thread::sleep(Duration::from_millis(30));
        }
        if soltar {
            botao(self, false)?;
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(())
    }

    /// Manda eventos da tela de vários dedos (`mtt`): cada um é (tipo, dedo,
    /// número do dedo, eixo, valor), como o QMP pede.
    fn dedos(&mut self, eventos: &[(&str, i32, i32, &str, i32)]) -> Result<(), String> {
        let lista: Vec<String> = eventos
            .iter()
            .map(|(tipo, dedo, numero, eixo, valor)| {
                format!(
                    r#"{{"type":"mtt","data":{{"type":"{tipo}","slot":{dedo},"tracking-id":{numero},"axis":"{eixo}","value":{valor}}}}}"#
                )
            })
            .collect();
        self.executar(&format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{}]}}}}"#,
            lista.join(",")
        ))?;
        Ok(())
    }

    /// Um toque de um dedo só na tela de vários dedos.
    pub fn tocar_com_dedo(
        &mut self,
        x: i32,
        y: i32,
        largura: i32,
        altura: i32,
    ) -> Result<(), String> {
        let (vx, vy) = absoluto(x, y, largura, altura);
        self.dedos(&[
            ("begin", 0, 1, "x", 0),
            ("data", 0, 1, "x", vx),
            ("data", 0, 1, "y", vy),
        ])?;
        std::thread::sleep(Duration::from_millis(60));
        self.dedos(&[("end", 0, -1, "x", 0)])?;
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    /// Arrasta um dedo da tela de vários dedos pelos `pontos`, em passos de
    /// até 20 pontos, parando `pausa` em cada um.
    pub fn arrastar_com_dedo(
        &mut self,
        pontos: &[(i32, i32)],
        pausa: Duration,
        largura: i32,
        altura: i32,
    ) -> Result<(), String> {
        let Some(&(x0, y0)) = pontos.first() else {
            return Ok(());
        };
        let (vx, vy) = absoluto(x0, y0, largura, altura);
        self.dedos(&[
            ("begin", 0, 1, "x", 0),
            ("data", 0, 1, "x", vx),
            ("data", 0, 1, "y", vy),
        ])?;
        std::thread::sleep(pausa);
        let mut de = (x0, y0);
        for &para in &pontos[1..] {
            let passos = ((para.0 - de.0).abs().max((para.1 - de.1).abs()) / 20).max(1);
            for i in 1..=passos {
                let x = de.0 + (para.0 - de.0) * i / passos;
                let y = de.1 + (para.1 - de.1) * i / passos;
                let (vx, vy) = absoluto(x, y, largura, altura);
                self.dedos(&[("data", 0, 1, "x", vx), ("data", 0, 1, "y", vy)])?;
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(pausa);
            de = para;
        }
        self.dedos(&[("end", 0, -1, "x", 0)])?;
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    /// Uma pinça: dois dedos na horizontal, com o meio em `centro`, vão da
    /// distância `de` até `para`, em passos de 10 pontos.
    pub fn pincar(
        &mut self,
        centro: (i32, i32),
        de: i32,
        para: i32,
        largura: i32,
        altura: i32,
    ) -> Result<(), String> {
        let dedos = |d: i32| {
            let a = absoluto(centro.0 - d / 2, centro.1, largura, altura);
            let b = absoluto(centro.0 + d / 2, centro.1, largura, altura);
            (a, b)
        };
        let ((ax, ay), (bx, by)) = dedos(de);
        self.dedos(&[
            ("begin", 0, 1, "x", 0),
            ("data", 0, 1, "x", ax),
            ("data", 0, 1, "y", ay),
            ("begin", 1, 2, "x", 0),
            ("data", 1, 2, "x", bx),
            ("data", 1, 2, "y", by),
        ])?;
        let passo = if para < de { -10 } else { 10 };
        let mut d = de;
        while d != para {
            d = if (para - d).abs() < 10 {
                para
            } else {
                d + passo
            };
            let ((ax, _), (bx, _)) = dedos(d);
            self.dedos(&[
                ("update", 0, 1, "x", 0),
                ("data", 0, 1, "x", ax),
                ("update", 1, 2, "x", 0),
                ("data", 1, 2, "x", bx),
            ])?;
            std::thread::sleep(Duration::from_millis(30));
        }
        self.dedos(&[("end", 0, -1, "x", 0), ("end", 1, -1, "x", 0)])?;
        std::thread::sleep(Duration::from_millis(300));
        Ok(())
    }

    /// Aperta as teclas juntas e solta na ordem contrária (um atalho, como
    /// `["alt", "f4"]`).
    pub fn atalho(&mut self, teclas: &[&str]) -> Result<(), String> {
        let evento = |q: &mut Self, codigo: &str, apertado: bool| {
            q.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"key","data":{{"down":{apertado},"key":{{"type":"qcode","data":"{codigo}"}}}}}}]}}}}"#
            ))
        };
        for t in teclas {
            evento(self, t, true)?;
            std::thread::sleep(Duration::from_millis(40));
        }
        for t in teclas.iter().rev() {
            evento(self, t, false)?;
            std::thread::sleep(Duration::from_millis(40));
        }
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    /// Digita um texto de letras minúsculas, números, espaço, `-` e `.`.
    pub fn digitar(&mut self, texto: &str) -> Result<(), String> {
        for c in texto.chars() {
            let codigo = match c {
                ' ' => "spc".to_string(),
                '-' => "minus".to_string(),
                '.' => "dot".to_string(),
                '/' => "slash".to_string(),
                c => c.to_string(),
            };
            self.tecla(&codigo)?;
        }
        Ok(())
    }

    /// Anda com o mouse (que manda quanto andou, como o PS/2), em passos de
    /// até 100 pontos.
    pub fn mover(&mut self, mut dx: i32, mut dy: i32) -> Result<(), String> {
        while dx != 0 || dy != 0 {
            let (px, py) = (dx.clamp(-100, 100), dy.clamp(-100, 100));
            self.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"rel","data":{{"axis":"x","value":{px}}}}},{{"type":"rel","data":{{"axis":"y","value":{py}}}}}]}}}}"#
            ))?;
            dx -= px;
            dy -= py;
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    /// Aperta ou solta o botão esquerdo do mouse (para arrastar com o
    /// `mover` no meio).
    pub fn botao(&mut self, apertado: bool) -> Result<(), String> {
        self.executar(&format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"btn","data":{{"down":{apertado},"button":"left"}}}}]}}}}"#
        ))?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    /// Aperta e solta o botão esquerdo do mouse onde a seta está.
    pub fn clicar(&mut self) -> Result<(), String> {
        for apertado in [true, false] {
            self.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"btn","data":{{"down":{apertado},"button":"left"}}}}]}}}}"#
            ))?;
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    /// Aperta e solta a tecla `codigo` (os nomes do QEMU: "right", "ret",
    /// "equal", "esc"...).
    pub fn tecla(&mut self, codigo: &str) -> Result<(), String> {
        for apertado in [true, false] {
            self.executar(&format!(
                r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"key","data":{{"down":{apertado},"key":{{"type":"qcode","data":"{codigo}"}}}}}}]}}}}"#
            ))?;
        }
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    /// Tira uma captura da tela (PPM) e lê.
    /// A captura de uma das saídas da placa de vídeo `video` (o segundo
    /// monitor é a saída 1).
    pub fn captura_da_saida(&mut self, arquivo: &Path, saida: u32) -> Result<Captura, String> {
        let _ = std::fs::remove_file(arquivo);
        self.executar(&format!(
            r#"{{"execute":"screendump","arguments":{{"filename":"{}","device":"video","head":{saida}}}}}"#,
            arquivo.display()
        ))?;
        let bytes = std::fs::read(arquivo).map_err(|e| format!("lendo a captura da tela: {e}"))?;
        Captura::ler_ppm(&bytes)
    }

    /// Captura a tela até o ponto (x, y) ter a cor esperada, por até
    /// `limite`: numa máquina lenta, o desenho novo (um tema trocado, por
    /// exemplo) pode demorar a chegar à tela.
    pub fn esperar_cor(
        &mut self,
        arquivo: &Path,
        x: usize,
        y: usize,
        esperada: u32,
        limite: std::time::Duration,
    ) -> Result<(), String> {
        self.esperar_cor_da_saida(arquivo, None, x, y, esperada, limite)
    }

    /// O mesmo que [`Self::esperar_cor`], numa das saídas da placa de vídeo
    /// (`None`: a tela principal).
    pub fn esperar_cor_da_saida(
        &mut self,
        arquivo: &Path,
        saida: Option<u32>,
        x: usize,
        y: usize,
        esperada: u32,
        limite: std::time::Duration,
    ) -> Result<(), String> {
        let comeco = std::time::Instant::now();
        loop {
            let captura = match saida {
                Some(n) => self.captura_da_saida(arquivo, n)?,
                None => self.captura(arquivo)?,
            };
            match captura.confere(x, y, esperada) {
                Ok(()) => return Ok(()),
                Err(e) if comeco.elapsed() >= limite => return Err(e),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(250)),
            }
        }
    }

    pub fn captura(&mut self, arquivo: &Path) -> Result<Captura, String> {
        let _ = std::fs::remove_file(arquivo);
        self.executar(&format!(
            r#"{{"execute":"screendump","arguments":{{"filename":"{}"}}}}"#,
            arquivo.display()
        ))?;
        let bytes = std::fs::read(arquivo).map_err(|e| format!("lendo a captura da tela: {e}"))?;
        Captura::ler_ppm(&bytes)
    }
}

/// Uma captura da tela, em RGB.
pub struct Captura {
    pub largura: usize,
    pub altura: usize,
    pontos: Vec<u8>,
}

impl Captura {
    fn ler_ppm(bytes: &[u8]) -> Result<Self, String> {
        // Cabeçalho: "P6\n<largura> <altura>\n255\n".
        let mut campos = Vec::new();
        let mut i = 0;
        while campos.len() < 4 && i < bytes.len() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let inicio = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            campos.push(String::from_utf8_lossy(&bytes[inicio..i]).into_owned());
        }
        if campos.len() < 4 || campos[0] != "P6" {
            return Err("a captura da tela não é um PPM".into());
        }
        let largura: usize = campos[1].parse().map_err(|_| "largura inválida")?;
        let altura: usize = campos[2].parse().map_err(|_| "altura inválida")?;
        let pontos = bytes[i + 1..].to_vec();
        if pontos.len() < largura * altura * 3 {
            return Err("a captura da tela veio cortada".into());
        }
        Ok(Self {
            largura,
            altura,
            pontos,
        })
    }

    /// A cor do ponto (x, y), como `0xRRGGBB`.
    pub fn cor(&self, x: usize, y: usize) -> u32 {
        let (x, y) = (x.min(self.largura - 1), y.min(self.altura - 1));
        let i = (y * self.largura + x) * 3;
        u32::from_be_bytes([0, self.pontos[i], self.pontos[i + 1], self.pontos[i + 2]])
    }

    /// Se o ponto (x, y) tem a cor `esperada` (com uma pequena folga).
    pub fn confere(&self, x: usize, y: usize, esperada: u32) -> Result<(), String> {
        let achada = self.cor(x, y);
        let perto = (0..3).all(|i| {
            let a = (achada >> (8 * i)) & 0xff;
            let b = (esperada >> (8 * i)) & 0xff;
            a.abs_diff(b) <= 8
        });
        if perto {
            Ok(())
        } else {
            Err(format!(
                "na tela, o ponto ({x}, {y}) tem a cor {achada:06x}, e devia ter {esperada:06x}"
            ))
        }
    }
}

/// Um ponto da tela nos valores do QMP para posição absoluta (0 a 32767).
fn absoluto(x: i32, y: i32, largura: i32, altura: i32) -> (i32, i32) {
    let vx = ((x as f64 + 0.5) * 32768.0 / largura as f64) as i32;
    let vy = ((y as f64 + 0.5) * 32768.0 / altura as f64) as i32;
    (vx, vy)
}
