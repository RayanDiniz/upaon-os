//! `vitral`: o compositor gráfico do Upaon (Etapa 10). É o único programa
//! que desenha direto na tela.
//!
//! `vitral [app...]` (sem apps, abre a `calculadora`):
//!
//! 1. pega a tela inteira (`abrir_tela`, só a raiz; por enquanto, pelo
//!    `elevar`) e desenha a barra de status com a marca e o relógio;
//! 2. roda o serviço `entrada` com a saída ligada ao canal do `vitral`;
//! 3. roda cada app com uma janela: uma memória compartilhada do tamanho da
//!    área abaixo da barra, que o app desenha;
//! 4. junta numa fila só as mensagens da `entrada` e dos apps: repassa o
//!    toque e as teclas ao app da frente, copia para a tela o que o app
//!    avisa que mudou e, com Esc (Voltar), pede para o app da frente fechar;
//! 5. com um mouse que anda (o PS/2, Etapa 11), desenha a seta por cima
//!    de tudo, onde a `entrada` disser.
//!
//! Quando o último app termina, o `vitral` termina, e o núcleo devolve a
//! tela ao console. Por enquanto cada app ocupa a área toda, um na frente
//! do outro, como num celular; as janelas que se movem vêm com a edição
//! Desktop (Etapa 12).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libtela::desenho::largura_texto;
use libtela::protocolo::Leitor;
use libtela::{Mensagem, Retangulo, Superficie, Tecla, cor};
use libupaon::abi::InfoTela;
use libupaon::arquivos::{Arquivo, criar_canal};
use libupaon::eimprimirln;
use libupaon::processo::{self, HERDAR};

libupaon::programa!(principal);

const PASTA_PROGRAMAS: &str = "/sistema/atual/bin";
const ALTURA_BARRA: i32 = 32;

/// A seta do mouse: `#` é a borda preta, `.` o miolo branco e o espaço
/// deixa ver o que está embaixo.
const SETA: [&[u8; 12]; 19] = [
    b"#           ",
    b"##          ",
    b"#.#         ",
    b"#..#        ",
    b"#...#       ",
    b"#....#      ",
    b"#.....#     ",
    b"#......#    ",
    b"#.......#   ",
    b"#........#  ",
    b"#.........# ",
    b"#..........#",
    b"#......#####",
    b"#...#..#    ",
    b"#..# #..#   ",
    b"#.#  #..#   ",
    b"##    #..#  ",
    b"      #..#  ",
    b"       ##   ",
];
const SETA_LARGURA: i32 = 12;
const SETA_ALTURA: i32 = 19;

struct App {
    nome: String,
    pid: u32,
    id: u32,
    eventos: Arquivo,
    pontos: *const u32,
}

struct Vitral {
    info: InfoTela,
    tela: Superficie,
    apps: Vec<App>,
    minuto: Option<u64>,
    /// Onde a seta do mouse está, depois que o mouse andou pela primeira vez.
    seta: Option<(i32, i32)>,
    /// Os pontos da tela debaixo da seta desenhada, e onde.
    debaixo_da_seta: Option<((i32, i32), Vec<u32>)>,
    /// O que mudou na tela e ainda não foi mandado para o dispositivo.
    sujo: Option<Retangulo>,
}

