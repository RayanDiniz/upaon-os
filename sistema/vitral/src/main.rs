//! `vitral`: o compositor gráfico e a área de trabalho do Upaon (Etapas 10
//! e 12). É o único programa que desenha direto na tela.
//!
//! `vitral [app...]` pega a tela inteira (`abrir_tela`, só a raiz; por
//! enquanto, pelo `elevar`), roda o serviço `entrada` com a saída ligada ao
//! canal do `vitral` e mostra a área de trabalho:
//!
//! - o fundo, com a marca do Upaon;
//! - a barra de tarefas embaixo: o botão Início (o menu com os apps de
//!   `/config/vitral/apps.toml` e "Sair"), um botão para cada janela aberta
//!   e o relógio;
//! - uma janela para cada app, com a barra de título (o nome e os botões de
//!   minimizar, maximizar e fechar). A janela se move arrastando a barra de
//!   título e muda de tamanho pelo canto de baixo à direita, com o mouse ou
//!   com o dedo; dois toques na barra de título maximizam.
//!
//! Com dois dedos numa tela de toque, a pinça muda o tamanho da janela que
//! está entre os dedos, a partir do meio dela.
//!
//! Atalhos: a tecla do sistema (ou Ctrl+Esc) abre o menu, Alt+Tab passa
//! para a próxima janela e Alt+F4 fecha a janela em foco. O resto das
//! teclas vai para a janela em foco, e o toque vai para a janela tocada.
//!
//! Cada app desenha numa memória compartilhada do tamanho da janela e avisa
//! o que mudou (`Quadro`); o `vitral` junta o fundo, as janelas (de baixo
//! para cima), a barra e o menu numa imagem só e copia para a tela só o
//! pedaço que mudou. Com um mouse que anda (o PS/2 e o USB), a seta fica
//! por cima de tudo, onde a `entrada` disser.
//!
//! "Sair" no menu fecha os apps e o `vitral`, e o núcleo devolve a tela ao
//! console.
//!
//! `vitral --sessao` é a área de trabalho que o `farol` abre no boot: ela
//! começa na tela de entrada (usuário e senha), roda os apps com a conta de
//! quem entrou, e "Sair" volta para a tela de entrada. O menu ganha
//! "Desligar". Sem tela, o `vitral --sessao` avisa e termina sem erro.

#![no_std]
#![no_main]

extern crate alloc;

mod catalogo;
mod entrar;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libtela::desenho::largura_texto;
use libtela::protocolo::Leitor;
use libtela::{Fase, Mensagem, Retangulo, Superficie, Tecla, cor, modificador};
use libupaon::abi::InfoTela;
use libupaon::arquivos::{Arquivo, criar_canal};
use libupaon::eimprimirln;
use libupaon::processo::{self, HERDAR};

use entrar::{Pedido, Sessao, TelaDeEntrada};

libupaon::programa!(principal);

const PASTA_PROGRAMAS: &str = "/sistema/atual/bin";
const ALTURA_BARRA: i32 = 40;
const ALTURA_TITULO: i32 = 30;
const LARGURA_INICIO: i32 = 112;
const LARGURA_BOTAO_JANELA: i32 = 168;
const LARGURA_MENU: i32 = 260;
const ALTURA_ITEM: i32 = 36;
/// O canto de baixo à direita que muda o tamanho da janela.
const CANTO: i32 = 18;
const MENOR_JANELA: (i32, i32) = (220, 140);
/// Dois toques na barra de título com menos que isto (ms) maximizam.
const DUPLO_TOQUE_MS: u64 = 400;

const COR_BARRA: u32 = 0x0b0c0f;
const COR_TITULO_FOCO: u32 = 0x26272f;
const COR_TITULO: u32 = 0x17181d;
const COR_BORDA_FOCO: u32 = 0x3a3b45;
const COR_FECHAR_FOCO: u32 = 0x3b1d22;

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

/// Uma janela aberta: o app e onde ele aparece.
struct App {
    nome: String,
    programa: String,
    pid: u32,
    id: u32,
    eventos: Arquivo,
    /// A memória da janela (largura x altura pontos, `0x00RRGGBB`).
    pontos: *mut u32,
    /// Quantas memórias a janela já teve (para o nome da próxima).
    trocas: u32,
    /// A área do app na tela (sem a barra de título e a borda).
    area: Retangulo,
    minimizada: bool,
    /// Maximizada: onde estava antes.
    antes: Option<Retangulo>,
    /// O app ainda não desenhou no tamanho atual.
    sem_desenho: bool,
}

impl App {
    /// A janela inteira: borda, barra de título e área.
    fn moldura(&self) -> Retangulo {
        moldura_de(self.area)
    }

    fn titulo(&self) -> Retangulo {
        Retangulo::novo(
            self.area.x,
            self.area.y - ALTURA_TITULO,
            self.area.largura,
            ALTURA_TITULO,
        )
    }

    /// Os botões da barra de título: minimizar, maximizar e fechar.
    fn botoes(&self) -> [Retangulo; 3] {
        let t = self.titulo();
        let lado = ALTURA_TITULO;
        let x = t.x + t.largura - 3 * lado;
        [
            Retangulo::novo(x, t.y, lado, lado),
            Retangulo::novo(x + lado, t.y, lado, lado),
            Retangulo::novo(x + 2 * lado, t.y, lado, lado),
        ]
    }

    fn canto(&self) -> Retangulo {
        let m = self.moldura();
        Retangulo::novo(
            m.x + m.largura - CANTO,
            m.y + m.altura - CANTO,
            CANTO,
            CANTO,
        )
    }
}

/// A janela inteira de uma área: a borda e a barra de título em volta.
fn moldura_de(area: Retangulo) -> Retangulo {
    Retangulo::novo(
        area.x - 1,
        area.y - ALTURA_TITULO - 1,
        area.largura + 2,
        area.altura + ALTURA_TITULO + 2,
    )
}

/// A área de uma janela inteira (o contrário de `moldura_de`).
fn area_de(moldura: Retangulo) -> Retangulo {
    Retangulo::novo(
        moldura.x + 1,
        moldura.y + ALTURA_TITULO + 1,
        moldura.largura - 2,
        moldura.altura - ALTURA_TITULO - 2,
    )
}

