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
//!   minimizar, maximizar e fechar).
//!
//! As janelas ficam nas Ilhas e no Trilho (Etapa 12b, `trilho.rs`): cada
//! ilha é uma área de trabalho, com um botão na barra; dentro dela, as
//! janelas ficam em colunas lado a lado, de 1/3, 1/2, 2/3 ou a tela
//! inteira, e o trilho rola para mostrar a coluna em foco. A janela nova
//! entra à direita da janela em foco. Arrastar a barra de título mostra
//! onde ela vai cair: antes ou depois de uma coluna, em cima ou embaixo
//! dentro dela, num botão de ilha da barra ou no alto da tela (uma ilha
//! nova). O canto de baixo à direita e a pinça trocam o tamanho da coluna;
//! dois toques na barra de título (ou o botão do meio) põem a coluna na
//! tela inteira e de volta.
//!
//! Atalhos: a tecla do sistema sozinha (ou Ctrl+Esc) abre o menu, Alt+Tab
//! passa para a próxima janela e Alt+F4 fecha a janela em foco. Com a tecla
//! do sistema (Super): ← e → passam de coluna, com Shift levam a coluna; R
//! troca o tamanho (Shift volta); PgUp e PgDn trocam de ilha, com Shift
//! levam a janela; 2 e 3 dividem a tela entre as últimas colunas. O resto
//! das teclas vai para a janela em foco, e o toque vai para a janela
//! tocada.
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
mod trilho;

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
use trilho::{Encaixe, Tamanho, Trilho};

libupaon::programa!(principal);