fn principal() -> i32 {
    let mut nomes: Vec<&str> = libupaon::argumentos().skip(1).collect();
    if nomes.is_empty() {
        nomes.push("calculadora");
    }
    let info = match libupaon::tela::abrir() {
        Ok(info) => info,
        Err(libupaon::Erro::SemPermissao) => {
            eimprimirln!("vitral: só a raiz pega a tela (experimente: elevar vitral)");
            return 1;
        }
        Err(e) => {
            eimprimirln!("vitral: não consegui pegar a tela: {e}");
            return 1;
        }
    };
    eimprimirln!("vitral: tela {}x{}", info.largura, info.altura);
    // SEGURANÇA: o núcleo mapeou a tela inteira (passo x altura bytes) só
    // para este processo.
    let tela = unsafe {
        Superficie::nova(
            info.endereco as *mut u32,
            info.largura as i32,
            info.altura as i32,
            (info.passo / 4) as i32,
        )
    };
    let mut vitral = Vitral {
        info,
        tela,
        apps: Vec::new(),
        minuto: None,
        seta: None,
        debaixo_da_seta: None,
        sujo: None,
    };
    vitral.desenhar_fundo();
    vitral.mandar();

    let (pedidos, escrita) = match criar_canal() {
        Ok(pontas) => pontas,
        Err(e) => {
            eimprimirln!("vitral: não consegui criar o canal: {e}");
            return 1;
        }
    };
    let largura = format!("{}", info.largura);
    let altura = format!("{}", info.altura);
    let entrada = match processo::criar(
        &format!("{PASTA_PROGRAMAS}/entrada"),
        &["entrada", &largura, &altura],
        [HERDAR, escrita.descritor() as i64, HERDAR],
    ) {
        Ok(pid) => pid,
        Err(e) => {
            eimprimirln!("vitral: não consegui rodar o serviço entrada: {e}");
            return 1;
        }
    };
    for (n, nome) in nomes.iter().enumerate() {
        if let Err(e) = vitral.abrir_app(nome, n as u32 + 1, &escrita) {
            eimprimirln!("vitral: não consegui abrir {nome}: {e}");
        }
    }
    // Só os filhos escrevem no canal agora.
    drop(escrita);

    let mut leitor = Leitor::novo(pedidos.descritor());
    while !vitral.apps.is_empty() {
        let Some(mensagem) = leitor.proxima() else {
            break;
        };
        vitral.esconder_seta();
        vitral.tratar(mensagem);
        vitral.mostrar_seta();
        vitral.mandar();
    }
    let _ = processo::matar(entrada);
    let _ = processo::esperar(entrada, false);
    eimprimirln!("vitral: fim");
    0
}

impl Vitral {
    /// A cor no formato da tela (o virtio-gpu usa `0x00RRGGBB`; a tela de
    /// outro firmware pode trocar o vermelho com o azul).
    fn nativa(&self, rgb: u32) -> u32 {
        if self.info.deslocamento_r == 16 && self.info.deslocamento_b == 0 {
            return rgb;
        }
        let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
        r << self.info.deslocamento_r
            | g << self.info.deslocamento_g
            | b << self.info.deslocamento_b
    }

    fn area(&self) -> Retangulo {
        Retangulo::novo(
            0,
            ALTURA_BARRA,
            self.tela.largura,
            self.tela.altura - ALTURA_BARRA,
        )
    }

    fn desenhar_fundo(&mut self) {
        let fundo = self.nativa(cor::FUNDO);
        let area = self.area();
        self.tela.preencher(area, fundo);
        self.desenhar_barra();
        self.marcar(Retangulo::novo(0, 0, self.tela.largura, self.tela.altura));
    }

    /// Junta `r` ao que precisa ir para o dispositivo.
    fn marcar(&mut self, r: Retangulo) {
        self.sujo = Some(match self.sujo {
            None => r,
            Some(s) => {
                let x0 = s.x.min(r.x);
                let y0 = s.y.min(r.y);
                let x1 = (s.x + s.largura).max(r.x + r.largura);
                let y1 = (s.y + s.altura).max(r.y + r.altura);
                Retangulo::novo(x0, y0, x1 - x0, y1 - y0)
            }
        });
    }

    /// Manda ao dispositivo o que mudou (no virtio-gpu; na tela do UEFI o
    /// desenho já aparece direto).
    fn mandar(&mut self) {
        let Some(r) = self.sujo.take() else {
            return;
        };
        let x0 = r.x.clamp(0, self.tela.largura);
        let y0 = r.y.clamp(0, self.tela.altura);
        let x1 = (r.x + r.largura).clamp(0, self.tela.largura);
        let y1 = (r.y + r.altura).clamp(0, self.tela.altura);
        if x1 > x0 && y1 > y0 {
            let _ = libupaon::tela::trocar_quadro(
                x0 as u32,
                y0 as u32,
                (x1 - x0) as u32,
                (y1 - y0) as u32,
            );
        }
    }