/// O que um toque que começou na barra de título ou no canto está fazendo.
enum Arraste {
    Mover {
        id: u32,
        dx: i32,
        dy: i32,
    },
    /// `dx` e `dy`: do dedo até o canto da área, para o canto não pular
    /// para baixo do dedo.
    Redimensionar {
        id: u32,
        nova: Retangulo,
        dx: i32,
        dy: i32,
    },
    /// Dois dedos na janela: a área do começo, a distância do começo entre
    /// os dedos e a moldura nova (só o contorno, até os dedos saírem).
    Pinca {
        id: u32,
        inicio: Retangulo,
        distancia: u32,
        nova: Retangulo,
    },
}

/// Para onde vão os toques até o dedo sair.
enum Toque {
    Nenhum,
    App(u32),
    Arraste(Arraste),
    /// Começou na barra, no menu ou no fundo: o resto do toque é ignorado.
    Ignorado,
}

struct Vitral {
    info: InfoTela,
    tela: Superficie,
    /// A imagem montada (no formato da tela), copiada para a tela por
    /// pedaços.
    quadro: Vec<u32>,
    largura: i32,
    altura: i32,
    /// As janelas, da de baixo para a de cima.
    apps: Vec<App>,
    foco: Option<u32>,
    catalogo: Vec<catalogo::Entrada>,
    menu: bool,
    /// O item do menu escolhido pelas setas.
    item_menu: usize,
    toque: Toque,
    /// O último toque numa barra de título (id e quando), para o duplo
    /// toque.
    ultimo_titulo: Option<(u32, u64)>,
    proximo_id: u32,
    abertas: u32,
    minuto: Option<u64>,
    /// Onde a seta do mouse está, depois que o mouse andou pela primeira vez.
    seta: Option<(i32, i32)>,
    /// Os pontos da tela debaixo da seta desenhada, e onde.
    debaixo_da_seta: Option<((i32, i32), Vec<u32>)>,
    /// O que mudou na tela e ainda não foi mandado para o dispositivo.
    sujo: Option<Retangulo>,
    /// A ponta de escrita do canal do `vitral`, que cada app novo recebe.
    saida: Arquivo,
    sair: bool,
    /// Aberto pelo `farol` (`--sessao`): com a tela de entrada.
    modo_sessao: bool,
    /// Com quem os apps rodam (quem entrou, ou quem rodou o `elevar
    /// vitral`).
    sessao: Option<Sessao>,
    /// A tela de entrada, enquanto ninguém entrou.
    tela_de_entrada: Option<TelaDeEntrada>,
    /// O processo do serviço `entrada`.
    entrada: Option<u32>,
}

fn principal() -> i32 {
    let mut nomes: Vec<&str> = libupaon::argumentos().skip(1).collect();
    let modo_sessao = nomes.first() == Some(&"--sessao");
    if modo_sessao {
        nomes.clear();
    }
    let info = match libupaon::tela::abrir() {
        Ok(info) => info,
        // O farol abre a área de trabalho em todo aparelho; sem tela, ela
        // só não abre.
        Err(e) if modo_sessao => {
            eimprimirln!("vitral: a área de trabalho não abre: {e}");
            return 0;
        }
        Err(libupaon::Erro::JaExiste) => {
            eimprimirln!(
                "vitral: a tela já está com outro programa (a área de trabalho já está aberta?)"
            );
            return 1;
        }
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
    let (pedidos, escrita) = match criar_canal() {
        Ok(pontas) => pontas,
        Err(e) => {
            eimprimirln!("vitral: não consegui criar o canal: {e}");
            return 1;
        }
    };
    let (largura, altura) = (info.largura as i32, info.altura as i32);
    let mut vitral = Vitral {
        info,
        tela,
        quadro: vec![0u32; (largura * altura) as usize],
        largura,
        altura,
        apps: Vec::new(),
        foco: None,
        catalogo: catalogo::ler(),
        menu: false,
        item_menu: 0,
        toque: Toque::Nenhum,
        ultimo_titulo: None,
        proximo_id: 1,
        abertas: 0,
        minuto: None,
        seta: None,
        debaixo_da_seta: None,
        sujo: None,
        saida: escrita,
        sair: false,
        modo_sessao,
        sessao: None,
        tela_de_entrada: modo_sessao.then(TelaDeEntrada::nova),
        entrada: None,
    };
    // Pelo `elevar vitral`: os apps rodam com a conta de quem chamou.
    let eu = libupaon::usuario::quem_sou();
    if !modo_sessao && eu.uid != 0 {
        let quantos = (eu.quantos_grupos as usize).min(eu.grupos.len());
        vitral.sessao = Some(Sessao {
            nome: String::new(),
            uid: eu.uid,
            gid: eu.gid,
            grupos: eu.grupos[..quantos].to_vec(),
            pasta: String::new(),
        });
    }
    vitral.recompor(vitral.tela_toda());
    vitral.mandar();

    let largura_texto = format!("{largura}");
    let altura_texto = format!("{altura}");
    let entrada = match processo::criar(
        &format!("{PASTA_PROGRAMAS}/entrada"),
        &["entrada", &largura_texto, &altura_texto],
        [HERDAR, vitral.saida.descritor() as i64, HERDAR],
    ) {
        Ok(pid) => pid,
        Err(e) => {
            eimprimirln!("vitral: não consegui rodar o serviço entrada: {e}");
            return 1;
        }
    };
    vitral.entrada = Some(entrada);
    if modo_sessao {
        vitral.anunciar_tela_de_entrada();
    } else {
        for nome in nomes {
            vitral.abrir_app(nome);
        }
        eimprimirln!("vitral: área de trabalho pronta");
    }

    let mut leitor = Leitor::novo(pedidos.descritor());
    while !vitral.sair {
        let Some(mensagem) = leitor.proxima() else {
            break;
        };
        vitral.esconder_seta();
        vitral.tratar(mensagem);
        vitral.mostrar_seta();
        vitral.mandar();
    }
    vitral.fechar_tudo();
    if let Some(entrada) = vitral.entrada.take() {
        let _ = processo::matar(entrada);
        let _ = processo::esperar(entrada, false);
    }
    eimprimirln!("vitral: fim");
    0
}

/// A parte comum de dois retângulos (vazia se não se tocam).
fn cruzar(a: Retangulo, b: Retangulo) -> Option<Retangulo> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.largura).min(b.x + b.largura);
    let y1 = (a.y + a.altura).min(b.y + b.altura);
    (x1 > x0 && y1 > y0).then(|| Retangulo::novo(x0, y0, x1 - x0, y1 - y0))
}

fn juntar(a: Retangulo, b: Retangulo) -> Retangulo {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = (a.x + a.largura).max(b.x + b.largura);
    let y1 = (a.y + a.altura).max(b.y + b.altura);
    Retangulo::novo(x0, y0, x1 - x0, y1 - y0)
}