const PASTA_PROGRAMAS: &str = "/sistema/atual/bin";
const ALTURA_BARRA: i32 = 40;
const ALTURA_TITULO: i32 = 30;
const LARGURA_INICIO: i32 = 112;
const LARGURA_BOTAO_JANELA: i32 = 168;
const LARGURA_MENU: i32 = 260;
const LARGURA_BOTAO_ILHA: i32 = 30;
/// Quanto o dedo anda antes de um arraste começar (acessibilidade: um
/// toque tremido não move nada).
const COMECO_DO_ARRASTE: i32 = 8;
/// A faixa do alto da tela que leva a janela arrastada para uma ilha nova.
const FAIXA_NOVA_ILHA: i32 = 24;
const ALTURA_ITEM: i32 = 36;
/// O canto de baixo à direita que muda o tamanho da janela.
const CANTO: i32 = 18;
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
    /// Numa ilha que não é a da tela.
    fora: bool,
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
    /// A barra de título: de onde o dedo saiu, se o arraste já começou, e
    /// onde a janela vai cair (com o contorno que mostra isso).
    Mover {
        id: u32,
        x0: i32,
        y0: i32,
        comecou: bool,
        encaixe: Option<Encaixe>,
        contorno: Option<Retangulo>,
    },
    /// `dx` e `dy`: do dedo até o canto da área, para o canto não pular
    /// para baixo do dedo.
    Redimensionar {
        id: u32,
        nova: Retangulo,
        dx: i32,
        dy: i32,
    },
    /// Dois dedos na janela: a distância do começo entre os dedos, o tamanho
    /// do começo e o que os dedos escolheram, com o contorno dele.
    Pinca {
        id: u32,
        distancia: u32,
        inicio: Tamanho,
        tamanho: Tamanho,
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
    /// As ilhas e as colunas de cada uma.
    trilho: Trilho,
    /// A tecla do sistema está apertada, sem outra tecla junto: soltar abre
    /// o menu.
    sistema_sozinha: bool,
    /// O que o último `arrumar` escreveu, para não repetir.
    ultimo_trilho: String,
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
        trilho: Trilho::novo(),
        sistema_sozinha: false,
        ultimo_trilho: String::new(),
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

    /// Os botões das ilhas, depois do Início: um por ilha e o "+", que
    /// abre uma ilha nova.
    fn botoes_das_ilhas(&self) -> Vec<(usize, Retangulo)> {
        let x0 = 4 + LARGURA_INICIO + 8;
        (0..=self.trilho.ilhas.len())
            .map(|i| {
                let x = x0 + i as i32 * (LARGURA_BOTAO_ILHA + 4);
                let q = Retangulo::novo(
                    x,
                    self.altura - ALTURA_BARRA + 4,
                    LARGURA_BOTAO_ILHA,
                    ALTURA_BARRA - 8,
                );
                (i, q)
            })
            .collect()
    }

    /// O botão de cada janela da ilha na barra, na ordem do trilho.
    fn botoes_da_barra(&self) -> Vec<(u32, Retangulo)> {
        let ids: Vec<u32> = self.trilho.ilha().janelas().collect();
        let x0 = 4
            + LARGURA_INICIO
            + 8
            + (self.trilho.ilhas.len() as i32 + 1) * (LARGURA_BOTAO_ILHA + 4)
            + 8;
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

    /// A janela aparece: está na ilha da tela e não está minimizada.
    fn visivel(&self, app: &App) -> bool {
        !app.minimizada && !app.fora
    }

    fn minimizadas(&self) -> Vec<u32> {
        self.apps
            .iter()
            .filter(|a| a.minimizada)
            .map(|a| a.id)
            .collect()
    }

    /// Põe cada janela no lugar que o trilho diz e redesenha a área de
    /// trabalho. As janelas que mudaram de tamanho ganham memória nova, e
    /// as que mudaram de lugar são anunciadas ("em"), para quem acompanha
    /// e para os testes. O trilho da ilha vai para o registro:
    /// `vitral: trilho da Ilha 1: calculadora 0+426, terminal 426+640`.
    fn arrumar(&mut self) {
        let minimizadas = self.minimizadas();
        let lugares = self
            .trilho
            .lugares(self.area_de_trabalho(), |j| minimizadas.contains(&j));
        let mut mudaram = Vec::new();
        for i in 0..self.apps.len() {
            let id = self.apps[i].id;
            let lugar = lugares.iter().find(|(j, _)| *j == id).map(|&(_, q)| q);
            let app = &mut self.apps[i];
            app.fora = self.trilho.achar(id).map(|(k, _, _)| k) != Some(self.trilho.atual);
            let Some(moldura) = lugar else { continue };
            let area = area_de(moldura);
            if area != app.area {
                let tamanho = (area.largura, area.altura) != (app.area.largura, app.area.altura);
                app.area = area;
                mudaram.push((id, tamanho));
            }
        }
        for (id, tamanho) in mudaram {
            if tamanho {
                let _ = self.dar_memoria(id);
            }
            self.anunciar(id, "em");
        }
        let ilha = self.trilho.ilha();
        let colunas: Vec<String> = lugares
            .iter()
            .filter_map(|(id, q)| {
                self.app(*id)
                    .map(|a| format!("{} {}+{}", a.programa, q.x, q.largura))
            })
            .collect();
        let texto = format!("trilho da {}: {}", ilha.nome, colunas.join(", "));
        if texto != self.ultimo_trilho {
            eimprimirln!("vitral: {texto}");
            self.ultimo_trilho = texto;
        }
        let r = juntar(self.area_de_trabalho(), self.barra());
        self.recompor(r);
    }

    /// A largura do trilho: a da tela.
    fn largura_do_trilho(&self) -> i32 {
        self.area_de_trabalho().largura
    }

    /// Rola o trilho até a janela, o mínimo (`vizinhas`: mostrando também
    /// as colunas de antes que couberem).
    fn rolar_ate(&mut self, id: u32, vizinhas: bool) {
        let minimizadas = self.minimizadas();
        let tela = self.largura_do_trilho();
        if vizinhas {
            self.trilho
                .mostrar_com_vizinhas(id, tela, |j| minimizadas.contains(&j));
        } else {
            self.trilho.mostrar(id, tela, |j| minimizadas.contains(&j));
        }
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
            if self.visivel(&self.apps[i]) && cruzar(self.apps[i].moldura(), r).is_some() {
                self.desenhar_janela(&mut vista, i, r, ox, oy);
            }
        }
        if let Toque::Arraste(
            Arraste::Redimensionar { nova, .. }
            | Arraste::Pinca { nova, .. }
            | Arraste::Mover {
                contorno: Some(nova),
                ..
            },
        ) = self.toque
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
        if foco {
            // O foco nunca depende só da cor de fundo: um traço na cor da
            // ilha em cima da barra de título.
            let traco = Retangulo::novo(titulo.x, titulo.y, titulo.largura, 3);
            vista.preencher(desloca(traco), self.nativa(self.trilho.ilha().cor));
        }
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
        // As ilhas: o número de cada uma, a de agora na cor dela, e o "+".
        for (i, botao) in self.botoes_das_ilhas() {
            let (texto, fundo, letra) = match self.trilho.ilhas.get(i) {
                Some(ilha) if i == self.trilho.atual => {
                    (format!("{}", i + 1), ilha.cor, cor::BRANCO)
                }
                Some(_) => (format!("{}", i + 1), 0x14151a, cor::BRANCO),
                None => (String::from("+"), 0x14151a, cor::CINZA),
            };
            vista.arredondado(desloca(botao), 6, self.nativa(fundo), false);
            let x = botao.x + (botao.largura - largura_texto(&texto, 2)) / 2;
            vista.texto(&texto, x + ox, botao.y + 8 + oy, 2, self.nativa(letra));
        }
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
        // O tamanho fixo mais perto da largura que o app pede.
        let tamanho = Tamanho::mais_perto(entrada.largura + 2, self.largura_do_trilho());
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
            area: Retangulo::novo(0, 0, 0, 0),
            minimizada: false,
            fora: false,
            sem_desenho: true,
        });
        eimprimirln!("vitral: abri {programa} (processo {pid})");
        // A coluna nova entra à direita da janela em foco, e o trilho rola
        // até ela, mostrando as de antes que couberem.
        let foco = self.foco.filter(|&f| self.app(f).is_some_and(|a| !a.fora));
        self.trilho.inserir(id, tamanho, foco);
        self.rolar_ate(id, true);
        self.foco = Some(id);
        self.arrumar();
        self.focar(id);
        Ok(())
    }

    /// Põe a janela em cima e em foco (e a mostra, se estava minimizada).
    fn focar(&mut self, id: u32) {
        let Some(i) = self.apps.iter().position(|a| a.id == id) else {
            return;
        };
        // Numa outra ilha: a tela vai para lá. Minimizada: volta ao trilho.
        let mudou_ilha = match self.trilho.achar(id) {
            Some((ilha, _, _)) if ilha != self.trilho.atual => {
                self.guardar_foco();
                self.trilho.atual = ilha;
                true
            }
            _ => false,
        };
        let rolagem = self.trilho.ilha().rolagem;
        let estava_minimizada = self.apps[i].minimizada;
        self.apps[i].minimizada = false;
        self.rolar_ate(id, false);
        if mudou_ilha || estava_minimizada || self.trilho.ilha().rolagem != rolagem {
            self.foco = Some(id);
            self.arrumar();
        }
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

    /// Guarda a janela em foco na ilha de agora, para quando voltar.
    fn guardar_foco(&mut self) {
        let foco = self.foco;
        let atual = self.trilho.atual;
        if let Some(ilha) = self.trilho.ilhas.get_mut(atual) {
            ilha.foco = foco;
        }
    }

    /// Depois de trocar de ilha: o foco que a ilha tinha, e tudo no lugar.
    fn depois_de_trocar_ilha(&mut self) {
        eimprimirln!("vitral: {}", self.trilho.ilha().nome);
        self.foco = self.trilho.ilha().foco;
        self.arrumar();
        match self.foco {
            Some(id) => self.focar(id),
            None => self.focar_a_de_cima(),
        }
    }

    /// Dá o foco à janela de cima que aparece.
    fn focar_a_de_cima(&mut self) {
        self.foco = self
            .apps
            .iter()
            .rev()
            .find(|a| self.visivel(a))
            .map(|a| a.id);
        if let Some(m) = self.foco.and_then(|id| self.app(id)).map(|a| a.moldura()) {
            self.recompor(m);
        }
        let barra = self.barra();
        self.recompor(barra);
    }

    /// Minimizar tira a coluna do trilho até a janela voltar (pelo botão
    /// dela na barra): as outras colunas fecham o espaço.
    fn minimizar(&mut self, id: u32) {
        let Some(app) = self.app_mut(id) else { return };
        app.minimizada = true;
        self.arrumar();
        self.focar_a_de_cima();
    }

    /// A coluna na tela inteira, ou de volta ao tamanho de antes.
    fn alternar_maximizar(&mut self, id: u32) {
        self.trilho.alternar_inteira(id);
        self.depois_de_mudar_tamanho(id);
    }

    /// Depois de mudar o tamanho da coluna: rola até ela, arruma e diz o
    /// tamanho novo.
    fn depois_de_mudar_tamanho(&mut self, id: u32) {
        self.rolar_ate(id, false);
        self.arrumar();
        if let (Some(app), Some(tamanho)) = (self.app(id), self.trilho.tamanho(id)) {
            eimprimirln!("vitral: {} na coluna de {}", app.programa, tamanho.nome());
        }
    }

    /// Leva a janela para outra ilha (`destino`), e a tela vai junto.
    fn levar_para_ilha(&mut self, id: u32, destino: Option<usize>, baixo: bool) {
        self.guardar_foco();
        let levou = match destino {
            Some(n) => self.trilho.levar_para(id, n),
            None => self.trilho.levar(id, baixo),
        };
        if !levou {
            return;
        }
        if let Some(app) = self.app(id) {
            eimprimirln!(
                "vitral: {} levada para a {}",
                app.programa,
                self.trilho.ilha().nome
            );
        }
        self.trilho.ilhas[self.trilho.atual].foco = Some(id);
        self.depois_de_trocar_ilha();
    }

    fn fechar(&mut self, id: u32) {
        if let Some(app) = self.app(id) {
            let _ = Mensagem::Fechar.enviar(app.eventos.descritor());
        }
    }

    /// Tira a janela de um app que terminou.
    fn remover(&mut self, i: usize) {
        let app = self.apps.remove(i);
        self.trilho.tirar(app.id);
        if !app.pontos.is_null() {
            let _ = libupaon::tela::desmapear(app.pontos as *mut u8);
        }
        let do_app = match self.toque {
            Toque::App(id) => id == app.id,
            Toque::Arraste(
                Arraste::Mover { id, .. }
                | Arraste::Redimensionar { id, .. }
                | Arraste::Pinca { id, .. },
            ) => id == app.id,
            _ => false,
        };
        if do_app {
            self.toque = Toque::Ignorado;
        }
        // As colunas da direita vêm fechar o espaço.
        self.arrumar();
        if self.foco == Some(app.id) {
            self.focar_a_de_cima();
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
        self.trilho = Trilho::novo();
        self.ultimo_trilho.clear();
    }

    /// A janela de cima no ponto, se houver.
    fn janela_em(&self, x: i32, y: i32) -> Option<u32> {
        self.apps
            .iter()
            .rev()
            .find(|a| self.visivel(a) && a.moldura().contem(x, y))
            .map(|a| a.id)
    }

    /// Onde a janela arrastada cairia com o dedo em (x, y), e o contorno que
    /// mostra isso.
    fn encaixe_em(&self, id: u32, x: i32, y: i32) -> Option<(Encaixe, Retangulo)> {
        let trabalho = self.area_de_trabalho();
        if self.barra().contem(x, y) {
            let (n, q) = self
                .botoes_das_ilhas()
                .into_iter()
                .find(|(_, q)| q.contem(x, y))?;
            return (Some(n) != self.trilho.achar(id).map(|(i, _, _)| i))
                .then_some((Encaixe::Ilha(n), q));
        }
        if y < FAIXA_NOVA_ILHA {
            let q = Retangulo::novo(0, 0, trabalho.largura, FAIXA_NOVA_ILHA * 2);
            return Some((Encaixe::NovaIlha, q));
        }
        let minimizadas = self.minimizadas();
        let rolagem = self.trilho.ilha().rolagem;
        let (c, cx, cl) = self
            .trilho
            .colunas_visiveis(trabalho.largura, |j| minimizadas.contains(&j))
            .into_iter()
            .map(|(c, x, l)| (c, x - rolagem, l))
            .find(|&(_, cx, cl)| x >= cx && x < cx + cl)?;
        let coluna = Retangulo::novo(cx, trabalho.y, cl, trabalho.altura);
        let quarto = trabalho.altura / 4;
        let faixa = 24.min(cl / 4);
        let (encaixe, q) = if y < trabalho.y + quarto {
            (
                Encaixe::Cima(c),
                Retangulo::novo(cx, trabalho.y, cl, trabalho.altura / 2),
            )
        } else if y > trabalho.y + trabalho.altura - quarto {
            (
                Encaixe::Baixo(c),
                Retangulo::novo(
                    cx,
                    trabalho.y + trabalho.altura / 2,
                    cl,
                    trabalho.altura / 2,
                ),
            )
        } else if x < cx + cl / 2 {
            (
                Encaixe::Antes(c),
                Retangulo::novo(cx, coluna.y, faixa, coluna.altura),
            )
        } else {
            (
                Encaixe::Depois(c),
                Retangulo::novo(cx + cl - faixa, coluna.y, faixa, coluna.altura),
            )
        };
        // Soltar na própria coluna, sozinha, não muda nada.
        let (_, origem, _) = self.trilho.achar(id)?;
        let sozinha = self.trilho.ilha().colunas[origem].janelas.len() == 1;
        (!(origem == c && sozinha)).then_some((encaixe, q))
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
                    && !app.fora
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
            let ilha = self
                .botoes_das_ilhas()
                .into_iter()
                .find(|(_, q)| q.contem(x, y))
                .map(|(n, _)| n);
            if let Some(n) = ilha {
                self.guardar_foco();
                if self.trilho.ir_para(n) {
                    self.depois_de_trocar_ilha();
                }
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
        let maximizada = self.trilho.tamanho(id) == Some(Tamanho::Inteira);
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
                    x0: x,
                    y0: y,
                    comecou: false,
                    encaixe: None,
                    contorno: None,
                });
            }
        }
    }

    fn mover_toque(&mut self, x: i32, y: i32) {
        match self.toque {
            Toque::App(id) => self.repassar_toque(id, Fase::Movendo, x, y),
            Toque::Arraste(Arraste::Mover {
                id,
                x0,
                y0,
                comecou,
                contorno,
                ..
            }) => {
                if !comecou && (x - x0).abs().max((y - y0).abs()) < COMECO_DO_ARRASTE {
                    return;
                }
                let achado = self.encaixe_em(id, x, y);
                let novo = achado.map(|(_, q)| q);
                self.toque = Toque::Arraste(Arraste::Mover {
                    id,
                    x0,
                    y0,
                    comecou: true,
                    encaixe: achado.map(|(e, _)| e),
                    contorno: novo,
                });
                if novo != contorno {
                    for q in [contorno, novo].into_iter().flatten() {
                        self.recompor(q);
                    }
                }
            }
            Toque::Arraste(Arraste::Redimensionar { id, nova, dx, dy }) => {
                let Some(app) = self.app(id) else { return };
                let x = x + dx;
                let a = app.area;
                // O contorno mostra o tamanho fixo mais perto.
                let tela = self.largura_do_trilho();
                let tamanho = Tamanho::mais_perto(x - a.x + 2, tela);
                let m = app.moldura();
                let novo = Retangulo::novo(m.x, m.y, tamanho.largura(tela), m.altura);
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
            Toque::Arraste(Arraste::Mover {
                id,
                encaixe,
                contorno,
                ..
            }) => {
                if let Some(q) = contorno {
                    self.recompor(q);
                }
                match encaixe {
                    Some(Encaixe::Ilha(n)) => self.levar_para_ilha(id, Some(n), true),
                    Some(Encaixe::NovaIlha) => {
                        let n = self.trilho.ilhas.len();
                        self.levar_para_ilha(id, Some(n), true);
                    }
                    Some(e) if self.trilho.encaixar(id, e) => {
                        if let Some(app) = self.app(id) {
                            eimprimirln!("vitral: {} encaixada", app.programa);
                        }
                        self.rolar_ate(id, false);
                        self.arrumar();
                    }
                    _ => {}
                }
            }
            Toque::Arraste(Arraste::Redimensionar { id, nova, .. }) => {
                self.recompor(nova);
                let tela = self.largura_do_trilho();
                self.trilho
                    .mudar_tamanho(id, Tamanho::mais_perto(nova.largura, tela));
                self.depois_de_mudar_tamanho(id);
            }
            Toque::Arraste(Arraste::Pinca {
                id, nova, tamanho, ..
            }) => {
                self.recompor(nova);
                self.trilho.mudar_tamanho(id, tamanho);
                self.depois_de_mudar_tamanho(id);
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
                let Some(tamanho) = self.trilho.tamanho(id) else {
                    return;
                };
                if distancia < 8 {
                    return;
                }
                eimprimirln!("vitral: pinça em {}", app.programa);
                self.toque = Toque::Arraste(Arraste::Pinca {
                    id,
                    distancia,
                    inicio: tamanho,
                    tamanho,
                    nova: app.moldura(),
                });
            }
            Fase::Movendo => {
                let Toque::Arraste(Arraste::Pinca {
                    id,
                    distancia: d0,
                    inicio,
                    nova,
                    ..
                }) = self.toque
                else {
                    return;
                };
                let Some(app) = self.app(id) else { return };
                // Afastar os dedos passa para o tamanho maior; aproximar, para
                // o menor. Um passo por pinça.
                let razao = distancia as i64 * 100 / d0.max(1) as i64;
                let tamanho = if razao >= 115 {
                    inicio.passo(true)
                } else if razao <= 87 {
                    inicio.passo(false)
                } else {
                    inicio
                };
                let tela = self.largura_do_trilho();
                let m = app.moldura();
                let largura = tamanho.largura(tela);
                let x = (m.x + m.largura / 2 - largura / 2).clamp(0, (tela - largura).max(0));
                let novo = Retangulo::novo(x, m.y, largura, m.altura);
                self.toque = Toque::Arraste(Arraste::Pinca {
                    id,
                    distancia: d0,
                    inicio,
                    tamanho,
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
        let sistema = modificadores & modificador::SISTEMA != 0;
        let shift = modificadores & modificador::SHIFT != 0;
        if tecla == Tecla::Sistema {
            // Sozinha, abre o menu quando é solta; com outra tecla junto, é
            // um atalho.
            if apertada {
                self.sistema_sozinha = true;
            } else if core::mem::take(&mut self.sistema_sozinha) {
                self.abrir_menu(!self.menu);
            }
            return;
        }
        if sistema {
            self.sistema_sozinha = false;
            if apertada && !self.menu {
                self.atalho_do_sistema(tecla, shift);
            }
            return;
        }
        if apertada {
            match tecla {
                Tecla::Voltar if ctrl => {
                    self.abrir_menu(!self.menu);
                    return;
                }
                Tecla::Tab if alt => {
                    // A próxima janela do trilho da ilha, em volta.
                    let ids: Vec<u32> = self.trilho.ilha().janelas().collect();
                    let i = self
                        .foco
                        .and_then(|f| ids.iter().position(|&j| j == f))
                        .map_or(0, |i| i + 1);
                    if let Some(&id) = ids.get(i % ids.len().max(1)) {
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

    /// Os atalhos com a tecla do sistema (Super).
    fn atalho_do_sistema(&mut self, tecla: Tecla, shift: bool) {
        let foco = self
            .foco
            .filter(|&f| self.app(f).is_some_and(|a| self.visivel(a)));
        let minimizadas = self.minimizadas();
        match tecla {
            Tecla::Esquerda | Tecla::Direita => {
                let Some(id) = foco else { return };
                let direita = tecla == Tecla::Direita;
                if shift {
                    if self.trilho.mover_coluna(id, direita) {
                        self.rolar_ate(id, false);
                        self.arrumar();
                    }
                } else if let Some(outra) = self
                    .trilho
                    .vizinha(id, direita, |j| minimizadas.contains(&j))
                {
                    self.focar(outra);
                }
            }
            Tecla::Caractere('r' | 'R') => {
                let Some(id) = foco else { return };
                if let Some(t) = self.trilho.tamanho(id) {
                    self.trilho.mudar_tamanho(id, t.seguinte(!shift));
                    self.depois_de_mudar_tamanho(id);
                }
            }
            Tecla::PaginaCima | Tecla::PaginaBaixo => {
                let baixo = tecla == Tecla::PaginaBaixo;
                if shift {
                    if let Some(id) = foco {
                        self.levar_para_ilha(id, None, baixo);
                    }
                } else {
                    self.guardar_foco();
                    if self.trilho.trocar_ilha(baixo) {
                        self.depois_de_trocar_ilha();
                    }
                }
            }
            Tecla::Caractere(c @ ('2' | '3')) => {
                let Some(id) = foco else { return };
                let n = if c == '2' { 2 } else { 3 };
                if let Some(primeira) = self.trilho.comparar(id, n, |j| minimizadas.contains(&j)) {
                    self.rolar_ate(primeira, false);
                    self.rolar_ate(id, false);
                    self.arrumar();
                    eimprimirln!("vitral: {n} colunas lado a lado");
                }
            }
            _ => {}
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