    /// Põe de volta o que estava debaixo da seta.
    fn esconder_seta(&mut self) {
        let Some(((sx, sy), pontos)) = self.debaixo_da_seta.take() else {
            return;
        };
        let mut i = 0;
        for y in sy..sy + SETA_ALTURA {
            for x in sx..sx + SETA_LARGURA {
                self.tela.pintar(x, y, pontos[i]);
                i += 1;
            }
        }
        self.marcar(Retangulo::novo(sx, sy, SETA_LARGURA, SETA_ALTURA));
    }

    /// Guarda o que está debaixo da seta e a desenha.
    fn mostrar_seta(&mut self) {
        let Some((sx, sy)) = self.seta else {
            return;
        };
        let mut pontos = Vec::with_capacity((SETA_LARGURA * SETA_ALTURA) as usize);
        for y in sy..sy + SETA_ALTURA {
            for x in sx..sx + SETA_LARGURA {
                pontos.push(self.tela.ponto(x, y));
            }
        }
        let (preto, branco) = (self.nativa(0x000000), self.nativa(cor::BRANCO));
        for (dy, linha) in SETA.iter().enumerate() {
            for (dx, &c) in linha.iter().enumerate() {
                let cor = match c {
                    b'#' => preto,
                    b'.' => branco,
                    _ => continue,
                };
                self.tela.pintar(sx + dx as i32, sy + dy as i32, cor);
            }
        }
        self.debaixo_da_seta = Some(((sx, sy), pontos));
        self.marcar(Retangulo::novo(sx, sy, SETA_LARGURA, SETA_ALTURA));
    }

    /// A barra de status: a marca à esquerda e o relógio à direita.
    fn desenhar_barra(&mut self) {
        let barra = Retangulo::novo(0, 0, self.tela.largura, ALTURA_BARRA);
        let (fundo, branco, cinza, vermelho) = (
            self.nativa(0x0b0c0f),
            self.nativa(cor::BRANCO),
            self.nativa(cor::CINZA),
            self.nativa(cor::VERMELHO),
        );
        self.tela.preencher(barra, fundo);
        self.tela.texto("Upaon", 12, 8, 2, branco);
        self.tela
            .preencher(Retangulo::novo(12 + 5 * 16 + 2, 8 + 12, 4, 4), vermelho);
        let segundos = libupaon::relogio().unwrap_or(0);
        self.minuto = Some(segundos / 60);
        let (_, _, _, hora, minuto, _) = libupaon::data(segundos);
        let relogio = format!("{hora:02}:{minuto:02} UTC");
        let x = self.tela.largura - 12 - largura_texto(&relogio, 2);
        self.tela.texto(&relogio, x, 8, 2, cinza);
    }