/// O texto cortado para caber em `largura` pontos (letras de escala 2).
fn cortar(texto: &str, largura: i32) -> String {
    let mut saida = String::from(texto);
    while largura_texto(&saida, 2) > largura && !saida.is_empty() {
        saida.pop();
    }
    saida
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

    fn tela_toda(&self) -> Retangulo {
        Retangulo::novo(0, 0, self.largura, self.altura)
    }

    /// A área das janelas (a tela sem a barra de tarefas).
    fn area_de_trabalho(&self) -> Retangulo {
        Retangulo::novo(0, 0, self.largura, self.altura - ALTURA_BARRA)
    }

    fn barra(&self) -> Retangulo {
        Retangulo::novo(0, self.altura - ALTURA_BARRA, self.largura, ALTURA_BARRA)
    }

    fn botao_inicio(&self) -> Retangulo {
        Retangulo::novo(
            4,
            self.altura - ALTURA_BARRA + 4,
            LARGURA_INICIO,
            ALTURA_BARRA - 8,
        )
    }

    /// O botão de cada janela na barra, na ordem em que abriram.
    fn botoes_da_barra(&self) -> Vec<(u32, Retangulo)> {
        let mut ids: Vec<u32> = self.apps.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        let x0 = 4 + LARGURA_INICIO + 8;
        let espaco = (self.largura - x0 - 120).max(0);
        let cada = if ids.is_empty() {
            0
        } else {
            (espaco / ids.len() as i32 - 4).min(LARGURA_BOTAO_JANELA)
        };
        ids.iter()
            .enumerate()
            .map(|(i, &id)| {
                let x = x0 + i as i32 * (cada + 4);
                let q = Retangulo::novo(x, self.altura - ALTURA_BARRA + 4, cada, ALTURA_BARRA - 8);
                (id, q)
            })
            .collect()
    }

    /// Os itens do sistema, no fim do menu.
    fn itens_do_sistema(&self) -> &'static [&'static str] {
        if self.modo_sessao {
            &["Desligar", "Sair"]
        } else {
            &["Sair"]
        }
    }

    fn retangulo_menu(&self) -> Retangulo {
        let quantos = self.catalogo.len() + self.itens_do_sistema().len();
        let altura = quantos as i32 * ALTURA_ITEM + 16;
        Retangulo::novo(4, self.altura - ALTURA_BARRA - altura, LARGURA_MENU, altura)
    }

    /// Os itens do menu: os apps do catálogo e, por último, "Sair".
    fn itens_menu(&self) -> Vec<(String, Retangulo)> {
        let menu = self.retangulo_menu();
        let item = |i: usize| {
            Retangulo::novo(
                menu.x + 8,
                menu.y + 8 + i as i32 * ALTURA_ITEM,
                LARGURA_MENU - 16,
                ALTURA_ITEM,
            )
        };
        let mut itens: Vec<(String, Retangulo)> = self
            .catalogo
            .iter()
            .enumerate()
            .map(|(i, e)| (e.nome.clone(), item(i)))
            .collect();
        for (i, nome) in self.itens_do_sistema().iter().enumerate() {
            itens.push(((*nome).into(), item(self.catalogo.len() + i)));
        }
        itens
    }

    fn app(&self, id: u32) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }

    fn app_mut(&mut self, id: u32) -> Option<&mut App> {
        self.apps.iter_mut().find(|a| a.id == id)
    }

    /// Junta `r` ao que precisa ir para o dispositivo.
    fn marcar(&mut self, r: Retangulo) {
        self.sujo = Some(match self.sujo {
            None => r,
            Some(s) => juntar(s, r),
        });
    }

    /// Manda ao dispositivo o que mudou (no virtio-gpu; na tela do UEFI o
    /// desenho já aparece direto).
    fn mandar(&mut self) {
        let Some(r) = self.sujo.take() else {
            return;
        };
        if let Some(r) = cruzar(r, self.tela_toda()) {
            let _ = libupaon::tela::trocar_quadro(
                r.x as u32,
                r.y as u32,
                r.largura as u32,
                r.altura as u32,
            );
        }
    }

    // ---- Montar a imagem ----

    /// Monta de novo o pedaço `r` da imagem e copia para a tela.
    fn recompor(&mut self, r: Retangulo) {
        let Some(r) = cruzar(r, self.tela_toda()) else {
            return;
        };
        let largura = self.largura;
        // SEGURANÇA: a vista começa em (r.x, r.y) da imagem e vai até
        // r.largura x r.altura pontos, dentro dela; o passo é o da imagem.
        let mut vista = unsafe {
            Superficie::nova(
                self.quadro.as_mut_ptr().add((r.y * largura + r.x) as usize),
                r.largura,
                r.altura,
                largura,
            )
        };
        let (ox, oy) = (-r.x, -r.y);
        self.desenhar_fundo(&mut vista, r, ox, oy);
        if let Some(tela) = &self.tela_de_entrada {
            let (l, a) = (self.largura, self.altura);
            tela.desenhar(&mut vista, l, a, ox, oy, |c| self.nativa(c));
        }
        for i in 0..self.apps.len() {
            if !self.apps[i].minimizada && cruzar(self.apps[i].moldura(), r).is_some() {
                self.desenhar_janela(&mut vista, i, r, ox, oy);
            }
        }
        if let Toque::Arraste(Arraste::Redimensionar { nova, .. } | Arraste::Pinca { nova, .. }) =
            self.toque
        {
            self.desenhar_contorno(&mut vista, nova, ox, oy);
        }
        if self.tela_de_entrada.is_none() && cruzar(self.barra(), r).is_some() {
            self.desenhar_barra(&mut vista, ox, oy);
        }
        if self.menu && cruzar(self.retangulo_menu(), r).is_some() {
            self.desenhar_menu(&mut vista, ox, oy);
        }
        // Para a tela, linha por linha.
        for y in r.y..r.y + r.altura {
            let inicio = (y * largura + r.x) as usize;
            for dx in 0..r.largura {
                let ponto = self.quadro[inicio + dx as usize];
                self.tela.pintar(r.x + dx, y, ponto);
            }
        }
        self.marcar(r);
    }

    /// O fundo: um degradê escuro e a marca no meio.
    fn desenhar_fundo(&self, vista: &mut Superficie, r: Retangulo, ox: i32, oy: i32) {
        // Na tela de entrada não há barra: o fundo vai até embaixo, e a
        // marca fica em cima do painel.
        let area = if self.tela_de_entrada.is_some() {
            self.tela_toda()
        } else {
            self.area_de_trabalho()
        };
        for y in r.y..(r.y + r.altura).min(area.altura) {
            let t = (y * 255 / area.altura.max(1)) as u32;
            let cor = self.nativa(libtela::desenho::misturar(0x15161c, 0x0b0c0f, t));
            vista.preencher(Retangulo::novo(0, y + oy, r.largura, 1), cor);
        }
        let (cx, mut cy) = area.centro();
        if self.tela_de_entrada.is_some() {
            cy = TelaDeEntrada::painel(self.largura, self.altura).y - 70;
        }
        let escala = 6;
        let largura = largura_texto("Upaon", escala);
        let x = cx - largura / 2;
        let y = cy - 4 * escala;
        let marca = Retangulo::novo(x - 8, y - 8, largura + 40, 8 * escala + 16);
        if cruzar(marca, r).is_some() {
            vista.texto("Upaon", x + ox, y + oy, escala, self.nativa(0x2a2b33));
            let ponto = Retangulo::novo(
                x + largura + 6 + ox,
                y + 6 * escala + oy,
                2 * escala,
                2 * escala,
            );
            vista.preencher(ponto, self.nativa(0x5a1a20));
        }
    }

    fn desenhar_janela(&self, vista: &mut Superficie, i: usize, r: Retangulo, ox: i32, oy: i32) {
        let app = &self.apps[i];
        let foco = self.foco == Some(app.id);
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let borda = self.nativa(if foco { COR_BORDA_FOCO } else { cor::BORDA });
        vista.preencher(desloca(app.moldura()), borda);
        let titulo = app.titulo();
        let fundo_titulo = self.nativa(if foco { COR_TITULO_FOCO } else { COR_TITULO });
        vista.preencher(desloca(titulo), fundo_titulo);
        if cruzar(titulo, r).is_some() {
            let letra = self.nativa(if foco { cor::BRANCO } else { cor::CINZA });
            let nome = cortar(&app.nome, titulo.largura - 3 * ALTURA_TITULO - 20);
            vista.texto(&nome, titulo.x + 10 + ox, titulo.y + 7 + oy, 2, letra);
            let [minimizar, maximizar, fechar] = app.botoes();
            let (cx, cy) = minimizar.centro();
            vista.preencher(Retangulo::novo(cx - 6 + ox, cy + 4 + oy, 12, 2), letra);
            let (cx, cy) = maximizar.centro();
            let quadrado = Retangulo::novo(cx - 6 + ox, cy - 6 + oy, 12, 12);
            vista.preencher(quadrado, letra);
            vista.preencher(quadrado.dentro(2), fundo_titulo);
            if foco {
                vista.preencher(desloca(fechar), self.nativa(COR_FECHAR_FOCO));
            }
            let (cx, cy) = fechar.centro();
            for d in -6..=6 {
                for g in 0..2 {
                    vista.pintar(cx + d + g + ox, cy + d + oy, letra);
                    vista.pintar(cx + d + g + ox, cy - d + oy, letra);
                }
            }
        }
        // A área do app.
        let Some(dentro) = cruzar(app.area, r) else {
            return;
        };
        if app.sem_desenho || app.pontos.is_null() {
            vista.preencher(desloca(dentro), self.nativa(cor::FUNDO));
            return;
        }
        let converter = !(self.info.deslocamento_r == 16 && self.info.deslocamento_b == 0);
        let largura = app.area.largura;
        for y in dentro.y..dentro.y + dentro.altura {
            let ay = y - app.area.y;
            for x in dentro.x..dentro.x + dentro.largura {
                let ax = x - app.area.x;
                // SEGURANÇA: (ax, ay) está dentro da janela, que tem
                // area.largura x area.altura pontos.
                let rgb = unsafe { app.pontos.add((ay * largura + ax) as usize).read_volatile() };
                let valor = if converter { self.nativa(rgb) } else { rgb };
                vista.pintar(x + ox, y + oy, valor);
            }
        }
    }

    /// O contorno da janela enquanto ela muda de tamanho.
    fn desenhar_contorno(&self, vista: &mut Superficie, q: Retangulo, ox: i32, oy: i32) {
        let cor = self.nativa(cor::VERMELHO);
        let (x, y, l, a) = (q.x + ox, q.y + oy, q.largura, q.altura);
        for (rx, ry, rl, ra) in [
            (x, y, l, 2),
            (x, y + a - 2, l, 2),
            (x, y, 2, a),
            (x + l - 2, y, 2, a),
        ] {
            vista.preencher(Retangulo::novo(rx, ry, rl, ra), cor);
        }
    }

    fn desenhar_barra(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let barra = self.barra();
        vista.preencher(desloca(barra), self.nativa(COR_BARRA));
        let linha = Retangulo::novo(0, barra.y, self.largura, 1);
        vista.preencher(desloca(linha), self.nativa(cor::BORDA));
        // Início: a marca.
        let inicio = self.botao_inicio();
        let fundo_inicio = if self.menu {
            cor::TECLA_SINAL
        } else {
            cor::PAINEL
        };
        vista.arredondado(desloca(inicio), 6, self.nativa(fundo_inicio), false);
        let branco = self.nativa(cor::BRANCO);
        vista.texto("Upaon", inicio.x + 12 + ox, inicio.y + 8 + oy, 2, branco);
        let ponto = Retangulo::novo(inicio.x + 12 + 82, inicio.y + 8 + 12, 4, 4);
        vista.preencher(desloca(ponto), self.nativa(cor::VERMELHO));
        // As janelas.
        for (id, botao) in self.botoes_da_barra() {
            let Some(app) = self.app(id) else { continue };
            if botao.largura < 24 {
                continue;
            }
            let foco = self.foco == Some(id) && !app.minimizada;
            let fundo = if foco { COR_TITULO_FOCO } else { 0x14151a };
            vista.arredondado(desloca(botao), 6, self.nativa(fundo), false);
            if foco {
                let traco = Retangulo::novo(
                    botao.x + 8,
                    botao.y + botao.altura - 3,
                    botao.largura - 16,
                    2,
                );
                vista.preencher(desloca(traco), self.nativa(cor::VERMELHO));
            }
            let nome = cortar(&app.nome, botao.largura - 16);
            let letra = self.nativa(if app.minimizada {
                0x6b6b74
            } else {
                cor::BRANCO
            });
            vista.texto(&nome, botao.x + 8 + ox, botao.y + 8 + oy, 2, letra);
        }
        // O relógio.
        let segundos = libupaon::relogio().unwrap_or(0);
        let (_, _, _, hora, minuto, _) = libupaon::data(segundos);
        let relogio = format!("{hora:02}:{minuto:02} UTC");
        let x = self.largura - 12 - largura_texto(&relogio, 2);
        vista.texto(
            &relogio,
            x + ox,
            barra.y + 12 + oy,
            2,
            self.nativa(cor::CINZA),
        );
    }

    fn desenhar_menu(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let menu = self.retangulo_menu();
        vista.arredondado(desloca(menu), 10, self.nativa(cor::BORDA), false);
        vista.arredondado(desloca(menu.dentro(1)), 9, self.nativa(cor::PAINEL), false);
        let itens = self.itens_menu();
        let primeiro_do_sistema = self.catalogo.len();
        for (i, (nome, q)) in itens.iter().enumerate() {
            if i == self.item_menu {
                vista.arredondado(desloca(*q), 6, self.nativa(cor::TECLA), false);
            }
            if i == primeiro_do_sistema {
                let linha = Retangulo::novo(q.x + 8, q.y - 1, q.largura - 16, 1);
                vista.preencher(desloca(linha), self.nativa(cor::BORDA));
            }
            let sistema = i >= primeiro_do_sistema;
            let letra = self.nativa(if sistema { cor::CINZA } else { cor::BRANCO });
            vista.texto(nome, q.x + 12 + ox, q.y + 10 + oy, 2, letra);
        }
    }

    // ---- A seta do mouse ----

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

    // ---- Janelas ----

    /// Cria a memória da janela `id` com o tamanho da área e manda ao app.
    fn dar_memoria(&mut self, id: u32) -> Result<(), libupaon::Erro> {
        let meu = libupaon::meu_pid();
        // O app pode rodar com a conta de quem entrou (ou de quem rodou o
        // `elevar vitral`): ela também pode mapear a memória.
        let dono = match &self.sessao {
            Some(sessao) => sessao.uid,
            None => libupaon::usuario::quem_sou().uid,
        };
        let convidado = (dono != 0).then_some(dono);
        let Some(app) = self.app_mut(id) else {
            return Ok(());
        };
        app.trocas += 1;
        let nome = format!("v{meu}j{}t{}", app.id, app.trocas);
        let (largura, altura) = (app.area.largura.max(1), app.area.altura.max(1));
        let bytes = (largura * altura * 4) as usize;
        let pontos = libupaon::tela::compartilhar(&nome, bytes, convidado)? as *mut u32;
        let antiga = core::mem::replace(&mut app.pontos, pontos);
        if !antiga.is_null() {
            let _ = libupaon::tela::desmapear(antiga as *mut u8);
        }
        app.sem_desenho = true;
        let mut campo = [0u8; 16];
        let b = nome.as_bytes();
        campo[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
        Mensagem::Janela {
            id: app.id,
            largura: largura as u32,
            altura: altura as u32,
            nome: campo,
        }
        .enviar(app.eventos.descritor())
    }

    /// Escreve nos erros onde a janela está (para quem acompanha e para os
    /// testes): `vitral: calculadora em 40,70 440x640`.
    fn anunciar(&self, id: u32, o_que: &str) {
        if let Some(app) = self.app(id) {
            let a = app.area;
            eimprimirln!(
                "vitral: {} {o_que} {},{} {}x{}",
                app.programa,
                a.x,
                a.y,
                a.largura,
                a.altura
            );
        }
    }

    /// Abre o app `programa` numa janela nova (o nome e o tamanho vêm do
    /// catálogo).
    fn abrir_app(&mut self, programa: &str) {
        if let Err(e) = self.tentar_abrir(programa) {
            eimprimirln!("vitral: não consegui abrir {programa}: {e}");
        }
    }

    fn tentar_abrir(&mut self, programa: &str) -> Result<(), libupaon::Erro> {
        let entrada = self
            .catalogo
            .iter()
            .find(|e| e.programa == programa)
            .cloned()
            .unwrap_or(catalogo::Entrada {
                nome: programa.into(),
                programa: programa.into(),
                largura: 480,
                altura: 360,
            });
        let trabalho = self.area_de_trabalho();
        let largura = entrada
            .largura
            .clamp(MENOR_JANELA.0, (trabalho.largura - 2).max(MENOR_JANELA.0));
        let altura = entrada.altura.clamp(
            MENOR_JANELA.1,
            (trabalho.altura - ALTURA_TITULO - 2).max(MENOR_JANELA.1),
        );
        // Em cascata, a partir do canto de cima.
        let passo = (self.abertas % 6) as i32 * 32;
        let x = (40 + passo).min(trabalho.largura - largura - 1).max(1);
        let y = (24 + ALTURA_TITULO + passo)
            .min(trabalho.altura - altura - 1)
            .max(ALTURA_TITULO + 1);
        let (leitura, eventos) = criar_canal()?;
        let caminho = format!("{PASTA_PROGRAMAS}/{programa}");
        let descritores = [
            leitura.descritor() as i64,
            self.saida.descritor() as i64,
            HERDAR,
        ];
        let pid = match &self.sessao {
            Some(s) => {
                processo::criar_como(&caminho, &[programa], descritores, s.uid, s.gid, &s.grupos)?
            }
            None => processo::criar(&caminho, &[programa], descritores)?,
        };
        drop(leitura);
        let id = self.proximo_id;
        self.proximo_id += 1;
        self.abertas += 1;
        self.apps.push(App {
            nome: entrada.nome,
            programa: programa.into(),
            pid,
            id,
            eventos,
            pontos: core::ptr::null_mut(),
            trocas: 0,
            area: Retangulo::novo(x, y, largura, altura),
            minimizada: false,
            antes: None,
            sem_desenho: true,
        });
        self.dar_memoria(id)?;
        eimprimirln!("vitral: abri {programa} (processo {pid})");
        self.anunciar(id, "em");
        self.focar(id);
        Ok(())
    }

    /// Põe a janela em cima e em foco (e a mostra, se estava minimizada).
    fn focar(&mut self, id: u32) {
        let Some(i) = self.apps.iter().position(|a| a.id == id) else {
            return;
        };
        let mut app = self.apps.remove(i);
        app.minimizada = false;
        let moldura = app.moldura();
        self.apps.push(app);
        let antigo = self.foco.replace(id);
        if let Some(antigo) = antigo.filter(|&a| a != id)
            && let Some(m) = self.app(antigo).map(|a| a.moldura())
        {
            self.recompor(m);
        }
        self.recompor(moldura);
        let barra = self.barra();
        self.recompor(barra);
    }

    /// Dá o foco à janela de cima que não está minimizada.
    fn focar_a_de_cima(&mut self) {
        self.foco = self.apps.iter().rev().find(|a| !a.minimizada).map(|a| a.id);
        if let Some(m) = self.foco.and_then(|id| self.app(id)).map(|a| a.moldura()) {
            self.recompor(m);
        }
        let barra = self.barra();
        self.recompor(barra);
    }

    fn minimizar(&mut self, id: u32) {
        let Some(app) = self.app_mut(id) else { return };
        app.minimizada = true;
        let m = app.moldura();
        self.recompor(m);
        self.focar_a_de_cima();
    }

    fn alternar_maximizar(&mut self, id: u32) {
        let trabalho = self.area_de_trabalho();
        let Some(app) = self.app_mut(id) else { return };
        let antes = app.moldura();
        match app.antes.take() {
            Some(area) => app.area = area,
            None => {
                app.antes = Some(app.area);
                app.area = Retangulo::novo(
                    0,
                    ALTURA_TITULO,
                    trabalho.largura,
                    trabalho.altura - ALTURA_TITULO,
                );
            }
        }
        let depois = app.moldura();
        let _ = self.dar_memoria(id);
        self.anunciar(id, "redimensionada para");
        self.recompor(juntar(antes, depois));
    }

    /// Muda a área da janela (mover ou redimensionar).
    fn mudar_area(&mut self, id: u32, area: Retangulo) {
        let Some(app) = self.app_mut(id) else { return };
        let antes = app.moldura();
        let mudou_tamanho = (area.largura, area.altura) != (app.area.largura, app.area.altura);
        app.area = area;
        app.antes = None;
        let depois = app.moldura();
        if mudou_tamanho {
            let _ = self.dar_memoria(id);
        }
        self.recompor(juntar(antes, depois));
    }

    fn fechar(&mut self, id: u32) {
        if let Some(app) = self.app(id) {
            let _ = Mensagem::Fechar.enviar(app.eventos.descritor());
        }
    }

    /// Tira a janela de um app que terminou.
    fn remover(&mut self, i: usize) {
        let app = self.apps.remove(i);
        if !app.pontos.is_null() {
            let _ = libupaon::tela::desmapear(app.pontos as *mut u8);
        }
        let do_app = match self.toque {
            Toque::App(id) => id == app.id,
            Toque::Arraste(Arraste::Mover { id, .. } | Arraste::Redimensionar { id, .. }) => {
                id == app.id
            }
            _ => false,
        };
        if do_app {
            self.toque = Toque::Ignorado;
        }
        self.recompor(app.moldura());
        if self.foco == Some(app.id) {
            self.focar_a_de_cima();
        } else {
            let barra = self.barra();
            self.recompor(barra);
        }
    }

    // ---- A sessão ----

    fn anunciar_tela_de_entrada(&self) {
        eimprimirln!(
            "vitral: tela de entrada pronta; {}",
            TelaDeEntrada::lugares(self.largura, self.altura)
        );
    }

    fn atender(&mut self, pedido: Pedido) {
        match pedido {
            Pedido::Nada => {}
            Pedido::Redesenhar => {
                let r = TelaDeEntrada::area(self.largura, self.altura);
                self.recompor(r);
            }
            Pedido::Entrou(sessao) => self.comecar_sessao(sessao),
            Pedido::Desligar => self.desligar(),
        }
    }

    fn comecar_sessao(&mut self, sessao: Sessao) {
        // Os apps começam na pasta pessoal.
        if libupaon::arquivos::mudar_pasta(&sessao.pasta).is_err() {
            let _ = libupaon::arquivos::mudar_pasta("/");
        }
        eimprimirln!("vitral: {} entrou", sessao.nome);
        self.sessao = Some(sessao);
        self.tela_de_entrada = None;
        self.minuto = None;
        self.abertas = 0;
        self.recompor(self.tela_toda());
        eimprimirln!("vitral: área de trabalho pronta");
    }

    /// "Sair" na sessão do farol: fecha os apps e volta à tela de entrada.
    fn encerrar_sessao(&mut self) {
        self.fechar_tudo();
        self.menu = false;
        self.foco = None;
        self.toque = Toque::Nenhum;
        if let Some(sessao) = self.sessao.take() {
            eimprimirln!("vitral: sessão de {} encerrada", sessao.nome);
        }
        let _ = libupaon::arquivos::mudar_pasta("/");
        self.tela_de_entrada = Some(TelaDeEntrada::nova());
        self.recompor(self.tela_toda());
        self.anunciar_tela_de_entrada();
    }

    fn desligar(&mut self) {
        eimprimirln!("vitral: desligando");
        self.fechar_tudo();
        if let Some(entrada) = self.entrada.take() {
            let _ = processo::matar(entrada);
            let _ = processo::esperar(entrada, false);
        }
        let erro = libupaon::desligar();
        eimprimirln!("vitral: não consegui desligar: {erro}");
    }

    fn fechar_tudo(&mut self) {
        for app in &self.apps {
            let _ = Mensagem::Fechar.enviar(app.eventos.descritor());
        }
        // Meio segundo para os apps saírem sozinhos; depois, à força.
        let prazo = libupaon::tempo() + 500;
        while !self.apps.is_empty() && libupaon::tempo() < prazo {
            while let Ok(Some((pid, _))) = processo::esperar(0, true) {
                self.apps.retain(|a| a.pid != pid);
            }
            libupaon::dormir(20);
        }
        for app in &self.apps {
            let _ = processo::matar(app.pid);
            let _ = processo::esperar(app.pid, false);
        }
        self.apps.clear();
    }

    /// A janela de cima no ponto, se houver.
    fn janela_em(&self, x: i32, y: i32) -> Option<u32> {
        self.apps
            .iter()
            .rev()
            .find(|a| !a.minimizada && a.moldura().contem(x, y))
            .map(|a| a.id)
    }

    fn abrir_menu(&mut self, abrir: bool) {
        if self.menu == abrir {
            return;
        }
        self.menu = abrir;
        self.item_menu = 0;
        let r = juntar(self.retangulo_menu(), self.barra());
        self.recompor(r);
    }

    fn escolher_no_menu(&mut self, i: usize) {
        self.abrir_menu(false);
        if let Some(programa) = self.catalogo.get(i).map(|e| e.programa.clone()) {
            self.abrir_app(&programa);
            return;
        }
        let sistema = self.itens_do_sistema();
        match sistema.get(i - self.catalogo.len()).copied() {
            Some("Desligar") => self.desligar(),
            Some("Sair") if self.modo_sessao => self.encerrar_sessao(),
            Some("Sair") => {
                eimprimirln!("vitral: saindo da área de trabalho");
                self.sair = true;
            }
            _ => {}
        }
    }

    // ---- O que chega ----

    fn tratar(&mut self, mensagem: Mensagem) {
        match mensagem {
            Mensagem::Toque { fase, x, y } => match fase {
                Fase::Comeco => self.comecar_toque(x, y),
                Fase::Movendo => self.mover_toque(x, y),
                Fase::Fim => self.terminar_toque(x, y),
            },
            Mensagem::Tecla {
                tecla,
                apertada,
                modificadores,
            } => self.tecla(tecla, apertada, modificadores),
            Mensagem::Ponteiro { x, y } => self.seta = Some((x, y)),
            Mensagem::Pinca {
                fase,
                x,
                y,
                distancia,
            } => self.pinca(fase, x, y, distancia),
            Mensagem::Tique if self.tela_de_entrada.is_some() => {
                if let Some(tela) = &mut self.tela_de_entrada {
                    let pedido = tela.tique();
                    self.atender(pedido);
                }
            }
            Mensagem::Tique => {
                let agora = libupaon::relogio().unwrap_or(0) / 60;
                if Some(agora) != self.minuto {
                    self.minuto = Some(agora);
                    let barra = self.barra();
                    self.recompor(barra);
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
                let Some(app) = self.app_mut(id) else { return };
                let r = if app.sem_desenho {
                    // O primeiro desenho no tamanho novo: a janela toda.
                    app.sem_desenho = false;
                    app.area
                } else {
                    Retangulo::novo(
                        app.area.x + x as i32,
                        app.area.y + y as i32,
                        largura as i32,
                        altura as i32,
                    )
                };
                if !app.minimizada
                    && let Some(r) = cruzar(r, app.area)
                {
                    self.recompor(r);
                }
            }
            Mensagem::Pronto { id } => {
                if let Some(app) = self.app(id) {
                    eimprimirln!("vitral: {} pronto", app.programa);
                }
            }
            Mensagem::Saiu { id } => {
                if let Some(i) = self.apps.iter().position(|a| a.id == id) {
                    let _ = processo::esperar(self.apps[i].pid, false);
                    eimprimirln!("vitral: {} saiu", self.apps[i].programa);
                    self.remover(i);
                }
            }
            _ => {}
        }
    }

    fn repassar_toque(&self, id: u32, fase: Fase, x: i32, y: i32) {
        if let Some(app) = self.app(id) {
            let _ = Mensagem::Toque {
                fase,
                x: x - app.area.x,
                y: y - app.area.y,
            }
            .enviar(app.eventos.descritor());
        }
    }

    fn comecar_toque(&mut self, x: i32, y: i32) {
        self.toque = Toque::Ignorado;
        let (largura, altura) = (self.largura, self.altura);
        if let Some(tela) = &mut self.tela_de_entrada {
            let pedido = tela.toque(x, y, largura, altura);
            self.atender(pedido);
            return;
        }
        if self.menu {
            let itens = self.itens_menu();
            match itens.iter().position(|(_, q)| q.contem(x, y)) {
                Some(i) => self.escolher_no_menu(i),
                None if self.retangulo_menu().contem(x, y) => {}
                None => self.abrir_menu(false),
            }
            return;
        }
        if self.barra().contem(x, y) {
            if self.botao_inicio().contem(x, y) {
                self.abrir_menu(true);
                return;
            }
            let botao = self
                .botoes_da_barra()
                .into_iter()
                .find(|(_, q)| q.contem(x, y))
                .map(|(id, _)| id);
            if let Some(id) = botao {
                let em_cima = self
                    .apps
                    .last()
                    .is_some_and(|a| a.id == id && !a.minimizada);
                if em_cima && self.foco == Some(id) {
                    self.minimizar(id);
                } else {
                    self.focar(id);
                }
            }
            return;
        }
        let Some(id) = self.janela_em(x, y) else {
            return;
        };
        if self.foco != Some(id) || self.apps.last().is_some_and(|a| a.id != id) {
            self.focar(id);
        }
        let Some(app) = self.app(id) else { return };
        let [minimizar, maximizar, fechar] = app.botoes();
        let area = app.area;
        let maximizada = app.antes.is_some();
        if fechar.contem(x, y) {
            self.fechar(id);
        } else if maximizar.contem(x, y) {
            self.alternar_maximizar(id);
        } else if minimizar.contem(x, y) {
            self.minimizar(id);
        } else if app.canto().contem(x, y) && !maximizada {
            self.toque = Toque::Arraste(Arraste::Redimensionar {
                id,
                nova: app.moldura(),
                dx: area.x + area.largura - x,
                dy: area.y + area.altura - y,
            });
        } else if area.contem(x, y) {
            self.toque = Toque::App(id);
            self.repassar_toque(id, Fase::Comeco, x, y);
        } else if y < area.y {
            // A barra de título (ou a borda de cima): mover, ou maximizar
            // com dois toques.
            let agora = libupaon::tempo();
            let duplo = self.ultimo_titulo.is_some_and(|(i, quando)| {
                i == id && agora.saturating_sub(quando) < DUPLO_TOQUE_MS
            });
            if duplo {
                self.ultimo_titulo = None;
                self.alternar_maximizar(id);
            } else {
                self.ultimo_titulo = Some((id, agora));
                self.toque = Toque::Arraste(Arraste::Mover {
                    id,
                    dx: x - area.x,
                    dy: y - area.y,
                });
            }
        }
    }

    fn mover_toque(&mut self, x: i32, y: i32) {
        match self.toque {
            Toque::App(id) => self.repassar_toque(id, Fase::Movendo, x, y),
            Toque::Arraste(Arraste::Mover { id, mut dx, dy }) => {
                let Some(app) = self.app(id) else { return };
                let trabalho = self.area_de_trabalho();
                let mut area = app.area;
                if let Some(antes) = app.antes {
                    // Arrastar uma janela maximizada a devolve ao tamanho de
                    // antes, com o dedo no mesmo lugar da barra de título.
                    area.largura = antes.largura;
                    area.altura = antes.altura;
                    dx = dx.min(antes.largura - 3 * ALTURA_TITULO - 8).max(8);
                    self.toque = Toque::Arraste(Arraste::Mover { id, dx, dy });
                }
                area.x = (x - dx).clamp(80 - area.largura, trabalho.largura - 80);
                area.y = (y - dy).clamp(ALTURA_TITULO + 1, trabalho.altura - 8);
                self.mudar_area(id, area);
            }
            Toque::Arraste(Arraste::Redimensionar { id, nova, dx, dy }) => {
                let Some(app) = self.app(id) else { return };
                let (x, y) = (x + dx, y + dy);
                let trabalho = self.area_de_trabalho();
                let a = app.area;
                let largura =
                    (x - a.x).clamp(MENOR_JANELA.0, (trabalho.largura - a.x).max(MENOR_JANELA.0));
                let altura =
                    (y - a.y).clamp(MENOR_JANELA.1, (trabalho.altura - a.y).max(MENOR_JANELA.1));
                let novo = moldura_de(Retangulo::novo(a.x, a.y, largura, altura));
                self.toque = Toque::Arraste(Arraste::Redimensionar {
                    id,
                    nova: novo,
                    dx,
                    dy,
                });
                self.recompor(juntar(nova, novo));
            }
            _ => {}
        }
    }

    fn terminar_toque(&mut self, x: i32, y: i32) {
        match core::mem::replace(&mut self.toque, Toque::Nenhum) {
            Toque::App(id) => self.repassar_toque(id, Fase::Fim, x, y),
            Toque::Arraste(Arraste::Mover { id, .. }) => self.anunciar(id, "movida para"),
            Toque::Arraste(
                Arraste::Redimensionar { id, nova, .. } | Arraste::Pinca { id, nova, .. },
            ) => {
                self.recompor(nova);
                self.mudar_area(id, area_de(nova));
                self.anunciar(id, "redimensionada para");
            }
            _ => {}
        }
    }

    /// A pinça: dois dedos mudam o tamanho da janela entre eles, a partir
    /// do meio dela. Um toque de um dedo que já tinha começado é cancelado
    /// (o app recebe o fim fora da janela, onde nada acontece).
    fn pinca(&mut self, fase: Fase, x: i32, y: i32, distancia: u32) {
        if self.tela_de_entrada.is_some() {
            return;
        }
        match fase {
            Fase::Comeco => {
                if let Toque::App(id) = self.toque {
                    self.repassar_toque(id, Fase::Fim, -10_000, -10_000);
                }
                if let Toque::Arraste(_) = self.toque {
                    self.terminar_toque(x, y);
                }
                self.toque = Toque::Ignorado;
                let Some(id) = self.janela_em(x, y) else {
                    return;
                };
                self.focar(id);
                let Some(app) = self.app(id) else { return };
                if app.antes.is_some() || distancia < 8 {
                    return;
                }
                eimprimirln!("vitral: pinça em {}", app.programa);
                self.toque = Toque::Arraste(Arraste::Pinca {
                    id,
                    inicio: app.area,
                    distancia,
                    nova: app.moldura(),
                });
            }
            Fase::Movendo => {
                let Toque::Arraste(Arraste::Pinca {
                    id,
                    inicio,
                    distancia: d0,
                    nova,
                }) = self.toque
                else {
                    return;
                };
                let trabalho = self.area_de_trabalho();
                let escala = |n: i32| (n as i64 * distancia as i64 / d0.max(1) as i64) as i32;
                let largura = escala(inicio.largura)
                    .clamp(MENOR_JANELA.0, (trabalho.largura - 2).max(MENOR_JANELA.0));
                let altura = escala(inicio.altura).clamp(
                    MENOR_JANELA.1,
                    (trabalho.altura - ALTURA_TITULO - 2).max(MENOR_JANELA.1),
                );
                let (cx, cy) = inicio.centro();
                let area_x = (cx - largura / 2).clamp(1, (trabalho.largura - largura - 1).max(1));
                let area_y = (cy - altura / 2).clamp(
                    ALTURA_TITULO + 1,
                    (trabalho.altura - altura - 1).max(ALTURA_TITULO + 1),
                );
                let novo = moldura_de(Retangulo::novo(area_x, area_y, largura, altura));
                self.toque = Toque::Arraste(Arraste::Pinca {
                    id,
                    inicio,
                    distancia: d0,
                    nova: novo,
                });
                self.recompor(juntar(nova, novo));
            }
            Fase::Fim => {
                if let Toque::Arraste(Arraste::Pinca { .. }) = self.toque {
                    self.terminar_toque(x, y);
                } else {
                    self.toque = Toque::Nenhum;
                }
            }
        }
    }

    fn tecla(&mut self, tecla: Tecla, apertada: bool, modificadores: u8) {
        let alt = modificadores & modificador::ALT != 0;
        let ctrl = modificadores & modificador::CTRL != 0;
        if let Some(tela) = &mut self.tela_de_entrada {
            if apertada {
                let pedido = tela.tecla(tecla);
                self.atender(pedido);
            }
            return;
        }
        if apertada {
            match tecla {
                Tecla::Sistema => {
                    self.abrir_menu(!self.menu);
                    return;
                }
                Tecla::Voltar if ctrl => {
                    self.abrir_menu(!self.menu);
                    return;
                }
                Tecla::Tab if alt => {
                    // A de baixo (a que está há mais tempo sem foco) vem
                    // para cima.
                    if let Some(id) = self.apps.first().map(|a| a.id) {
                        self.focar(id);
                    }
                    return;
                }
                Tecla::F(4) if alt => {
                    if let Some(id) = self.foco {
                        self.fechar(id);
                    }
                    return;
                }
                _ => {}
            }
            if self.menu {
                let quantos = self.catalogo.len() + self.itens_do_sistema().len();
                match tecla {
                    Tecla::Cima => self.item_menu = (self.item_menu + quantos - 1) % quantos,
                    Tecla::Baixo => self.item_menu = (self.item_menu + 1) % quantos,
                    Tecla::Ok => {
                        let i = self.item_menu;
                        self.escolher_no_menu(i);
                        return;
                    }
                    Tecla::Voltar => {
                        self.abrir_menu(false);
                        return;
                    }
                    _ => return,
                }
                let r = self.retangulo_menu();
                self.recompor(r);
                return;
            }
        } else if self.menu {
            return;
        }
        if let Some(app) = self.foco.and_then(|id| self.app(id)) {
            let _ = Mensagem::Tecla {
                tecla,
                apertada,
                modificadores,
            }
            .enviar(app.eventos.descritor());
        }
    }

    /// Recolhe os apps que terminaram sem avisar (por um erro, por exemplo).
    fn recolher(&mut self) {
        while let Ok(Some((pid, codigo))) = processo::esperar(0, true) {
            if let Some(i) = self.apps.iter().position(|a| a.pid == pid) {
                eimprimirln!(
                    "vitral: {} terminou (código {codigo})",
                    self.apps[i].programa
                );
                self.remover(i);
            }
        }
    }
}