    fn abrir_app(&mut self, nome: &str, n: u32, saida: &Arquivo) -> Result<(), libupaon::Erro> {
        let area = self.area();
        let nome_memoria = format!("vitral{}-{n}", libupaon::meu_pid());
        let bytes = (area.largura * area.altura * 4) as usize;
        let pontos = libupaon::tela::compartilhar(&nome_memoria, bytes, None)? as *const u32;
        let (leitura, eventos) = criar_canal()?;
        let pid = processo::criar(
            &format!("{PASTA_PROGRAMAS}/{nome}"),
            &[nome],
            [leitura.descritor() as i64, saida.descritor() as i64, HERDAR],
        )?;
        drop(leitura);
        let mut campo = [0u8; 16];
        let b = nome_memoria.as_bytes();
        campo[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
        Mensagem::Janela {
            id: n,
            largura: area.largura as u32,
            altura: area.altura as u32,
            nome: campo,
        }
        .enviar(eventos.descritor())?;
        eimprimirln!("vitral: abri {nome} (processo {pid})");
        self.apps.push(App {
            nome: nome.into(),
            pid,
            id: n,
            eventos,
            pontos,
        });
        Ok(())
    }

    fn tratar(&mut self, mensagem: Mensagem) {
        match mensagem {
            Mensagem::Toque { fase, x, y } => {
                if y >= ALTURA_BARRA
                    && let Some(app) = self.apps.last()
                {
                    let _ = Mensagem::Toque {
                        fase,
                        x,
                        y: y - ALTURA_BARRA,
                    }
                    .enviar(app.eventos.descritor());
                }
            }
            Mensagem::Tecla {
                tecla: Tecla::Voltar,
                apertada: true,
            } => {
                if let Some(app) = self.apps.last() {
                    let _ = Mensagem::Fechar.enviar(app.eventos.descritor());
                }
            }
            Mensagem::Tecla { .. } => {
                if let Some(app) = self.apps.last() {
                    let _ = mensagem.enviar(app.eventos.descritor());
                }
            }
            Mensagem::Ponteiro { x, y } => self.seta = Some((x, y)),
            Mensagem::Tique => {
                let agora = libupaon::relogio().unwrap_or(0) / 60;
                if Some(agora) != self.minuto {
                    self.desenhar_barra();
                    self.marcar(Retangulo::novo(0, 0, self.tela.largura, ALTURA_BARRA));
                }
                self.recolher();
            }
            Mensagem::Quadro {
                id,
                x,
                y,
                largura,
                altura,
            } => {
                if self.apps.last().is_some_and(|a| a.id == id) {
                    self.copiar(Retangulo::novo(
                        x as i32,
                        y as i32,
                        largura as i32,
                        altura as i32,
                    ));
                }
            }
            Mensagem::Pronto { id } => {
                if let Some(app) = self.apps.iter().find(|a| a.id == id) {
                    eimprimirln!("vitral: {} pronto", app.nome);
                }
                if self.apps.last().is_some_and(|a| a.id == id) {
                    self.copiar_tudo();
                }
            }
            Mensagem::Saiu { id } => {
                if let Some(i) = self.apps.iter().position(|a| a.id == id) {
                    let app = self.apps.remove(i);
                    let _ = processo::esperar(app.pid, false);
                    eimprimirln!("vitral: {} saiu", app.nome);
                    self.mostrar_frente();
                }
            }
            _ => {}
        }
    }

    /// Recolhe os apps que terminaram sem avisar (por um erro, por exemplo).
    fn recolher(&mut self) {
        while let Ok(Some((pid, codigo))) = processo::esperar(0, true) {
            if let Some(i) = self.apps.iter().position(|a| a.pid == pid) {
                let app = self.apps.remove(i);
                eimprimirln!("vitral: {} terminou (código {codigo})", app.nome);
                self.mostrar_frente();
            }
        }
    }

    /// Mostra o app que ficou na frente, ou o fundo.
    fn mostrar_frente(&mut self) {
        if self.apps.is_empty() {
            let fundo = self.nativa(cor::FUNDO);
            let area = self.area();
            self.tela.preencher(area, fundo);
            self.marcar(area);
        } else {
            self.copiar_tudo();
        }
    }

    fn copiar_tudo(&mut self) {
        let area = self.area();
        self.copiar(Retangulo::novo(0, 0, area.largura, area.altura));
    }

    /// Copia um retângulo da janela do app da frente para a tela e manda
    /// para o dispositivo.
    fn copiar(&mut self, r: Retangulo) {
        let Some(app) = self.apps.last() else {
            return;
        };
        let area = self.area();
        let x0 = r.x.clamp(0, area.largura);
        let y0 = r.y.clamp(0, area.altura);
        let x1 = (r.x + r.largura).clamp(0, area.largura);
        let y1 = (r.y + r.altura).clamp(0, area.altura);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let converter = !(self.info.deslocamento_r == 16 && self.info.deslocamento_b == 0);
        for y in y0..y1 {
            for x in x0..x1 {
                // SEGURANÇA: (x, y) está dentro da janela, que tem
                // area.largura x area.altura pontos.
                let rgb = unsafe {
                    app.pontos
                        .add((y * area.largura + x) as usize)
                        .read_volatile()
                };
                let valor = if converter { self.nativa(rgb) } else { rgb };
                self.tela.pintar(x, y + ALTURA_BARRA, valor);
            }
        }
        self.marcar(Retangulo::novo(x0, y0 + ALTURA_BARRA, x1 - x0, y1 - y0));
    }
}
