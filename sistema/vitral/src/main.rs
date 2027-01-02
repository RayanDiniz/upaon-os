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
//! A camada flutuante fica por cima do trilho: os apps com `flutuante` no
//! catálogo abrem nela, presos à janela em foco, e Super+F leva uma janela
//! do trilho para ela e de volta. Uma janela flutuante se move arrastando a
//! barra de título e muda de tamanho pelo canto, livremente.
//!
//! As animações ficam no nível leve: quando as janelas mudam de lugar
//! sozinhas (abrir, fechar, trocar o tamanho, trocar de ilha), elas
//! deslizam do lugar velho para o novo em 200 ms, sem escala nem
//! desfoque. O relógio de quadros é o próprio `vitral --relogio`, que
//! manda `Batida` umas 60 vezes por segundo só enquanto há animação.
//! "Reduzir movimento" (na busca, ou `reduzir_movimento = true` em
//! `/config/vitral/acessibilidade.toml`) troca tudo por cortes diretos, e
//! um quadro que atrasa demais também.
//!
//! O tema (Etapa 12e) é claro (o padrão) ou escuro, com as cores do módulo
//! `libtela::tema`; o app Configurações (Aparência) ou "Tema claro"/"Tema
//! escuro" na busca troca na hora e guarda em
//! `/config/vitral/aparencia.toml`. Cada app recebe `Tema` antes
//! da janela e a cada troca. A barra, os menus, a busca e as notificações
//! são um pouco translúcidos: deixam ver o fundo e as janelas atrás.
//!
//! Um app pode pedir um aviso (`Aviso`): uma caixa com o texto e um botão
//! OK, presa à janela dele. Enquanto o aviso está aberto, a janela não
//! recebe toques nem teclas (só ela; o resto da área de trabalho segue
//! normal), e o aviso vai junto quando a janela muda de lugar ou de ilha.
//! Enter, Esc ou o OK fecham, e o app recebe `AvisoFechado`.
//!
//! As notificações dos apps (`Notificar`) aparecem no canto de cima à
//! direita por 5 segundos; um toque leva ao app. A área de transferência
//! fica no `vitral`: um app copia (`Copiar`) e outro pede (`PedirColar`) e
//! recebe o texto (`Colado`).
//!
//! Um app pode começar a arrastar um texto (`Arrastar`) no toque da janela
//! dele: o `vitral` mostra o texto junto do dedo, troca de ilha quando o
//! dedo passa por um botão de ilha na barra e entrega o texto à janela onde
//! o dedo sai (`SoltoEm` e `Soltar`).
//!
//! A busca única (`busca.rs`) abre no meio da tela com a tecla do sistema
//! sozinha ou Super+Espaço: digite, e os resultados aparecem em grupos
//! (janelas abertas, apps e ações); as setas escolhem e Enter abre.
//!
//! Atalhos: Ctrl+Esc abre o menu, Alt+Tab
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

mod busca;
mod catalogo;
mod entrar;
mod movel;
mod trilho;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libtela::desenho::{cobertura, largura_texto, misturar};
use libtela::permissoes::{self, Respostas};
use libtela::protocolo::Leitor;
use libtela::tema::px;
use libtela::{Fase, Mensagem, Permissao, Retangulo, Superficie, Tecla, cor, modificador, tema};
use libupaon::abi::InfoTela;
use libupaon::arquivos::{Arquivo, criar_canal};
use libupaon::eimprimirln;
use libupaon::processo::{self, HERDAR};

use entrar::{Pedido, Sessao, TelaDeEntrada};
use movel::{Movel, TeclaNaTela};
use trilho::{Encaixe, Tamanho, Trilho};

libupaon::programa!(principal);

const PASTA_PROGRAMAS: &str = "/sistema/atual/bin";
const ALTURA_BARRA: i32 = 40;
const ALTURA_TITULO: i32 = 30;
const LARGURA_INICIO: i32 = 112;
const LARGURA_BOTAO_JANELA: i32 = 168;
const LARGURA_MENU: i32 = 260;
const LARGURA_BOTAO_ILHA: i32 = 30;
const LARGURA_BUSCA: i32 = 600;
const ALTURA_CAMPO_BUSCA: i32 = 48;
const ALTURA_RESULTADO: i32 = 34;
const ALTURA_GRUPO: i32 = 26;
const RESULTADOS_NA_BUSCA: usize = 9;
/// Quanto dura uma animação do sistema (abrir, fechar, trocar de ilha).
const DURACAO_ANIMACAO: u64 = 200;
/// De onde as janelas de outra ilha entram, em pontos, ao trocar de ilha.
const ENTRADA_DA_ILHA: i32 = 60;
/// Um quadro que leva mais que isto (ms) para montar acaba a animação: o
/// compositor cai para o nível mínimo, com cortes diretos.
const QUADRO_LENTO: u64 = 40;
const ARQUIVO_ACESSIBILIDADE: &str = "/config/vitral/acessibilidade.toml";
/// A resolução escolhida, para o gerenciador de boot e para o `vitral`.
const ARQUIVO_TELA: &str = "/config/tela.toml";
/// O tema escolhido: `tema = "claro"` (o padrão) ou `tema = "escuro"`.
const ARQUIVO_APARENCIA: &str = "/config/vitral/aparencia.toml";
/// Quanto tempo uma notificação fica na tela.
const DURACAO_NOTIFICACAO: u64 = 5000;
const LARGURA_NOTIFICACAO: i32 = 380;
const ALTURA_NOTIFICACAO: i32 = 64;
/// Quantas notificações aparecem de uma vez (as mais novas).
const NOTIFICACOES_NA_TELA: usize = 3;
/// Quanto o dedo anda antes de um arraste começar (acessibilidade: um
/// toque tremido não move nada).
const COMECO_DO_ARRASTE: i32 = 8;
/// O menor tamanho de uma janela flutuante.
const MENOR_JANELA: (i32, i32) = (220, 140);
/// A faixa do alto da tela que leva a janela arrastada para uma ilha nova.
const FAIXA_NOVA_ILHA: i32 = 24;
const ALTURA_ITEM: i32 = 36;
/// O canto de baixo à direita que muda o tamanho da janela.
const CANTO: i32 = 18;
/// Dois toques na barra de título com menos que isto (ms) maximizam.
const DUPLO_TOQUE_MS: u64 = 400;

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
/// Um botão da caixa de aviso: o principal (OK, ou Permitir numa pergunta)
/// e o Não permitir.
#[derive(Clone, Copy)]
enum Botao {
    Sim(Retangulo),
    Nao(Retangulo),
}

impl Botao {
    fn lugar(self) -> Retangulo {
        match self {
            Botao::Sim(q) | Botao::Nao(q) => q,
        }
    }
}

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
    /// O aviso aberto, preso à janela, e o texto que ainda está chegando.
    aviso: Option<String>,
    aviso_chegando: Vec<u8>,
    /// A pergunta aberta, presa à janela como um aviso: o app pediu uma
    /// permissão que a pessoa ainda não respondeu (Etapa 15).
    pergunta: Option<Permissao>,
    /// O texto de `MudarPermissao` (das Configurações) enquanto chega.
    permissao_chegando: Vec<u8>,
    /// O texto de `PedirLoja` (do app Loja) enquanto chega.
    loja_chegando: Vec<u8>,
    /// Os textos de uma notificação e de uma cópia, enquanto chegam.
    notificacao_chegando: Vec<u8>,
    copia_chegando: Vec<u8>,
    arraste_chegando: Vec<u8>,
    /// O app ainda não desenhou no tamanho atual.
    sem_desenho: bool,
    /// Sem borda nem barra de título (a Edição Móvel: o app ocupa a tela).
    sem_moldura: bool,
}

impl App {
    /// A janela inteira: borda, barra de título e área.
    fn moldura(&self) -> Retangulo {
        if self.sem_moldura {
            return self.area;
        }
        moldura_de(self.area)
    }

    fn titulo(&self) -> Retangulo {
        if self.sem_moldura {
            return Retangulo::novo(self.area.x, self.area.y, 0, 0);
        }
        Retangulo::novo(
            self.area.x,
            self.area.y - px(ALTURA_TITULO),
            self.area.largura,
            px(ALTURA_TITULO),
        )
    }

    /// Os botões da barra de título: minimizar, maximizar e fechar.
    fn botoes(&self) -> [Retangulo; 3] {
        let t = self.titulo();
        let lado = px(ALTURA_TITULO);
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
            m.x + m.largura - px(CANTO),
            m.y + m.altura - px(CANTO),
            px(CANTO),
            px(CANTO),
        )
    }
}

/// A janela inteira de uma área: a borda e a barra de título em volta.
fn moldura_de(area: Retangulo) -> Retangulo {
    Retangulo::novo(
        area.x - 1,
        area.y - px(ALTURA_TITULO) - 1,
        area.largura + 2,
        area.altura + px(ALTURA_TITULO) + 2,
    )
}

/// Um traço de `a` a `b`, com `espessura` de largura, pontas redondas e a
/// borda suavizada (4 x 4 amostras por ponto).
fn linha_suave(vista: &mut Superficie, a: (f32, f32), b: (f32, f32), espessura: f32, cor: u32) {
    let meia = espessura / 2.0;
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let comprimento = dx * dx + dy * dy;
    let x0 = (a.0.min(b.0) - meia - 1.0) as i32;
    let x1 = (a.0.max(b.0) + meia + 1.0) as i32;
    let y0 = (a.1.min(b.1) - meia - 1.0) as i32;
    let y1 = (a.1.max(b.1) + meia + 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let mut dentro = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    let t = if comprimento > 0.0 {
                        (((px - a.0) * dx + (py - a.1) * dy) / comprimento).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (qx, qy) = (a.0 + dx * t - px, a.1 + dy * t - py);
                    if qx * qx + qy * qy <= meia * meia {
                        dentro += 1;
                    }
                }
            }
            vista.misturar(x, y, cor, dentro * 255 / 16);
        }
    }
}

/// O contorno de um quadrado de cantos arredondados (de `raio`), com o
/// centro em `c`, a linha do meio do traço a `meio` do centro e o traço de
/// `espessura` (suavizado como em [`linha_suave`]).
fn anel_suave(
    vista: &mut Superficie,
    c: (f32, f32),
    meio: f32,
    raio: f32,
    espessura: f32,
    cor: u32,
) {
    let meia = espessura / 2.0;
    let reto = meio - raio;
    let fora = raio + meia;
    let dentro = (raio - meia).max(0.0);
    let x0 = (c.0 - meio - meia - 1.0) as i32;
    let x1 = (c.0 + meio + meia + 1.0) as i32;
    let y0 = (c.1 - meio - meia - 1.0) as i32;
    let y1 = (c.1 + meio + meia + 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let mut n = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let qx = (x as f32 + (sx as f32 + 0.5) / 4.0 - c.0).abs() - reto;
                    let qy = (y as f32 + (sy as f32 + 0.5) / 4.0 - c.1).abs() - reto;
                    let no_traco = if qx > 0.0 && qy > 0.0 {
                        let d2 = qx * qx + qy * qy;
                        d2 <= fora * fora && d2 >= dentro * dentro
                    } else {
                        let d = qx.max(qy);
                        d <= fora && d >= dentro
                    };
                    if no_traco {
                        n += 1;
                    }
                }
            }
            vista.misturar(x, y, cor, n * 255 / 16);
        }
    }
}

/// A área de uma janela inteira (o contrário de `moldura_de`).
fn area_de(moldura: Retangulo) -> Retangulo {
    Retangulo::novo(
        moldura.x + 1,
        moldura.y + px(ALTURA_TITULO) + 1,
        moldura.largura - 2,
        moldura.altura - px(ALTURA_TITULO) - 2,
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
    /// Uma janela flutuante: vai junto com o dedo.
    Livre {
        id: u32,
        dx: i32,
        dy: i32,
        /// Se a janela já andou (e o registro já disse como ela vai).
        comecou: bool,
    },
    /// `dx` e `dy`: do dedo até o canto da área, para o canto não pular
    /// para baixo do dedo.
    Redimensionar {
        id: u32,
        nova: Retangulo,
        dx: i32,
        dy: i32,
        /// Flutuante: qualquer tamanho, não só os fixos.
        livre: bool,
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

/// O que um resultado da busca faz.
#[derive(Clone, PartialEq, Eq)]
enum Acao {
    Focar(u32),
    Abrir(String),
    Sistema(&'static str),
}

struct Resultado {
    grupo: busca::Grupo,
    nome: String,
    acao: Acao,
}

/// A busca aberta: o que foi digitado e o resultado escolhido.
struct Busca {
    texto: String,
    item: usize,
}

/// Um texto que um app começou a arrastar, e onde o dedo está.
struct TextoArrastado {
    de: u32,
    texto: String,
    x: i32,
    y: i32,
}

/// Uma notificação de um app, até a hora de sumir.
struct Notificacao {
    id: u32,
    de: String,
    texto: String,
    ate: u64,
}

/// O balanço da janela solta que a pessoa arrasta (Etapa 15b): a parte de
/// baixo da janela fica um pouco para trás do movimento e volta como uma
/// mola quando ele para. `p` é quanto a borda de baixo está deslocada (em
/// pontos), e `v` a velocidade da mola.
struct Balanco {
    id: u32,
    p: (f32, f32),
    v: (f32, f32),
}

/// O raio dos cantos das janelas (Etapa 15b).
const RAIO_JANELA: i32 = 10;
/// A opacidade da janela solta enquanto é arrastada (de 0 a 255).
const OPACIDADE_ARRASTADA: u32 = 204;
/// O máximo que a borda de baixo fica para trás, em pontos (antes da
/// escala).
const BALANCO_MAXIMO: f32 = 36.0;

/// As janelas deslizando do lugar velho para o novo.
struct Animacao {
    comeco: u64,
    /// De onde cada janela sai (o canto da área do app).
    de: Vec<(u32, (i32, i32))>,
}

/// Uma linha da caixa da busca: o nome de um grupo, ou um resultado.
enum LinhaDaBusca {
    Grupo(&'static str, Retangulo),
    Resultado(usize, Retangulo),
}

/// Como a imagem de instalação ligou (`modo=` em `/info/partida`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ModoImagem {
    Teste,
    Instalar,
}

/// O modo da imagem, só quando o sistema ligou mesmo pela imagem de
/// instalação.
fn ler_modo_imagem() -> Option<ModoImagem> {
    libupaon::arquivos::info("/info/instalacao").ok()?;
    let texto = libupaon::arquivos::ler_arquivo("/info/partida").ok()?;
    let texto = String::from_utf8_lossy(&texto).into_owned();
    match texto
        .split_whitespace()
        .find_map(|o| o.strip_prefix("modo="))?
    {
        "teste" => Some(ModoImagem::Teste),
        "instalar" => Some(ModoImagem::Instalar),
        _ => None,
    }
}

/// O fuso do instalador (`/config/regiao.toml`), em minutos: os do Brasil
/// não têm horário de verão desde 2019.
fn ler_fuso() -> Option<i64> {
    let texto = libupaon::arquivos::ler_arquivo("/config/regiao.toml").ok()?;
    let texto = String::from_utf8_lossy(&texto).into_owned();
    let fuso = texto.lines().find_map(|l| {
        let (chave, valor) = l.split_once('=')?;
        (chave.trim() == "fuso").then(|| String::from(valor.trim().trim_matches('"')))
    })?;
    match fuso.as_str() {
        "America/Noronha" => Some(-120),
        "America/Sao_Paulo" => Some(-180),
        "America/Manaus" => Some(-240),
        "America/Rio_Branco" => Some(-300),
        "UTC" => Some(0),
        _ => None,
    }
}

/// A cor de um app nos ícones e na dock do modo clássico: uma das cores das
/// ilhas, escolhida pelo nome do programa.
fn cor_do_app(programa: &str) -> u32 {
    const CORES: [u32; 6] = [0x3d7eff, 0x2fb37a, 0xe0a030, 0xc0508a, 0x8a6ee0, 0x2a9bb0];
    let soma = programa
        .bytes()
        .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    CORES[soma as usize % CORES.len()]
}

/// O ícone "Instalar o Upaon" na área de trabalho de teste.
fn icone_instalar() -> Retangulo {
    Retangulo::novo(px(24), px(24), px(150), px(118))
}

/// Para onde vão os toques até o dedo sair.
enum Toque {
    Nenhum,
    App(u32),
    Arraste(Arraste),
    /// Começou na barra, no menu ou no fundo: o resto do toque é ignorado.
    Ignorado,
    /// Um app está arrastando um texto (`Vitral::arrastado`).
    Texto,
    /// No tablet, o divisor entre os dois apps (Etapa 14).
    Divisor,
}

struct Vitral {
    info: InfoTela,
    tela: Superficie,
    /// A imagem montada (no formato da tela), copiada para a tela por
    /// pedaços.
    quadro: Vec<u32>,
    /// O tamanho do monitor principal (onde ficam a barra, o menu e a
    /// busca), que começa em (0, 0).
    largura: i32,
    altura: i32,
    /// O tamanho da imagem da tela inteira, com todos os monitores lado a
    /// lado (Etapa 12e).
    total: (i32, i32),
    /// Onde cada monitor ligado fica na imagem: o primeiro é o principal.
    monitores: Vec<Retangulo>,
    /// As saídas de vídeo, como o núcleo diz (ligadas ou não).
    saidas: Vec<libupaon::tela::SaidaTela>,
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
    /// O tamanho da tela que o serviço `entrada` usa nas contas dos pontos.
    tamanho_da_entrada: (i32, i32),
    /// As resoluções da tela e se a troca vale na hora (Etapa 12e).
    modos: Vec<(u32, u32)>,
    modos_na_hora: bool,
    /// Uma resolução nova esperando a pessoa confirmar: a de antes e até
    /// quando espera (ms) antes de voltar sozinha.
    confirmar: Option<((u32, u32), u64)>,
    /// A pergunta é a do boot: a resolução nova veio do gerenciador de
    /// boot, e voltar é guardar a de antes e reiniciar.
    confirmar_no_boot: bool,
    /// Os pontos da tela debaixo da seta desenhada, e onde.
    debaixo_da_seta: Option<((i32, i32, i32), Vec<u32>)>,
    /// O que mudou na tela e ainda não foi mandado para o dispositivo.
    sujo: Option<Retangulo>,
    /// A ponta de escrita do canal do `vitral`, que cada app novo recebe.
    saida: Arquivo,
    sair: bool,
    /// Aberto pelo `farol` (`--sessao`): com a tela de entrada.
    modo_sessao: bool,
    /// A imagem de instalação ligou para testar ou para instalar (Etapa
    /// 12d): sem a tela de entrada, com o instalador.
    modo_imagem: Option<ModoImagem>,
    /// O fuso de `/config/regiao.toml`, em minutos a partir do UTC, e o
    /// nome curto; sem ele, o relógio mostra o UTC.
    fuso: Option<i64>,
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
    busca: Option<Busca>,
    animacao: Option<Animacao>,
    /// Cortes diretos no lugar das animações (acessibilidade).
    reduzir_movimento: bool,
    /// Os quadros atrasaram: sem animações até o fim da sessão.
    nivel_minimo: bool,
    /// Ao trocar de ilha: de que lado as janelas entram (-1 de cima, 1 de
    /// baixo).
    entrada_de_ilha: i32,
    /// Por onde se pede batidas ao relógio de quadros, e o processo dele.
    relogio: Option<(Arquivo, u32)>,
    /// O `upa` que o app Loja pediu (Etapa 15), rodando: o processo, a
    /// janela da Loja e o pedido.
    loja: Option<(u32, u32, String)>,
    /// A ilha de antes da última troca.
    ilha_antes: usize,
    notificacoes: Vec<Notificacao>,
    area_de_transferencia: String,
    arrastado: Option<TextoArrastado>,
    /// Onde o dedo (ou a seta com o botão apertado) está.
    ponto: (i32, i32),
    /// A Edição Móvel (Etapa 13): um app por vez, na tela inteira.
    movel: Option<Movel>,
    /// A tela girada 90° (Etapa 13): a imagem é montada deitada e vai para
    /// a tela em pé (ou o contrário). Só com um monitor.
    girada: bool,
    /// O modo clássico (Etapa 15b): as janelas que saíram do trilho quando
    /// ele foi ligado (ou abriram nele) e voltam ao trilho quando ele for
    /// desligado; as maximizadas, com o lugar de antes; o que o último
    /// anúncio escreveu.
    soltas_pelo_classico: Vec<u32>,
    maximizadas: Vec<(u32, Retangulo)>,
    ultimo_classico: String,
    /// O balanço da janela arrastada (ou voltando ao lugar depois).
    balanco: Option<Balanco>,
    /// Um teclado USB ligado (o teclado acoplável do tablet, Etapa 14).
    teclado_acoplado: bool,
    /// Os quadros do balanço atrasaram uma vez: sem balanço daqui em diante.
    balanco_lento: bool,
    /// Até quando o relógio de quadros já vai bater.
    batidas_ate: u64,
    /// A imagem da janela arrastada, antes de ir para a tela com a
    /// transparência e o balanço.
    camada: Vec<u32>,
}

/// Um item da dock do modo clássico.
#[derive(Clone, PartialEq, Eq)]
enum ItemDaDock {
    Inicio,
    App(String),
}

/// `reduzir_movimento = true` em `/config/vitral/acessibilidade.toml`.
fn ler_reduzir_movimento() -> bool {
    libupaon::arquivos::ler_arquivo(ARQUIVO_ACESSIBILIDADE)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .is_some_and(|t| {
            t.lines().any(|l| {
                let l = l.split('#').next().unwrap_or("");
                l.split_once('=').is_some_and(|(chave, valor)| {
                    chave.trim() == "reduzir_movimento" && valor.trim() == "true"
                })
            })
        })
}

/// O tema guardado em `/config/vitral/aparencia.toml`: claro, a não ser
/// que diga `tema = "escuro"`.
fn ler_tema_escuro() -> bool {
    libupaon::arquivos::ler_arquivo(ARQUIVO_APARENCIA)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .is_some_and(|t| {
            t.lines().any(|l| {
                let l = l.split('#').next().unwrap_or("");
                l.split_once('=').is_some_and(|(chave, valor)| {
                    chave.trim() == "tema" && valor.trim().trim_matches('"') == "escuro"
                })
            })
        })
}

/// Guarda um arquivo de `/config/vitral` (o tema, o "Reduzir movimento").
fn guardar_config(caminho: &str, texto: &str) -> Result<(), libupaon::Erro> {
    if libupaon::arquivos::info("/config/vitral").is_err() {
        libupaon::arquivos::criar_pasta("/config/vitral")?;
    }
    Arquivo::criar(caminho)?.escrever(texto.as_bytes())
}

/// O modo desenvolvedor (Etapa 15): troca a linha `ligado` de
/// `/config/desenvolvedor.toml` e deixa as chaves como estão. O `upa`
/// usa o arquivo (veja `upa desenvolvedor`).
fn mudar_desenvolvedor(ligado: bool) {
    const ARQUIVO: &str = "/config/desenvolvedor.toml";
    let antigo = libupaon::arquivos::ler_arquivo(ARQUIVO)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let texto = com_ligado(&antigo, ligado);
    let resultado = Arquivo::criar(ARQUIVO)
        .and_then(|a| a.escrever(texto.as_bytes()))
        .and_then(|_| libupaon::arquivos::mudar_permissoes(ARQUIVO, 0o644));
    match resultado {
        Ok(()) => eimprimirln!(
            "vitral: modo desenvolvedor {}",
            if ligado { "ligado" } else { "desligado" }
        ),
        Err(e) => eimprimirln!("vitral: não consegui guardar o modo desenvolvedor: {e}"),
    }
}

/// `texto` com a linha `ligado = ...` do começo trocada (ou posta).
fn com_ligado(texto: &str, ligado: bool) -> String {
    let nova = format!("ligado = {ligado}");
    let mut saida = String::new();
    let mut trocou = false;
    let mut na_raiz = true;
    for linha in texto.lines() {
        let limpa = linha.split('#').next().unwrap_or("").trim();
        if limpa.starts_with('[') {
            if !trocou {
                saida += &nova;
                saida.push('\n');
                trocou = true;
            }
            na_raiz = false;
        }
        if na_raiz
            && limpa
                .split_once('=')
                .is_some_and(|(c, _)| c.trim() == "ligado")
        {
            if !trocou {
                saida += &nova;
                saida.push('\n');
                trocou = true;
            }
            continue;
        }
        saida += linha;
        saida.push('\n');
    }
    if !trocou {
        if saida.is_empty() {
            saida += "# O modo desenvolvedor (veja upa desenvolvedor). Vem desligado.\n";
        }
        saida += &nova;
        saida.push('\n');
    }
    saida
}

/// A escala guardada em `/config/vitral/aparencia.toml` (`escala = 150`),
/// se houver.
/// A Edição Móvel está ligada (para a escala guardada à parte: o celular
/// tem a dele, `escala_movel`).
static EDICAO_MOVEL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// A Edição Tablet (Etapa 14): a Edição Móvel numa tela grande, com dois
/// apps lado a lado. `EDICAO_MOVEL` também fica ligada.
static EDICAO_TABLET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// O modo clássico da área de trabalho (Etapa 15b): janelas soltas, ícones
/// na área de trabalho e uma barra ou uma dock. Guardado em
/// `/config/vitral/aparencia.toml` (`area_de_trabalho` e `apps_abertos`).
static CLASSICO: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static DOCK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Um texto de `/config/vitral/aparencia.toml`, sem as aspas.
fn ler_da_aparencia(nome: &str) -> Option<String> {
    let texto = libupaon::arquivos::ler_arquivo(ARQUIVO_APARENCIA).ok()?;
    let texto = String::from_utf8(texto).ok()?;
    texto.lines().find_map(|l| {
        let (chave, valor) = l.split('#').next()?.split_once('=')?;
        (chave.trim() == nome).then(|| valor.trim().trim_matches('"').into())
    })
}

/// O modo da área de trabalho guardado: clássico e, nele, a dock.
fn ler_area_de_trabalho() -> (bool, bool) {
    (
        ler_da_aparencia("area_de_trabalho").as_deref() == Some("classico"),
        ler_da_aparencia("apps_abertos").as_deref() == Some("dock"),
    )
}

/// As chaves da escala em `/config/vitral/aparencia.toml`: a da área de
/// trabalho, a do celular e a do tablet (cada aparelho tem a dele).
const CHAVES_DA_ESCALA: [&str; 3] = ["escala", "escala_movel", "escala_tablet"];

fn chave_da_escala() -> &'static str {
    if EDICAO_TABLET.load(core::sync::atomic::Ordering::Relaxed) {
        "escala_tablet"
    } else if EDICAO_MOVEL.load(core::sync::atomic::Ordering::Relaxed) {
        "escala_movel"
    } else {
        "escala"
    }
}

fn ler_escala() -> Option<u32> {
    ler_escala_de(chave_da_escala())
}

fn ler_escala_de(nome: &str) -> Option<u32> {
    let texto = libupaon::arquivos::ler_arquivo(ARQUIVO_APARENCIA).ok()?;
    let texto = String::from_utf8(texto).ok()?;
    texto.lines().find_map(|l| {
        let l = l.split('#').next().unwrap_or("");
        let (chave, valor) = l.split_once('=')?;
        if chave.trim() != nome {
            return None;
        }
        let e: u32 = valor.trim().trim_end_matches('%').parse().ok()?;
        tema::ESCALAS.contains(&e).then_some(e)
    })
}

/// A escala que o `vitral` escolhe sozinho quando ninguém escolheu: pelo
/// tamanho da tela, porque o QEMU e o VirtualBox não dizem o tamanho do
/// monitor em centímetros (o EDID entra com a troca de resolução).
fn escala_automatica(largura: u32, altura: u32) -> u32 {
    match largura.min(altura * 16 / 10) {
        3000.. => 200,
        2400.. => 150,
        1900.. => 125,
        _ => 100,
    }
}

/// Guarda o tema e a escala para a próxima vez.
/// A edição do aparelho: a Móvel (Etapa 13) com `edicao=movel` na linha
/// de comando do núcleo ou `edicao = "movel"` em `/config/edicao.toml`, e a
/// Tablet (Etapa 14) com `tablet` no lugar de `movel`. Devolve `None` na
/// área de trabalho.
fn ler_edicao() -> Option<&'static str> {
    let valida = |v: &str| match v {
        "movel" => Some("movel"),
        "tablet" => Some("tablet"),
        _ => None,
    };
    let na_partida = libupaon::arquivos::ler_arquivo("/info/partida")
        .ok()
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .and_then(|t| {
            t.split_whitespace()
                .find_map(|o| o.strip_prefix("edicao=").and_then(valida))
        });
    let no_arquivo = || {
        libupaon::arquivos::ler_arquivo("/config/edicao.toml")
            .ok()
            .map(|t| String::from_utf8_lossy(&t).into_owned())
            .and_then(|t| {
                t.lines().find_map(|l| {
                    let (c, v) = l.split('#').next()?.split_once('=')?;
                    (c.trim() == "edicao")
                        .then(|| valida(v.trim().trim_matches('"')))
                        .flatten()
                })
            })
    };
    na_partida.or_else(no_arquivo)
}

/// A escala do tablet pela largura da tela deitada: a tela de 1280x800 do
/// PineTab 2 fica a 125%.
fn escala_tablet(largura: u32, altura: u32) -> u32 {
    match largura.min(altura) {
        1600.. => 200,
        1200.. => 150,
        800.. => 125,
        _ => 100,
    }
}

/// A escala do celular pela largura da tela em pé: a tela de 720 pontos
/// do PinePhone fica com 360 pontos "de verdade", como nos outros
/// celulares.
fn escala_movel(largura: u32, altura: u32) -> u32 {
    let lado = largura.min(altura);
    if lado >= 720 {
        200
    } else if lado >= 540 {
        150
    } else {
        100
    }
}

fn guardar_aparencia() -> Result<(), libupaon::Erro> {
    let mut texto = format!(
        "# A aparência do Upaon: o tema (\"claro\" ou \"escuro\") e a escala\n\
         # da interface, de 100 a 200 em passos de 25 (a do celular é a\n\
         # escala_movel, e a do tablet, a escala_tablet).\n\
         tema = \"{}\"\n{} = {}\n",
        tema::nome(tema::atual().escuro),
        chave_da_escala(),
        tema::escala()
    );
    texto += &format!(
        "# A cor de destaque: mare, zinidtech, roxo, laranja, verde ou rosa.\n\
         destaque = \"{}\"\n",
        tema::DESTAQUES[tema::destaque() as usize].nome
    );
    for chave in CHAVES_DA_ESCALA
        .into_iter()
        .filter(|&c| c != chave_da_escala())
    {
        let Some(outra) = ler_escala_de(chave) else {
            continue;
        };
        texto += &format!("{chave} = {outra}\n");
    }
    texto += &format!(
        "# A área de trabalho: \"ilhas\" (Ilhas e Trilho) ou \"classico\", e no\n\
         # clássico os apps abertos numa \"barra\" ou numa \"dock\".\n\
         area_de_trabalho = \"{}\"\napps_abertos = \"{}\"\n",
        if CLASSICO.load(core::sync::atomic::Ordering::Relaxed) {
            "classico"
        } else {
            "ilhas"
        },
        if DOCK.load(core::sync::atomic::Ordering::Relaxed) {
            "dock"
        } else {
            "barra"
        },
    );
    guardar_config(ARQUIVO_APARENCIA, &texto)
}

/// A resolução guardada em `/config/tela.toml` (`resolucao = "1920x1080"`),
/// que o gerenciador de boot também lê.
/// Um valor de `/config/tela.toml`, sem as aspas.
fn ler_da_tela(chave: &str) -> Option<String> {
    let texto = libupaon::arquivos::ler_arquivo(ARQUIVO_TELA).ok()?;
    let texto = String::from_utf8(texto).ok()?;
    texto.lines().find_map(|l| {
        let (c, valor) = l.split('#').next()?.split_once('=')?;
        (c.trim() == chave).then(|| valor.trim().trim_matches('"').into())
    })
}

fn tamanho_de(texto: &str) -> Option<(u32, u32)> {
    let (l, a) = texto.trim().split_once('x')?;
    Some((l.trim().parse().ok()?, a.trim().parse().ok()?))
}

fn ler_resolucao() -> Option<(u32, u32)> {
    tamanho_de(&ler_da_tela("resolucao")?)
}

/// Os outros monitores (Etapa 12e), da segunda saída de vídeo em diante:
/// um tamanho ou `None` (desligado) para cada; `None` sem escolha.
fn ler_outros_monitores() -> Option<Vec<Option<(u32, u32)>>> {
    let texto = ler_da_tela("outros_monitores")?;
    Some(
        texto
            .split(',')
            .filter(|p| !p.trim().is_empty())
            .map(tamanho_de)
            .collect(),
    )
}

fn guardar_tela(
    resolucao: (u32, u32),
    outros: Option<&[Option<(u32, u32)>]>,
) -> Result<(), libupaon::Erro> {
    guardar_tela_com(resolucao, outros, None)
}

/// Como `guardar_tela`; com `antes`, a resolução nova ainda espera a
/// pessoa confirmar no próximo boot (`confirmar_antes`), e sem resposta o
/// `vitral` volta para `antes`.
fn guardar_tela_com(
    resolucao: (u32, u32),
    outros: Option<&[Option<(u32, u32)>]>,
    antes: Option<(u32, u32)>,
) -> Result<(), libupaon::Erro> {
    let (largura, altura) = resolucao;
    let mut texto = format!(
        "# A resolução da tela, que o gerenciador de boot e a área de trabalho\n\
         # usam. Troque nas Configurações.\nresolucao = \"{largura}x{altura}\"\n"
    );
    if let Some((l, a)) = antes {
        texto.push_str(&format!(
            "# A resolução nova ainda não foi confirmada: sem resposta no boot,\n\
             # a tela volta para esta.\nconfirmar_antes = \"{l}x{a}\"\n"
        ));
    }
    let outros = outros.map(<[_]>::to_vec).or_else(ler_outros_monitores);
    if let Some(outros) = outros {
        let lista: Vec<String> = outros
            .iter()
            .map(|t| t.map_or("desligado".into(), |(l, a)| format!("{l}x{a}")))
            .collect();
        texto.push_str(&format!(
            "# Os outros monitores, da segunda saída de vídeo em diante.\n\
             outros_monitores = \"{}\"\n",
            lista.join(",")
        ));
    }
    Arquivo::criar(ARQUIVO_TELA)?.escrever(texto.as_bytes())
}

fn guardar_resolucao(largura: u32, altura: u32) -> Result<(), libupaon::Erro> {
    guardar_tela((largura, altura), None)
}

/// A tela girada fica em `/config/vitral/tela-girada.toml` (`girada =
/// true`), à parte da resolução, que o gerenciador de boot também lê.
const ARQUIVO_GIRADA: &str = "/config/vitral/tela-girada.toml";

fn ler_girada() -> bool {
    libupaon::arquivos::ler_arquivo(ARQUIVO_GIRADA)
        .ok()
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .is_some_and(|t| {
            t.lines().any(|l| {
                l.split('#')
                    .next()
                    .and_then(|l| l.split_once('='))
                    .is_some_and(|(c, v)| c.trim() == "girada" && v.trim() == "true")
            })
        })
}

fn guardar_girada(girada: bool) -> Result<(), libupaon::Erro> {
    guardar_config(
        ARQUIVO_GIRADA,
        &format!(
            "# A tela girada 90° (o celular deitado). Troque nas Configurações.\ngirada = {girada}\n"
        ),
    )
}

/// `vitral --relogio`: o relógio de quadros. Cada pedido que chega pela
/// entrada vale umas batidas, uma a cada 16 ms, pelo tempo de uma
/// animação; sem pedido, ele dorme no `ler`.
fn relogio() -> i32 {
    let pedidos = Arquivo::do_descritor(0);
    let mut espaco = [0u8; 64];
    loop {
        match pedidos.ler(&mut espaco) {
            Ok(0) | Err(_) => return 0,
            Ok(_) => {}
        }
        let fim = libupaon::tempo() + DURACAO_ANIMACAO + 32;
        while libupaon::tempo() < fim {
            libupaon::dormir(16);
            if Mensagem::Batida.enviar(1).is_err() {
                return 0;
            }
        }
    }
}

/// `vitral --loja <instalar|remover> <app>`: o ajudante da loja. Roda o
/// `upa` (com a saída nos erros do `vitral`, o console), espera e avisa o
/// `vitral` pelo canal dele, a saída deste processo, com `LojaFeito`: o
/// laço do `vitral` só acorda com uma mensagem.
fn ajudante_da_loja(acao: &str, app: &str) -> i32 {
    let codigo = processo::criar(
        &format!("{PASTA_PROGRAMAS}/upa"),
        &["upa", "loja", acao, app, "--sim"],
        [HERDAR, 2, HERDAR],
    )
    .ok()
    .and_then(|pid| processo::esperar(pid, false).ok().flatten())
    .map_or(1, |(_, c)| c);
    let _ = Mensagem::LojaFeito {
        id: 0,
        sucesso: codigo == 0,
    }
    .enviar(1);
    0
}

fn principal() -> i32 {
    if libupaon::argumentos().nth(1) == Some("--relogio") {
        return relogio();
    }
    if libupaon::argumentos().nth(1) == Some("--loja") {
        let args: Vec<&str> = libupaon::argumentos().skip(2).collect();
        return match args[..] {
            [acao, app] => ajudante_da_loja(acao, app),
            _ => 2,
        };
    }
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
    let edicao = ler_edicao();
    let edicao_movel = edicao.is_some();
    let edicao_tablet = edicao == Some("tablet");
    EDICAO_MOVEL.store(edicao_movel, core::sync::atomic::Ordering::Relaxed);
    EDICAO_TABLET.store(edicao_tablet, core::sync::atomic::Ordering::Relaxed);
    let (classico, dock) = ler_area_de_trabalho();
    CLASSICO.store(classico, core::sync::atomic::Ordering::Relaxed);
    DOCK.store(dock, core::sync::atomic::Ordering::Relaxed);
    if edicao_tablet {
        eimprimirln!("vitral: Edição Tablet");
    } else if edicao_movel {
        eimprimirln!("vitral: Edição Móvel");
    }
    tema::mudar(ler_tema_escuro());
    tema::mudar_destaque(
        ler_da_aparencia("destaque")
            .and_then(|n| tema::destaque_pelo_nome(&n))
            .unwrap_or(0),
    );
    tema::mudar_escala(ler_escala().unwrap_or_else(|| {
        if edicao_tablet {
            escala_tablet(info.largura, info.altura)
        } else if edicao_movel {
            escala_movel(info.largura, info.altura)
        } else {
            escala_automatica(info.largura, info.altura)
        }
    }));
    match libtela::letras::fonte_da_interface() {
        Some(fonte) => eimprimirln!("vitral: fonte da interface: {fonte}"),
        None => eimprimirln!("vitral: sem o pacote de fontes; texto com a fonte de emergência"),
    }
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
        total: (largura, altura),
        monitores: vec![Retangulo::novo(0, 0, largura, altura)],
        saidas: Vec::new(),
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
        tamanho_da_entrada: (largura, altura),
        modos: Vec::new(),
        modos_na_hora: false,
        confirmar: None,
        confirmar_no_boot: false,
        debaixo_da_seta: None,
        sujo: None,
        saida: escrita,
        sair: false,
        modo_sessao,
        modo_imagem: if modo_sessao { ler_modo_imagem() } else { None },
        fuso: ler_fuso(),
        sessao: None,
        tela_de_entrada: modo_sessao.then(TelaDeEntrada::nova),
        entrada: None,
        trilho: Trilho::novo(),
        sistema_sozinha: false,
        ultimo_trilho: String::new(),
        soltas_pelo_classico: Vec::new(),
        maximizadas: Vec::new(),
        ultimo_classico: String::new(),
        balanco: None,
        teclado_acoplado: false,
        balanco_lento: false,
        batidas_ate: 0,
        camada: Vec::new(),
        busca: None,
        animacao: None,
        reduzir_movimento: ler_reduzir_movimento(),
        nivel_minimo: false,
        entrada_de_ilha: 0,
        relogio: None,
        loja: None,
        ilha_antes: 0,
        notificacoes: Vec::new(),
        area_de_transferencia: String::new(),
        arrastado: None,
        ponto: (0, 0),
        movel: edicao_movel.then(|| Movel {
            tablet: edicao_tablet,
            divisao: 50,
            ..Movel::default()
        }),
        girada: false,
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
    // O relógio de quadros, ligado ao canal do vitral.
    if let Ok((leitura, escrita)) = criar_canal() {
        match processo::criar(
            &format!("{PASTA_PROGRAMAS}/vitral"),
            &["vitral", "--relogio"],
            [
                leitura.descritor() as i64,
                vitral.saida.descritor() as i64,
                HERDAR,
            ],
        ) {
            Ok(pid) => vitral.relogio = Some((escrita, pid)),
            Err(e) => eimprimirln!("vitral: sem o relógio de quadros (sem animações): {e}"),
        }
    }
    vitral.anunciar_tema();
    vitral.ler_modos();
    vitral.confirmar_resolucao_do_boot();
    if ler_girada() && vitral.monitores.len() == 1 {
        vitral.girada = true;
        vitral.retomar_tela();
        eimprimirln!("vitral: tela girada ({})", vitral.em_pe_ou_deitada());
    }
    if vitral.movel.is_some() {
        match libupaon::energia::pegar_botao() {
            Ok(()) => eimprimirln!("vitral: o botão de energia suspende e acorda"),
            Err(e) => eimprimirln!("vitral: sem o botão de energia: {e}"),
        }
    }
    if let Some(modo) = vitral.modo_imagem {
        vitral.comecar_modo_imagem(modo);
    } else if modo_sessao {
        vitral.anunciar_tela_de_entrada();
    } else {
        for nome in nomes {
            vitral.abrir_app(nome);
        }
        eimprimirln!("vitral: área de trabalho pronta");
        if m_app_none(&vitral.movel) {
            vitral.anunciar_inicio();
        }
    }

    let mut leitor = Leitor::novo(pedidos.descritor());
    while !vitral.sair {
        let Some(mensagem) = leitor.proxima() else {
            break;
        };
        vitral.esconder_seta();
        vitral.tratar(mensagem);
        vitral.conferir_resolucao();
        vitral.mostrar_seta();
        vitral.mandar();
    }
    vitral.fechar_tudo();
    if let Some(entrada) = vitral.entrada.take() {
        let _ = processo::matar(entrada);
        let _ = processo::esperar(entrada, false);
    }
    vitral.parar_relogio();
    eimprimirln!("vitral: fim");
    0
}

/// O retângulo de um painel flutuante com a sombra suave em volta (no tema
/// claro), para redesenhar a sombra junto.
/// A Edição Móvel está na tela inicial.
fn m_app_none(movel: &Option<Movel>) -> bool {
    movel.as_ref().is_some_and(|m| m.app.is_none())
}

fn com_sombra(r: Retangulo) -> Retangulo {
    Retangulo::novo(r.x - 9, r.y - 1, r.largura + 18, r.altura + 18)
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

    /// A imagem inteira, com todos os monitores.
    fn tela_toda(&self) -> Retangulo {
        Retangulo::novo(0, 0, self.total.0, self.total.1)
    }

    /// Em que monitor fica o ponto (x, y): 0 é o principal.
    fn monitor_em(&self, x: i32, y: i32) -> usize {
        self.monitores
            .iter()
            .position(|m| m.contem(x, y))
            .unwrap_or(0)
    }

    /// Em que monitor a janela aparece (0 também quando não aparece).
    fn monitor_da_janela(&self, id: u32) -> usize {
        self.trilho
            .ilha_de(id)
            .and_then(|i| self.trilho.monitor_da_ilha(i))
            .unwrap_or(0)
    }

    /// A área das janelas (a tela sem a barra de tarefas).
    fn area_de_trabalho(&self) -> Retangulo {
        Retangulo::novo(0, 0, self.largura, self.altura - px(ALTURA_BARRA))
    }

    fn barra(&self) -> Retangulo {
        Retangulo::novo(
            0,
            self.altura - px(ALTURA_BARRA),
            self.largura,
            px(ALTURA_BARRA),
        )
    }

    fn botao_inicio(&self) -> Retangulo {
        if self.dock()
            && let Some((_, q)) = self.itens_da_dock().into_iter().next()
        {
            return q;
        }
        Retangulo::novo(
            px(4),
            self.altura - px(ALTURA_BARRA) + px(4),
            px(LARGURA_INICIO),
            px(ALTURA_BARRA) - px(8),
        )
    }

    /// Os botões das ilhas, depois do Início: um por ilha e o "+", que
    /// abre uma ilha nova.
    fn botoes_das_ilhas(&self) -> Vec<(usize, Retangulo)> {
        // O modo clássico não mostra as ilhas.
        if self.classico() {
            return Vec::new();
        }
        let x0 = px(4) + px(LARGURA_INICIO) + px(8);
        (0..=self.trilho.ilhas.len())
            .map(|i| {
                let x = x0 + i as i32 * (px(LARGURA_BOTAO_ILHA) + px(4));
                let q = Retangulo::novo(
                    x,
                    self.altura - px(ALTURA_BARRA) + px(4),
                    px(LARGURA_BOTAO_ILHA),
                    px(ALTURA_BARRA) - px(8),
                );
                (i, q)
            })
            .collect()
    }

    /// O botão de cada janela da ilha na barra, na ordem do trilho.
    fn botoes_da_barra(&self) -> Vec<(u32, Retangulo)> {
        // Na dock, os apps têm os itens dela.
        if self.dock() {
            return Vec::new();
        }
        let ids: Vec<u32> = self.trilho.ilha().janelas().collect();
        let ilhas = if self.classico() {
            0
        } else {
            (self.trilho.ilhas.len() as i32 + 1) * (px(LARGURA_BOTAO_ILHA) + px(4)) + px(8)
        };
        let x0 = px(4) + px(LARGURA_INICIO) + px(8) + ilhas;
        let espaco = (self.largura - x0 - px(120)).max(0);
        let cada = if ids.is_empty() {
            0
        } else {
            (espaco / ids.len() as i32 - px(4)).min(px(LARGURA_BOTAO_JANELA))
        };
        ids.iter()
            .enumerate()
            .map(|(i, &id)| {
                let x = x0 + i as i32 * (cada + px(4));
                let q = Retangulo::novo(
                    x,
                    self.altura - px(ALTURA_BARRA) + px(4),
                    cada,
                    px(ALTURA_BARRA) - px(8),
                );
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
        let altura = quantos as i32 * px(ALTURA_ITEM) + px(16);
        Retangulo::novo(
            self.botao_inicio()
                .x
                .min(self.largura - px(LARGURA_MENU) - px(4)),
            self.altura - px(ALTURA_BARRA) - altura,
            px(LARGURA_MENU),
            altura,
        )
    }

    /// Os itens do menu: os apps do catálogo e, por último, "Sair".
    fn itens_menu(&self) -> Vec<(String, Retangulo)> {
        let menu = self.retangulo_menu();
        let item = |i: usize| {
            Retangulo::novo(
                menu.x + px(8),
                menu.y + px(8) + i as i32 * px(ALTURA_ITEM),
                px(LARGURA_MENU) - px(16),
                px(ALTURA_ITEM),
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

    /// As janelas dos outros monitores, cada uma na ilha daquele monitor,
    /// com a altura toda (a barra fica só no principal).
    fn lugares_nos_outros(&self, minimizadas: &[u32]) -> Vec<(u32, Retangulo)> {
        let mut lugares = Vec::new();
        for (k, &ilha) in self.trilho.nos_outros.iter().enumerate() {
            let Some(&monitor) = self.monitores.get(k + 1) else {
                continue;
            };
            if ilha < self.trilho.ilhas.len() {
                lugares.extend(
                    self.trilho
                        .lugares_da(ilha, monitor, |j| minimizadas.contains(&j)),
                );
            }
        }
        lugares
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
        if self.movel.is_some() {
            self.arrumar_movel();
            return;
        }
        let minimizadas = self.minimizadas();
        let lugares = self
            .trilho
            .lugares(self.area_de_trabalho(), |j| minimizadas.contains(&j));
        let nos_outros = self.lugares_nos_outros(&minimizadas);
        let mut mudaram = Vec::new();
        let mut de = Vec::new();
        let entrada_de_ilha = core::mem::take(&mut self.entrada_de_ilha);
        for i in 0..self.apps.len() {
            let id = self.apps[i].id;
            let lugar = lugares
                .iter()
                .chain(nos_outros.iter())
                .find(|(j, _)| *j == id)
                .map(|&(_, q)| q);
            let na_tela = self
                .trilho
                .ilha_de(id)
                .is_some_and(|i| self.trilho.na_tela(i));
            let app = &mut self.apps[i];
            let estava_fora = app.fora;
            app.fora = !na_tela;
            let Some(moldura) = lugar else { continue };
            let area = area_de(moldura);
            // De onde a janela desliza: de outra ilha, um pouco acima ou
            // abaixo do lugar novo; do lugar velho, se já estava na tela.
            if entrada_de_ilha != 0 && estava_fora {
                de.push((id, (area.x, area.y + entrada_de_ilha * px(ENTRADA_DA_ILHA))));
            } else if !estava_fora
                && app.area.largura > 0
                && (app.area.x, app.area.y) != (area.x, area.y)
            {
                de.push((id, (app.area.x, app.area.y)));
            }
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
        let mut texto = format!("trilho da {}: {}", ilha.nome, colunas.join(", "));
        for (k, &i) in self.trilho.nos_outros.iter().enumerate() {
            let Some(outra) = self.trilho.ilhas.get(i) else {
                continue;
            };
            let colunas: Vec<String> = nos_outros
                .iter()
                .filter(|(id, _)| self.trilho.ilha_de(*id) == Some(i))
                .filter_map(|(id, q)| {
                    self.app(*id)
                        .map(|a| format!("{} {}+{}", a.programa, q.x, q.largura))
                })
                .collect();
            texto.push_str(&format!(
                "; monitor {}, {}: {}",
                k + 2,
                outra.nome,
                colunas.join(", ")
            ));
        }
        if texto != self.ultimo_trilho {
            eimprimirln!("vitral: {texto}");
            self.ultimo_trilho = texto;
        }
        self.animar(de);
        self.anunciar_classico();
        let mut r = juntar(self.area_de_trabalho(), self.barra());
        for &m in self.monitores.iter().skip(1) {
            r = juntar(r, m);
        }
        self.recompor(r);
    }

    /// Começa uma animação das janelas em `de` até o lugar de agora, se as
    /// animações estão ligadas.
    fn animar(&mut self, de: Vec<(u32, (i32, i32))>) {
        if de.is_empty() || self.reduzir_movimento || self.nivel_minimo || self.relogio.is_none() {
            return;
        }
        eimprimirln!(
            "vitral: animação de {} janela(s), {DURACAO_ANIMACAO} ms",
            de.len()
        );
        self.animacao = Some(Animacao {
            comeco: libupaon::tempo(),
            de,
        });
        if let Some((relogio, _)) = &self.relogio {
            let _ = relogio.escrever(&[1]);
        }
    }

    /// Uma batida do relógio: o próximo quadro da animação, ou o fim dela.
    fn batida(&mut self) {
        if self.balanco.is_some() {
            self.passo_do_balanco();
        }
        let Some(animacao) = &self.animacao else {
            return;
        };
        if libupaon::tempo().saturating_sub(animacao.comeco) >= DURACAO_ANIMACAO {
            self.animacao = None;
        }
        let comeco = libupaon::tempo();
        let r = self.area_de_trabalho();
        self.recompor(r);
        if self.animacao.is_some() && libupaon::tempo() - comeco > QUADRO_LENTO {
            // O quadro atrasou: cortes diretos daqui em diante.
            eimprimirln!("vitral: animações no nível mínimo (os quadros atrasaram)");
            self.nivel_minimo = true;
            self.animacao = None;
            self.recompor(r);
        }
    }

    /// Onde cada janela que anda está agora, na curva da animação (rápida
    /// no começo e devagar no fim).
    fn lugares_da_animacao(&self) -> Vec<(usize, Retangulo)> {
        let Some(animacao) = &self.animacao else {
            return Vec::new();
        };
        let t = (libupaon::tempo().saturating_sub(animacao.comeco) * 1000 / DURACAO_ANIMACAO)
            .min(1000) as i64;
        // 1 - (1 - t)³, em milésimos.
        let falta = 1000 - t;
        let p = 1000 - falta * falta * falta / 1_000_000;
        animacao
            .de
            .iter()
            .filter_map(|&(id, (x0, y0))| {
                let i = self.apps.iter().position(|a| a.id == id)?;
                let a = self.apps[i].area;
                let x = x0 + ((a.x - x0) as i64 * p / 1000) as i32;
                let y = y0 + ((a.y - y0) as i64 * p / 1000) as i32;
                Some((i, Retangulo::novo(x, y, a.largura, a.altura)))
            })
            .collect()
    }

    fn parar_relogio(&mut self) {
        if let Some((relogio, pid)) = self.relogio.take() {
            drop(relogio);
            let _ = processo::matar(pid);
            // O ajudante sai logo depois de avisar.
            libupaon::dormir(10);
            let _ = processo::esperar(pid, true);
        }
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
            let r = if self.girada {
                Retangulo::novo(
                    self.info.largura as i32 - (r.y + r.altura),
                    r.x,
                    r.altura,
                    r.largura,
                )
            } else {
                r
            };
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
        if self.movel.as_ref().is_some_and(|m| m.suspenso) {
            return;
        }
        let Some(r) = cruzar(r, self.tela_toda()) else {
            return;
        };
        let largura = self.total.0;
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
        } else if let Some(m) = &self.movel
            && m.app.is_none()
        {
            let abertos: Vec<String> = self.apps.iter().map(|a| a.nome.clone()).collect();
            let apps: Vec<String> = self.catalogo.iter().map(|e| e.nome.clone()).collect();
            movel::desenhar_inicio(
                &mut vista,
                self.largura,
                &abertos,
                &apps,
                |c| self.nativa(c),
                ox,
                oy,
            );
            // No tablet, depois de "dividir": o aviso de escolher o outro
            // lado.
            if m.esperando_lado.is_some() {
                let t = tema::atual();
                let aviso = "Escolha o app do outro lado";
                let tamanho = 13.0;
                let l = libtela::letras::medir(
                    aviso,
                    tamanho * tema::fator(),
                    libtela::letras::Estilo::Titulo,
                )
                .map_or(0, |l| l as i32);
                vista.escrever(
                    aviso,
                    (self.largura - l) / 2 + ox,
                    px(movel::ALTURA_STATUS) + px(12) + oy,
                    tamanho,
                    libtela::letras::Estilo::Titulo,
                    self.nativa(t.destaque),
                );
            }
        }
        // Numa animação, as janelas que andam são desenhadas no lugar do
        // quadro (o toque e o app usam o lugar de verdade).
        let animadas = self.lugares_da_animacao();
        let mut de_verdade = Vec::new();
        for &(i, q) in &animadas {
            de_verdade.push((i, self.apps[i].area));
            self.apps[i].area = q;
        }
        // O trilho, e por cima a camada flutuante. A janela solta que a
        // pessoa arrasta (ou que ainda balança) vai por uma camada à parte.
        let especial = self.janela_especial();
        let mut camada = core::mem::take(&mut self.camada);
        for flutuantes in [false, true] {
            for i in 0..self.apps.len() {
                let app = &self.apps[i];
                if self.trilho.flutuante(app.id) != flutuantes || !self.visivel(app) {
                    continue;
                }
                if let Some((id, opacidade)) = especial
                    && id == app.id
                {
                    if let Some(e) = self.extensao_especial()
                        && cruzar(e, r).is_some()
                    {
                        self.desenhar_solta(&mut vista, i, ox, oy, opacidade, &mut camada);
                    }
                } else if cruzar(app.moldura(), r).is_some() {
                    self.desenhar_janela(&mut vista, i, r, ox, oy);
                }
            }
        }
        self.camada = camada;
        for (i, q) in de_verdade {
            self.apps[i].area = q;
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
        if self.movel.is_some() {
            self.desenhar_movel(&mut vista, r, ox, oy);
        } else if self.tela_de_entrada.is_none() && cruzar(self.barra(), r).is_some() {
            self.desenhar_barra(&mut vista, ox, oy);
        }
        if self.menu && cruzar(com_sombra(self.retangulo_menu()), r).is_some() {
            self.desenhar_menu(&mut vista, ox, oy);
        }
        if self.busca.is_some() && cruzar(com_sombra(self.retangulo_busca()), r).is_some() {
            self.desenhar_busca(&mut vista, ox, oy);
        }
        if self.tela_de_entrada.is_none() {
            self.desenhar_notificacoes(&mut vista, r, ox, oy);
        }
        if self.confirmar.is_some()
            && cruzar(com_sombra(self.caixa_da_confirmacao().0), r).is_some()
        {
            self.desenhar_confirmacao(&mut vista, ox, oy);
        }
        if let Some(q) = self.retangulo_do_arrastado()
            && cruzar(q, r).is_some()
        {
            self.desenhar_arrastado(&mut vista, q, ox, oy);
        }
        // Para a tela, linha por linha (girada: a linha da imagem vira uma
        // coluna da tela, da direita para a esquerda).
        let lado = self.info.largura as i32;
        for y in r.y..r.y + r.altura {
            let inicio = (y * largura + r.x) as usize;
            for dx in 0..r.largura {
                let ponto = self.quadro[inicio + dx as usize];
                if self.girada {
                    self.tela.pintar(lado - 1 - y, r.x + dx, ponto);
                } else {
                    self.tela.pintar(r.x + dx, y, ponto);
                }
            }
        }
        self.marcar(r);
    }

    /// A cor do fundo na linha `y`: o degradê do tema, do topo da tela até
    /// embaixo.
    fn cor_do_fundo(&self, y: i32) -> u32 {
        let t = tema::atual();
        let f = (y.clamp(0, self.altura) * 255 / self.altura.max(1)) as u32;
        misturar(t.fundo_topo, t.fundo_base, f)
    }

    /// A cor da barra composta sobre o fundo na linha `y` (para o diário e
    /// os testes conferirem a tela).
    fn cor_da_barra(&self, y: i32) -> u32 {
        let t = tema::atual();
        misturar(self.cor_do_fundo(y), t.barra, t.barra_opacidade)
    }

    /// O fundo: um degradê e a marca no meio.
    fn desenhar_fundo(&self, vista: &mut Superficie, r: Retangulo, ox: i32, oy: i32) {
        let t = tema::atual();
        // Na tela de entrada não há barra: o fundo vai até embaixo, e a
        // marca fica em cima do painel.
        let area = if self.tela_de_entrada.is_some() {
            self.tela_toda()
        } else {
            self.area_de_trabalho()
        };
        // O degradê vai até embaixo: a barra é translúcida e deixa ver o
        // fundo atrás dela.
        for y in r.y..r.y + r.altura {
            let cor = self.nativa(self.cor_do_fundo(y));
            vista.preencher(Retangulo::novo(0, y + oy, r.largura, 1), cor);
        }
        let (cx, mut cy) = area.centro();
        if self.tela_de_entrada.is_some() {
            cy = TelaDeEntrada::painel(self.largura, self.altura).y - px(70);
        }
        if self.modo_imagem == Some(ModoImagem::Teste)
            && self.tela_de_entrada.is_none()
            && cruzar(icone_instalar(), r).is_some()
        {
            self.desenhar_icone_instalar(vista, ox, oy);
        }
        let escala = 6;
        if self.classico() && self.tela_de_entrada.is_none() {
            self.desenhar_icones(vista, r, ox, oy);
        }
        let largura = largura_texto("Upaon", escala);
        let x = cx - largura / 2;
        let y = cy - px(4 * escala);
        let marca = Retangulo::novo(
            x - px(8),
            y - px(8),
            largura + px(40),
            px(8 * escala) + px(16),
        );
        if cruzar(marca, r).is_some() {
            vista.texto(
                "Upaon",
                x + ox,
                y + oy,
                escala,
                self.nativa(misturar(t.fundo_topo, t.texto, 18)),
            );
            let ponto = Retangulo::novo(
                x + largura + px(6) + ox,
                y + px(6 * escala) + oy,
                px(2 * escala),
                px(2 * escala),
            );
            vista.preencher(ponto, self.nativa(misturar(t.fundo_topo, t.marca, 90)));
        }
    }

    /// Uma janela, com os cantos arredondados: guarda o que está embaixo
    /// dos quatro cantos, desenha a janela e mistura de volta o que fica
    /// fora da curva, com a borda acompanhando a curva.
    fn desenhar_janela(&self, vista: &mut Superficie, i: usize, r: Retangulo, ox: i32, oy: i32) {
        let app = &self.apps[i];
        let raio = self.raio_da_janela(app);
        if raio == 0 {
            return self.desenhar_janela_quadrada(vista, i, r, ox, oy);
        }
        let m = app.moldura();
        let quinas = [
            (m.x, m.y),
            (m.x + m.largura - raio, m.y),
            (m.x, m.y + m.altura - raio),
            (m.x + m.largura - raio, m.y + m.altura - raio),
        ];
        let mut guardados = Vec::with_capacity((4 * raio * raio) as usize);
        for &(qx, qy) in &quinas {
            for y in qy..qy + raio {
                for x in qx..qx + raio {
                    guardados.push(vista.ponto(x + ox, y + oy));
                }
            }
        }
        self.desenhar_janela_quadrada(vista, i, r, ox, oy);
        let borda = self.cor_da_borda(app);
        let miolo = m.dentro(1);
        let mut k = 0;
        for &(qx, qy) in &quinas {
            for y in qy..qy + raio {
                for x in qx..qx + raio {
                    let salvo = guardados[k];
                    k += 1;
                    let dentro = cobertura(miolo, raio - 1, x, y);
                    if dentro == 16 {
                        continue;
                    }
                    let fora = cobertura(m, raio, x, y);
                    let atual = vista.ponto(x + ox, y + oy);
                    let cor = misturar(salvo, borda, fora * 255 / 16);
                    vista.pintar(x + ox, y + oy, misturar(cor, atual, dentro * 255 / 16));
                }
            }
        }
    }

    fn cor_da_borda(&self, app: &App) -> u32 {
        let t = tema::atual();
        self.nativa(if self.foco == Some(app.id) {
            t.borda_foco
        } else {
            t.borda
        })
    }

    /// O raio dos cantos da janela: nenhum no celular, numa janela sem
    /// moldura ou maximizada no modo clássico.
    fn raio_da_janela(&self, app: &App) -> i32 {
        if self.movel.is_some()
            || app.sem_moldura
            || self.maximizadas.iter().any(|&(j, _)| j == app.id)
        {
            return 0;
        }
        px(RAIO_JANELA)
    }

    /// A janela que não vai direto para a tela: a solta que a pessoa
    /// arrasta (translúcida), ou a que ainda balança depois (opaca).
    fn janela_especial(&self) -> Option<(u32, u32)> {
        if let Toque::Arraste(Arraste::Livre {
            id, comecou: true, ..
        }) = self.toque
        {
            return Some((id, OPACIDADE_ARRASTADA));
        }
        self.balanco.as_ref().map(|b| (b.id, 255))
    }

    /// Até onde a janela especial pode ir na tela, com o balanço.
    fn extensao_especial(&self) -> Option<Retangulo> {
        let (id, _) = self.janela_especial()?;
        let m = self.app(id)?.moldura();
        let (lx, ly) = match &self.balanco {
            Some(b) if b.id == id => (b.p.0.abs() as i32, b.p.1.abs() as i32),
            _ => (0, 0),
        };
        Some(Retangulo::novo(
            m.x - lx - 2,
            m.y - ly - 2,
            m.largura + 2 * lx + 4,
            m.altura + 2 * ly + 4,
        ))
    }

    /// Se o balanço está ligado (não com o "Reduzir movimento", nem com os
    /// quadros atrasando, nem no celular).
    fn com_balanco(&self) -> bool {
        !self.reduzir_movimento
            && !self.nivel_minimo
            && !self.balanco_lento
            && self.relogio.is_some()
            && self.movel.is_none()
    }

    /// O relógio de quadros bate por mais um tempo (sem encher a fila dele).
    fn pedir_batidas(&mut self) {
        let agora = libupaon::tempo();
        if agora + 100 < self.batidas_ate {
            return;
        }
        if let Some((relogio, _)) = &self.relogio {
            let _ = relogio.escrever(&[1]);
            self.batidas_ate = agora.max(self.batidas_ate) + DURACAO_ANIMACAO + 32;
        }
    }

    /// A janela solta `id` andou de `velha` para `area` com o arraste: fica
    /// translúcida, e a parte de baixo fica um pouco para trás, como uma
    /// gelatina.
    fn arrastar_solta(
        &mut self,
        id: u32,
        velha: Retangulo,
        area: Retangulo,
        comecou: bool,
        dx: i32,
        dy: i32,
    ) {
        let antes = self.extensao_especial();
        if !comecou {
            if let Some(app) = self.app(id) {
                eimprimirln!(
                    "vitral: {} arrastada: translúcida, {}",
                    app.programa,
                    if self.com_balanco() {
                        "com balanço"
                    } else {
                        "sem balanço"
                    }
                );
            }
            self.toque = Toque::Arraste(Arraste::Livre {
                id,
                dx,
                dy,
                comecou: true,
            });
        }
        let mut outro = None;
        if self.com_balanco() {
            if self.balanco.as_ref().is_some_and(|b| b.id != id) {
                // A janela que ainda balançava para de uma vez.
                let velho = self.balanco.take().map(|b| b.id);
                outro = velho.and_then(|j| self.app(j)).map(|a| a.moldura());
                let antigo = antes;
                outro = match (outro, antigo) {
                    (Some(a), Some(b)) => Some(juntar(a, b)),
                    (a, b) => a.or(b),
                };
            }
            let maximo = px(BALANCO_MAXIMO as i32) as f32;
            let b = self.balanco.get_or_insert(Balanco {
                id,
                p: (0.0, 0.0),
                v: (0.0, 0.0),
            });
            b.p.0 = (b.p.0 - (area.x - velha.x) as f32 * 0.35).clamp(-maximo, maximo);
            b.p.1 = (b.p.1 - (area.y - velha.y) as f32 * 0.35).clamp(-maximo, maximo);
            self.pedir_batidas();
        }
        let Some(app) = self.app_mut(id) else { return };
        let m_velha = app.moldura();
        app.area = area;
        let depois = self.extensao_especial().unwrap_or(m_velha);
        let mut r = juntar(antes.unwrap_or(m_velha), juntar(m_velha, depois));
        if let Some(o) = outro {
            r = juntar(r, o);
        }
        self.recompor(r);
    }

    /// Um quadro da mola do balanço: a borda de baixo volta para o lugar,
    /// passa um pouco e volta de novo, cada vez menos.
    fn passo_do_balanco(&mut self) {
        let antes = self.extensao_especial();
        let arrastando = matches!(self.toque, Toque::Arraste(Arraste::Livre { .. }));
        let Some(b) = self.balanco.as_mut() else {
            return;
        };
        for (p, v) in [(&mut b.p.0, &mut b.v.0), (&mut b.p.1, &mut b.v.1)] {
            *v = (*v - *p * 0.22) * 0.72;
            *p += *v;
        }
        let parado =
            b.p.0.abs() < 0.5 && b.p.1.abs() < 0.5 && b.v.0.abs() < 0.5 && b.v.1.abs() < 0.5;
        if parado {
            b.p = (0.0, 0.0);
            b.v = (0.0, 0.0);
            if !arrastando {
                self.balanco = None;
                eimprimirln!("vitral: balanço terminou");
            }
        } else {
            self.pedir_batidas();
        }
        let Some(antes) = antes else {
            return;
        };
        let comeco = libupaon::tempo();
        let depois = self.extensao_especial().unwrap_or(antes);
        self.recompor(juntar(antes, depois));
        if self.balanco.is_some() && libupaon::tempo() - comeco > QUADRO_LENTO {
            eimprimirln!("vitral: balanço desligado (os quadros atrasaram)");
            self.balanco_lento = true;
            self.balanco = None;
            self.recompor(juntar(antes, depois));
        }
    }

    /// A janela especial: desenhada numa camada à parte e levada à tela com
    /// a opacidade, os cantos arredondados e o balanço (cada linha da
    /// janela anda um pouco, mais embaixo do que em cima).
    fn desenhar_solta(
        &self,
        vista: &mut Superficie,
        i: usize,
        ox: i32,
        oy: i32,
        opacidade: u32,
        camada: &mut Vec<u32>,
    ) {
        let app = &self.apps[i];
        let m = app.moldura();
        let (w, h) = (m.largura, m.altura);
        if w <= 0 || h <= 0 {
            return;
        }
        camada.clear();
        camada.resize((w * h) as usize, 0);
        // SEGURANÇA: a camada tem w x h pontos, com o passo w.
        let mut sup = unsafe { Superficie::nova(camada.as_mut_ptr(), w, h, w) };
        self.desenhar_janela_quadrada(&mut sup, i, m, -m.x, -m.y);
        let (lx, ly) = match &self.balanco {
            Some(b) if b.id == app.id => b.p,
            _ => (0.0, 0.0),
        };
        let borda = self.cor_da_borda(app);
        let raio = self.raio_da_janela(app);
        let local = Retangulo::novo(0, 0, w, h);
        let miolo = local.dentro(1);
        let mut anterior: Option<i32> = None;
        for sy in 0..h {
            let f = sy as f32 / h as f32;
            let f2 = f * f;
            let deslocamento = (lx * f2) as i32;
            let destino = m.y + sy + (ly * f2) as i32;
            let comeco = anterior.map_or(destino, |a| a + 1);
            if destino < comeco {
                continue;
            }
            anterior = Some(destino);
            for d in comeco..=destino {
                for sx in 0..w {
                    let mut cor = camada[(sy * w + sx) as usize];
                    let (fora, dentro) = if raio > 0 {
                        (
                            cobertura(local, raio, sx, sy),
                            cobertura(miolo, raio - 1, sx, sy),
                        )
                    } else {
                        (16, 16)
                    };
                    if fora == 0 {
                        continue;
                    }
                    if dentro < 16 {
                        cor = misturar(borda, cor, dentro * 255 / 16);
                    }
                    vista.misturar(
                        m.x + sx + deslocamento + ox,
                        d + oy,
                        cor,
                        opacidade * fora / 16,
                    );
                }
            }
        }
    }

    fn desenhar_janela_quadrada(
        &self,
        vista: &mut Superficie,
        i: usize,
        r: Retangulo,
        ox: i32,
        oy: i32,
    ) {
        let t = tema::atual();
        let app = &self.apps[i];
        let foco = self.foco == Some(app.id);
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let borda = self.nativa(if foco { t.borda_foco } else { t.borda });
        vista.preencher(desloca(app.moldura()), borda);
        let titulo = app.titulo();
        let fundo_titulo = self.nativa(if foco { t.titulo_foco } else { t.titulo });
        vista.preencher(desloca(titulo), fundo_titulo);
        if foco {
            // O foco nunca depende só da cor de fundo: um traço na cor da
            // ilha em cima da barra de título.
            let traco = Retangulo::novo(titulo.x, titulo.y, titulo.largura, px(3));
            vista.preencher(
                desloca(traco),
                self.nativa(self.cor_da_ilha(self.trilho.ilha())),
            );
        }
        if cruzar(titulo, r).is_some() {
            let letra = self.nativa(if foco { t.texto } else { t.texto_suave });
            let nome = cortar(&app.nome, titulo.largura - 3 * px(ALTURA_TITULO) - px(20));
            vista.texto(
                &nome,
                titulo.x + px(10) + ox,
                titulo.y + px(7) + oy,
                2,
                letra,
            );
            // Os botões (Etapa 15b): traços finos, com as pontas
            // arredondadas e as bordas suavizadas.
            let [minimizar, maximizar, fechar] = app.botoes();
            let traco = px(3) as f32 / 2.0;
            let meio = px(5) as f32;
            let (cx, cy) = minimizar.centro();
            let (cx, cy) = ((cx + ox) as f32, (cy + oy) as f32);
            linha_suave(vista, (cx - meio, cy), (cx + meio, cy), traco, letra);
            let (cx, cy) = maximizar.centro();
            anel_suave(
                vista,
                ((cx + ox) as f32, (cy + oy) as f32),
                meio,
                px(3) as f32,
                traco,
                letra,
            );
            if foco {
                let pilula = fechar.dentro(px(4));
                vista.arredondado(desloca(pilula), px(6), self.nativa(t.perigo_fundo), false);
            }
            let (cx, cy) = fechar.centro();
            let (cx, cy) = ((cx + ox) as f32, (cy + oy) as f32);
            let d = px(9) as f32 / 2.0;
            linha_suave(vista, (cx - d, cy - d), (cx + d, cy + d), traco, letra);
            linha_suave(vista, (cx - d, cy + d), (cx + d, cy - d), traco, letra);
        }
        // A área do app.
        let Some(dentro) = cruzar(app.area, r) else {
            return;
        };
        if app.sem_desenho || app.pontos.is_null() {
            vista.preencher(desloca(dentro), self.nativa(t.superficie));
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
        self.desenhar_aviso(vista, i, ox, oy);
    }

    /// A caixa do aviso (ou da pergunta de permissão) de uma janela: o
    /// lugar dela, os botões (o último é o principal: OK, ou Permitir) e
    /// as linhas do texto, já quebradas.
    fn caixa_do_aviso(&self, app: &App) -> Option<(Retangulo, Vec<Botao>, Vec<String>)> {
        let texto = match (app.pergunta, &app.aviso) {
            (Some(p), _) => format!(
                "{} ({}) quer {}. Permitir?",
                app.nome,
                app.programa,
                p.pedido()
            ),
            (None, Some(texto)) => texto.clone(),
            (None, None) => return None,
        };
        let a = app.area;
        let menor = if app.pergunta.is_some() {
            px(340)
        } else {
            px(160)
        };
        let largura = (a.largura - px(32)).clamp(menor.min(a.largura), px(440).max(menor));
        let por_linha = ((largura - px(32)) / px(16)).max(8) as usize;
        let mut linhas: Vec<String> = Vec::new();
        let mut linha = String::new();
        for palavra in texto.split_whitespace() {
            if !linha.is_empty() && linha.chars().count() + 1 + palavra.chars().count() > por_linha
            {
                linhas.push(core::mem::take(&mut linha));
            }
            if !linha.is_empty() {
                linha.push(' ');
            }
            linha.push_str(palavra);
        }
        if !linha.is_empty() {
            linhas.push(linha);
        }
        linhas.truncate(((a.altura - px(100)) / px(22)).max(1) as usize);
        let altura = px(24) + linhas.len() as i32 * px(22) + px(16) + px(40) + px(16);
        let caixa = Retangulo::novo(
            a.x + (a.largura - largura) / 2,
            a.y + ((a.altura - altura) / 2).max(4),
            largura,
            altura,
        );
        let y = caixa.y + caixa.altura - px(16) - px(40);
        let direita = caixa.x + caixa.largura - px(16);
        let botoes = if app.pergunta.is_some() {
            let l = px(146);
            alloc::vec![
                Botao::Nao(Retangulo::novo(direita - 2 * l - px(8), y, l, px(40))),
                Botao::Sim(Retangulo::novo(direita - l, y, l, px(40))),
            ]
        } else {
            alloc::vec![Botao::Sim(Retangulo::novo(
                direita - px(96),
                y,
                px(96),
                px(40)
            ))]
        };
        Some((caixa, botoes, linhas))
    }

    fn desenhar_aviso(&self, vista: &mut Superficie, i: usize, ox: i32, oy: i32) {
        let t = tema::atual();
        let app = &self.apps[i];
        let Some((caixa, botoes, linhas)) = self.caixa_do_aviso(app) else {
            return;
        };
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        vista.arredondado(
            desloca(caixa),
            px(10),
            self.nativa(self.cor_da_ilha(self.trilho.ilha())),
            false,
        );
        vista.arredondado(
            desloca(caixa.dentro(px(2))),
            px(8),
            self.nativa(t.elevada),
            false,
        );
        for (n, linha) in linhas.iter().enumerate() {
            vista.texto(
                linha,
                caixa.x + px(16) + ox,
                caixa.y + px(24) + n as i32 * px(22) + oy,
                2,
                self.nativa(t.texto),
            );
        }
        for botao in botoes {
            let q = botao.lugar();
            let (fundo, frente) = match (botao, app.pergunta.is_some()) {
                (Botao::Sim(_), true) => (t.destaque, t.sobre_destaque),
                (Botao::Sim(_), false) => (t.controle_forte, t.texto),
                (Botao::Nao(_), _) => (t.controle, t.texto),
            };
            let rotulo = match (botao, app.pergunta.is_some()) {
                (Botao::Sim(_), true) => "Permitir",
                (Botao::Sim(_), false) => "OK",
                (Botao::Nao(_), _) => "Não permitir",
            };
            vista.arredondado(desloca(q), px(6), self.nativa(fundo), false);
            let x = q.x + (q.largura - largura_texto(rotulo, 2)) / 2;
            vista.texto(rotulo, x + ox, q.y + px(12) + oy, 2, self.nativa(frente));
        }
    }

    /// Um toque em (x, y) com o aviso ou a pergunta aberta: só os botões
    /// respondem.
    fn tocar_aviso(&mut self, id: u32, x: i32, y: i32) {
        let Some(app) = self.app(id) else { return };
        let Some((_, botoes, _)) = self.caixa_do_aviso(app) else {
            return;
        };
        let pergunta = app.pergunta.is_some();
        match botoes.into_iter().find(|b| b.lugar().contem(x, y)) {
            Some(Botao::Sim(_)) if pergunta => self.responder_pergunta(id, true),
            Some(Botao::Nao(_)) => self.responder_pergunta(id, false),
            Some(Botao::Sim(_)) => self.fechar_aviso(id),
            None => {}
        }
    }

    // ---- A loja (Etapa 15) ----

    /// O app Loja pediu para instalar ou remover um app: o `vitral` roda o
    /// `upa` como a raiz, sem perguntar (o toque na Loja é a escolha da
    /// pessoa), e avisa a Loja quando terminar.
    fn pedir_loja(&mut self, id: u32, texto: &str) {
        let partes: Vec<&str> = texto.split_whitespace().collect();
        let nome_valido = |n: &str| {
            !n.is_empty()
                && n.len() <= 64
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        let (acao, app) = match partes[..] {
            [acao @ ("instalar" | "remover"), app] if nome_valido(app) => (acao, app),
            _ => {
                self.loja_feita(id, false);
                return;
            }
        };
        if self.loja.is_some() {
            // Um pedido de cada vez.
            self.loja_feita(id, false);
            return;
        }
        // O ajudante roda o upa e avisa pelo canal do vitral quando acabar.
        match processo::criar(
            &format!("{PASTA_PROGRAMAS}/vitral"),
            &["vitral", "--loja", acao, app],
            [HERDAR, self.saida.descritor() as i64, HERDAR],
        ) {
            Ok(pid) => {
                eimprimirln!("vitral: loja: {acao} {app}");
                self.loja = Some((pid, id, format!("{acao} {app}")));
            }
            Err(e) => {
                eimprimirln!("vitral: loja: não consegui rodar o upa: {e}");
                self.loja_feita(id, false);
            }
        }
    }

    /// O ajudante avisou que o `upa` da loja terminou. Com sucesso, o
    /// Início e a tela inicial do celular ganham (ou perdem) o app.
    fn terminar_loja(&mut self, sucesso: bool) {
        let Some((pid, id, pedido)) = self.loja.take() else {
            return;
        };
        let _ = processo::esperar(pid, false);
        eimprimirln!(
            "vitral: loja: {pedido} {}",
            if sucesso { "terminou" } else { "falhou" }
        );
        if sucesso {
            // O ícone "Instalar o Upaon" da imagem de teste não vem do
            // catálogo: continua.
            let instalador = self
                .catalogo
                .iter()
                .find(|e| e.programa == "instalador")
                .cloned();
            self.catalogo = catalogo::ler();
            self.catalogo.extend(instalador);
            // A geração nova pode ter tirado (ou devolvido) permissões por
            // uma falha conhecida numa biblioteca: vale já nos apps abertos.
            let mut abertos: Vec<String> = self.apps.iter().map(|a| a.programa.clone()).collect();
            abertos.sort_unstable();
            abertos.dedup();
            for programa in abertos {
                self.aplicar_permissoes(&programa);
            }
            if self.movel.as_ref().is_some_and(|m| m.app.is_none()) {
                self.anunciar_inicio();
            }
            self.recompor(self.tela_toda());
        }
        self.loja_feita(id, sucesso);
    }

    fn loja_feita(&self, id: u32, sucesso: bool) {
        if let Some(app) = self.app(id) {
            let _ = Mensagem::LojaFeito { id, sucesso }.enviar(app.eventos.descritor());
        }
    }

    // ---- Permissões (Etapa 15) ----

    /// O app `id` pediu uma permissão: se ela não está no manifesto dele, a
    /// resposta é não; se a pessoa já respondeu, vale a resposta; senão, a
    /// pergunta aparece presa à janela.
    fn pedir_permissao(&mut self, id: u32, codigo: u8) {
        let Some(app) = self.app(id) else { return };
        let Some(permissao) = Permissao::de_codigo(codigo) else {
            return;
        };
        let programa = app.programa.clone();
        let no_manifesto = self
            .catalogo
            .iter()
            .any(|e| e.programa == programa && e.permissoes.contains(&permissao));
        if !no_manifesto {
            eimprimirln!(
                "vitral: {programa} pediu {}, que não está no manifesto dele",
                permissao.nome()
            );
            self.enviar_permissao(id, permissao, false);
            return;
        }
        // Uma falha conhecida numa biblioteca do app tirou a permissão até
        // ele ser atualizado: a resposta é não, sem perguntar.
        if let Some(r) = permissoes::Restricoes::ler()
            .do_app(&programa)
            .filter(|r| r.tira.contains(&permissao))
        {
            eimprimirln!(
                "vitral: {programa} está sem {} por uma falha: {}",
                permissao.nome(),
                r.motivo
            );
            let texto = format!(
                "{} está sem {} até ser atualizado: {}.",
                self.nome_do_app(&programa),
                permissao.titulo().to_lowercase(),
                r.motivo
            );
            self.avisar_de("Segurança", &texto);
            self.enviar_permissao(id, permissao, false);
            return;
        }
        if let Some(sim) = Respostas::ler().resposta(&programa, permissao) {
            self.aplicar_permissoes(&programa);
            self.enviar_permissao(id, permissao, sim);
            return;
        }
        if app.aviso.is_some() || app.pergunta.is_some() {
            // Uma caixa de cada vez: o app pede de novo depois.
            self.enviar_permissao(id, permissao, false);
            return;
        }
        if let Some(app) = self.app_mut(id) {
            app.pergunta = Some(permissao);
        }
        self.focar(id);
        let Some(app) = self.app(id) else { return };
        if let Some((_, botoes, _)) = self.caixa_do_aviso(app) {
            let mut texto = format!("vitral: pergunta de {programa}: {};", permissao.nome());
            for b in botoes {
                let (x, y) = b.lugar().centro();
                let nome = match b {
                    Botao::Sim(_) => "permitir",
                    Botao::Nao(_) => "nao",
                };
                texto += &format!(" {nome}={x},{y}");
            }
            eimprimirln!("{texto}");
        }
        let m = app.moldura();
        self.recompor(m);
    }

    /// O nome do app para a pessoa (do catálogo), ou o do programa.
    fn nome_do_app(&self, programa: &str) -> String {
        self.catalogo
            .iter()
            .find(|e| e.programa == programa)
            .map_or_else(|| programa.into(), |e| e.nome.clone())
    }

    /// A pessoa respondeu à pergunta do app `id`: guarda, dá o acesso pelo
    /// núcleo e conta ao app.
    fn responder_pergunta(&mut self, id: u32, sim: bool) {
        let Some(app) = self.app_mut(id) else { return };
        let Some(permissao) = app.pergunta.take() else {
            return;
        };
        let programa = app.programa.clone();
        let m = app.moldura();
        self.recompor(m);
        self.guardar_permissao(&programa, permissao, sim);
        self.enviar_permissao(id, permissao, sim);
    }

    /// Guarda a resposta em `/config/permissoes.toml` e ajusta os acessos
    /// das janelas abertas do app.
    fn guardar_permissao(&mut self, programa: &str, permissao: Permissao, sim: bool) {
        let mut respostas = Respostas::ler();
        respostas.mudar(programa, permissao, sim);
        let texto = respostas.texto();
        let resultado = Arquivo::criar(permissoes::ARQUIVO)
            .and_then(|a| a.escrever(texto.as_bytes()))
            .and_then(|_| libupaon::arquivos::mudar_permissoes(permissoes::ARQUIVO, 0o644));
        if let Err(e) = resultado {
            eimprimirln!("vitral: não consegui guardar as permissões: {e}");
        }
        eimprimirln!(
            "vitral: {programa} {} usar {}",
            if sim { "pode" } else { "não pode" },
            permissao.nome()
        );
        self.aplicar_permissoes(programa);
    }

    /// Dá às janelas abertas do app `programa` os acessos que a pessoa deu.
    fn aplicar_permissoes(&self, programa: &str) {
        let pedidas = self
            .catalogo
            .iter()
            .find(|e| e.programa == programa)
            .map(|e| e.permissoes.clone())
            .unwrap_or_default();
        let acessos = permissoes::acessos_do_app(programa, &pedidas);
        for app in self.apps.iter().filter(|a| a.programa == programa) {
            if let Err(e) = processo::dar_acessos(app.pid, acessos) {
                eimprimirln!("vitral: não consegui mudar os acessos de {programa}: {e}");
            }
        }
    }

    fn enviar_permissao(&self, id: u32, permissao: Permissao, dada: bool) {
        if let Some(app) = self.app(id) {
            let _ = Mensagem::Permissao {
                id,
                permissao: permissao.codigo(),
                dada,
            }
            .enviar(app.eventos.descritor());
        }
    }

    /// Fecha o aviso da janela e avisa o app.
    fn fechar_aviso(&mut self, id: u32) {
        let Some(app) = self.app_mut(id) else { return };
        if app.aviso.take().is_none() {
            return;
        }
        let _ = Mensagem::AvisoFechado { id }.enviar(app.eventos.descritor());
        eimprimirln!("vitral: aviso de {} fechado", app.programa);
        let m = app.moldura();
        self.recompor(m);
    }

    /// O contorno da janela enquanto ela muda de tamanho.
    fn desenhar_contorno(&self, vista: &mut Superficie, q: Retangulo, ox: i32, oy: i32) {
        let cor = self.nativa(tema::atual().destaque);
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

    /// O ícone "Instalar o Upaon": um disco com a seta para dentro.
    fn desenhar_icone_instalar(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let t = tema::atual();
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let q = icone_instalar();
        vista.arredondado_translucido(
            desloca(q),
            px(14),
            self.nativa(t.elevada),
            t.flutuante_opacidade,
        );
        // O disco.
        let disco = Retangulo::novo(q.x + q.largura / 2 - px(28), q.y + px(18), px(56), px(40));
        vista.arredondado(desloca(disco), px(8), self.nativa(t.controle_forte), false);
        let luz = Retangulo::novo(
            disco.x + disco.largura - px(14),
            disco.y + disco.altura - px(10),
            px(6),
            px(4),
        );
        vista.preencher(desloca(luz), self.nativa(t.marca));
        // A seta.
        let haste = Retangulo::novo(disco.x + px(25), disco.y + px(6), px(6), px(16));
        vista.preencher(desloca(haste), self.nativa(t.destaque));
        for i in 0..px(8) {
            let linha = Retangulo::novo(
                disco.x + px(20) + i / 2,
                disco.y + px(22) + i / 2,
                px(16) - i,
                1,
            );
            vista.preencher(desloca(linha), self.nativa(t.destaque));
        }
        let branco = self.nativa(t.texto);
        for (i, linha) in ["Instalar", "o Upaon"].iter().enumerate() {
            let x = q.x + (q.largura - largura_texto(linha, 2)) / 2;
            vista.texto(
                linha,
                x + ox,
                q.y + px(70) + i as i32 * px(20) + oy,
                2,
                branco,
            );
        }
    }

    fn desenhar_barra(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let t = tema::atual();
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let barra = self.barra();
        if self.dock() {
            self.desenhar_dock(vista, ox, oy);
            self.desenhar_relogio(vista, ox, oy);
            return;
        }
        vista.preencher_translucido(desloca(barra), self.nativa(t.barra), t.barra_opacidade);
        let linha = Retangulo::novo(0, barra.y, self.largura, 1);
        vista.preencher(desloca(linha), self.nativa(t.borda));
        // Início: a marca.
        let inicio = self.botao_inicio();
        let fundo_inicio = if self.menu {
            t.controle_forte
        } else {
            t.controle
        };
        vista.arredondado(desloca(inicio), px(6), self.nativa(fundo_inicio), false);
        let branco = self.nativa(t.texto);
        vista.texto(
            "Upaon",
            inicio.x + px(12) + ox,
            inicio.y + px(8) + oy,
            2,
            branco,
        );
        let fim = inicio.x + px(12) + largura_texto("Upaon", 2);
        let ponto = Retangulo::novo(fim + px(3), inicio.y + px(8) + px(10), px(4), px(4));
        vista.preencher(desloca(ponto), self.nativa(t.marca));
        // As ilhas: o número de cada uma, a de agora na cor dela, e o "+".
        for (i, botao) in self.botoes_das_ilhas() {
            let (texto, fundo, letra) = match self.trilho.ilhas.get(i) {
                Some(ilha) if i == self.trilho.atual => {
                    (format!("{}", i + 1), self.cor_da_ilha(ilha), 0xffffff)
                }
                Some(_) => (format!("{}", i + 1), t.controle, t.texto),
                None => (String::from("+"), t.controle, t.texto_suave),
            };
            vista.arredondado(desloca(botao), px(6), self.nativa(fundo), false);
            let x = botao.x + (botao.largura - largura_texto(&texto, 2)) / 2;
            vista.texto(&texto, x + ox, botao.y + px(8) + oy, 2, self.nativa(letra));
        }
        // As janelas.
        for (id, botao) in self.botoes_da_barra() {
            let Some(app) = self.app(id) else { continue };
            if botao.largura < 24 {
                continue;
            }
            let foco = self.foco == Some(id) && !app.minimizada;
            let fundo = if foco { t.controle_forte } else { t.controle };
            vista.arredondado(desloca(botao), px(6), self.nativa(fundo), false);
            if foco {
                let traco = Retangulo::novo(
                    botao.x + px(8),
                    botao.y + botao.altura - px(3),
                    botao.largura - px(16),
                    px(2),
                );
                vista.preencher(desloca(traco), self.nativa(t.destaque));
            }
            let nome = cortar(&app.nome, botao.largura - px(16));
            let letra = self.nativa(if app.minimizada {
                t.texto_apagado
            } else {
                t.texto
            });
            vista.texto(&nome, botao.x + px(8) + ox, botao.y + px(8) + oy, 2, letra);
        }
        self.desenhar_relogio(vista, ox, oy);
    }

    /// O relógio, no canto direito da barra (e o aviso do modo de teste).
    fn desenhar_relogio(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let t = tema::atual();
        let barra = self.barra();
        let segundos = libupaon::relogio().unwrap_or(0) as i64;
        let relogio = match self.fuso {
            Some(minutos) => {
                let (_, _, _, hora, minuto, _) =
                    libupaon::data((segundos + minutos * 60).max(0) as u64);
                format!("{hora:02}:{minuto:02}")
            }
            None => {
                let (_, _, _, hora, minuto, _) = libupaon::data(segundos.max(0) as u64);
                format!("{hora:02}:{minuto:02} UTC")
            }
        };
        let x = self.largura - px(12) - largura_texto(&relogio, 2);
        vista.texto(
            &relogio,
            x + ox,
            barra.y + px(12) + oy,
            2,
            self.nativa(t.texto_suave),
        );
        // No modo de teste, um aviso ao lado do relógio.
        if self.modo_imagem == Some(ModoImagem::Teste) {
            let aviso = "Modo de teste";
            let xa = x - px(24) - largura_texto(aviso, 2);
            vista.texto(
                aviso,
                xa + ox,
                barra.y + px(12) + oy,
                2,
                self.nativa(t.marca),
            );
        }
    }

    /// Um painel flutuante (menu, busca, notificação): a superfície elevada
    /// um pouco translúcida, com a borda fina por cima.
    fn painel_flutuante(&self, vista: &mut Superficie, q: Retangulo, raio: i32) {
        let t = tema::atual();
        // No claro, uma sombra suave embaixo; no escuro, a elevação já
        // aparece pela cor mais clara.
        if !t.escuro {
            for i in 1..=8 {
                let sombra = Retangulo::novo(
                    q.x - i,
                    q.y - i + 4 + i / 2,
                    q.largura + 2 * i,
                    q.altura + 2 * i,
                );
                vista.arredondado_translucido(sombra, raio + i, self.nativa(0x1a1d22), 4);
            }
        }
        vista.arredondado_translucido(
            q.dentro(1),
            raio - 1,
            self.nativa(t.elevada),
            t.flutuante_opacidade,
        );
        vista.contorno_arredondado(q, raio, self.nativa(t.borda));
    }

    fn desenhar_menu(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let t = tema::atual();
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let menu = self.retangulo_menu();
        self.painel_flutuante(vista, desloca(menu), px(12));
        let itens = self.itens_menu();
        let primeiro_do_sistema = self.catalogo.len();
        for (i, (nome, q)) in itens.iter().enumerate() {
            if i == self.item_menu {
                vista.arredondado(desloca(*q), px(6), self.nativa(t.controle_forte), false);
            }
            if i == primeiro_do_sistema {
                let linha = Retangulo::novo(q.x + px(8), q.y - 1, q.largura - px(16), 1);
                vista.preencher(desloca(linha), self.nativa(t.borda));
            }
            let sistema = i >= primeiro_do_sistema;
            let letra = self.nativa(if sistema { t.texto_suave } else { t.texto });
            vista.texto(nome, q.x + px(12) + ox, q.y + px(10) + oy, 2, letra);
        }
    }

    // ---- As notificações e a área de transferência ----

    /// Onde cada notificação na tela fica: as mais novas em cima.
    fn lugares_das_notificacoes(&self) -> Vec<(usize, Retangulo)> {
        let x = self.largura - px(LARGURA_NOTIFICACAO) - px(16);
        self.notificacoes
            .iter()
            .enumerate()
            .rev()
            .take(NOTIFICACOES_NA_TELA)
            .enumerate()
            .map(|(k, (i, _))| {
                let y = px(16) + k as i32 * (px(ALTURA_NOTIFICACAO) + px(8));
                (
                    i,
                    Retangulo::novo(x, y, px(LARGURA_NOTIFICACAO), px(ALTURA_NOTIFICACAO)),
                )
            })
            .collect()
    }

    fn area_das_notificacoes(&self) -> Retangulo {
        com_sombra(Retangulo::novo(
            self.largura - px(LARGURA_NOTIFICACAO) - px(16),
            px(16),
            px(LARGURA_NOTIFICACAO),
            NOTIFICACOES_NA_TELA as i32 * (px(ALTURA_NOTIFICACAO) + px(8)),
        ))
    }

    fn desenhar_notificacoes(&self, vista: &mut Superficie, r: Retangulo, ox: i32, oy: i32) {
        let t = tema::atual();
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        for (i, q) in self.lugares_das_notificacoes() {
            if cruzar(com_sombra(q), r).is_none() {
                continue;
            }
            let n = &self.notificacoes[i];
            self.painel_flutuante(vista, desloca(q), px(12));
            let traco = Retangulo::novo(q.x + 1, q.y + px(10), px(3), q.altura - px(20));
            vista.preencher(
                desloca(traco),
                self.nativa(self.cor_da_ilha(self.trilho.ilha())),
            );
            let de = cortar(&n.de, q.largura - px(32));
            vista.texto(
                &de,
                q.x + px(16) + ox,
                q.y + px(10) + oy,
                1,
                self.nativa(t.texto_suave),
            );
            let texto = cortar(&n.texto, q.largura - px(32));
            vista.texto(
                &texto,
                q.x + px(16) + ox,
                q.y + px(30) + oy,
                2,
                self.nativa(t.texto),
            );
        }
    }

    /// Tira as notificações que já deram o tempo.
    fn expirar_notificacoes(&mut self) {
        let agora = libupaon::tempo();
        let antes = self.notificacoes.len();
        self.notificacoes.retain(|n| n.ate > agora);
        if self.notificacoes.len() != antes {
            let r = self.area_das_notificacoes();
            self.recompor(r);
        }
    }

    /// Um pedaço de texto de um app (aviso, notificação ou cópia): junta no
    /// lugar certo e devolve o texto inteiro quando ele acaba.
    fn juntar_texto(
        &mut self,
        id: u32,
        lugar: fn(&mut App) -> &mut Vec<u8>,
        fim: bool,
        tamanho: u8,
        bytes: &[u8],
    ) -> Option<(String, String)> {
        let app = self.app_mut(id)?;
        let chegando = lugar(app);
        if chegando.len() < 4096 {
            chegando.extend_from_slice(&bytes[..(tamanho as usize).min(bytes.len())]);
        }
        if !fim {
            return None;
        }
        let texto = String::from_utf8_lossy(&core::mem::take(chegando)).into_owned();
        Some((app.programa.clone(), texto))
    }

    // ---- Arrastar um texto ----

    /// O texto arrastado, numa caixa logo abaixo e à direita do dedo.
    fn retangulo_do_arrastado(&self) -> Option<Retangulo> {
        let a = self.arrastado.as_ref()?;
        let l = (largura_texto(&a.texto, 2) + px(24)).clamp(px(48), px(320));
        Some(Retangulo::novo(a.x + px(12), a.y + px(12), l, px(36)))
    }

    fn desenhar_arrastado(&self, vista: &mut Superficie, q: Retangulo, ox: i32, oy: i32) {
        let t = tema::atual();
        let Some(a) = &self.arrastado else { return };
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        vista.arredondado(
            desloca(q),
            px(8),
            self.nativa(self.cor_da_ilha(self.trilho.ilha())),
            false,
        );
        vista.arredondado(
            desloca(q.dentro(px(2))),
            px(6),
            self.nativa(t.elevada),
            false,
        );
        let texto = cortar(&a.texto, q.largura - px(24));
        vista.texto(
            &texto,
            q.x + px(12) + ox,
            q.y + px(10) + oy,
            2,
            self.nativa(t.texto),
        );
    }

    /// O dedo andou com um texto: a caixa vai junto, e passar por um botão
    /// de ilha na barra mostra aquela ilha.
    fn mover_arrastado(&mut self, x: i32, y: i32) {
        let antes = self.retangulo_do_arrastado();
        if let Some(a) = &mut self.arrastado {
            a.x = x;
            a.y = y;
        }
        let depois = self.retangulo_do_arrastado();
        let ilha = self
            .botoes_das_ilhas()
            .into_iter()
            .find(|&(n, q)| q.contem(x, y) && n < self.trilho.ilhas.len())
            .map(|(n, _)| n);
        if let Some(n) = ilha
            && n != self.trilho.atual
        {
            self.guardar_foco();
            if self.trilho.ir_para(n) {
                self.depois_de_trocar_ilha();
            }
        }
        for q in [antes, depois].into_iter().flatten() {
            self.recompor(q);
        }
    }

    /// O dedo saiu: o texto vai para a janela que está embaixo dele.
    fn soltar_arrastado(&mut self, x: i32, y: i32) {
        let antes = self.retangulo_do_arrastado();
        let Some(a) = self.arrastado.take() else {
            return;
        };
        if let Some(q) = antes {
            self.recompor(q);
        }
        let alvo = self
            .janela_em(x, y)
            .filter(|&id| id != a.de)
            .and_then(|id| self.app(id))
            .filter(|app| app.area.contem(x, y) && app.aviso.is_none() && app.pergunta.is_none());
        let Some(app) = alvo else {
            eimprimirln!("vitral: arraste de texto cancelado");
            return;
        };
        let (id, destino) = (app.id, app.eventos.descritor());
        eimprimirln!("vitral: solto em {}: {}", app.programa, a.texto);
        let _ = Mensagem::SoltoEm {
            id,
            x: x - app.area.x,
            y: y - app.area.y,
        }
        .enviar(destino);
        for (fim, tamanho, bytes) in libtela::protocolo::pedacos_de_texto(&a.texto) {
            let _ = Mensagem::Soltar {
                id,
                fim,
                tamanho,
                bytes,
            }
            .enviar(destino);
        }
        self.focar(id);
    }

    // ---- A busca ----

    /// Os resultados da busca, na ordem dos grupos e, dentro de cada um, do
    /// que serve melhor.
    fn resultados(&self) -> Vec<Resultado> {
        let Some(b) = &self.busca else {
            return Vec::new();
        };
        let pedido = busca::simplificar(b.texto.trim());
        let mut achados: Vec<(busca::Grupo, u32, String, Acao)> = Vec::new();
        for app in &self.apps {
            let ilha = self
                .trilho
                .ilha_de(app.id)
                .and_then(|i| self.trilho.ilhas.get(i))
                .map_or(String::new(), |ilha| format!(" ({})", ilha.nome));
            let outros = busca::outros_nomes(&app.programa);
            let mut nomes: Vec<&str> = outros.to_vec();
            nomes.push(&app.programa);
            let nota = busca::nota(&pedido, &app.nome, &nomes);
            if nota > 0 {
                achados.push((
                    busca::Grupo::Janelas,
                    nota,
                    format!("{}{ilha}", app.nome),
                    Acao::Focar(app.id),
                ));
            }
        }
        for entrada in &self.catalogo {
            let mut nomes: Vec<&str> = busca::outros_nomes(&entrada.programa).to_vec();
            nomes.push(&entrada.programa);
            let nota = busca::nota(&pedido, &entrada.nome, &nomes);
            if nota > 0 {
                achados.push((
                    busca::Grupo::Apps,
                    nota,
                    entrada.nome.clone(),
                    Acao::Abrir(entrada.programa.clone()),
                ));
            }
        }
        let movimento = if self.reduzir_movimento {
            "Reduzir movimento: desligar"
        } else {
            "Reduzir movimento: ligar"
        };
        let aparencia = if tema::atual().escuro {
            "Tema claro"
        } else {
            "Tema escuro"
        };
        let mut acoes: Vec<&'static str> = alloc::vec!["Nova ilha", movimento, aparencia];
        acoes.extend_from_slice(self.itens_do_sistema());
        for nome in acoes {
            let outros: &[&str] = match nome {
                "Desligar" => &["shutdown", "poweroff", "halt"],
                "Sair" => &["logout", "exit", "sair da sessao"],
                "Nova ilha" => &["area de trabalho", "workspace"],
                n if n.starts_with("Reduzir") => &["animacoes", "acessibilidade", "movimento"],
                n if n.starts_with("Tema") => &[
                    "aparencia",
                    "modo claro",
                    "modo escuro",
                    "modo noturno",
                    "dark mode",
                    "light mode",
                    "cores",
                ],
                _ => &[],
            };
            let nota = busca::nota(&pedido, nome, outros);
            if nota > 0 && !pedido.is_empty() {
                achados.push((busca::Grupo::Acoes, nota, nome.into(), Acao::Sistema(nome)));
            }
        }
        achados.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        achados
            .into_iter()
            .take(RESULTADOS_NA_BUSCA)
            .map(|(grupo, _, nome, acao)| Resultado { grupo, nome, acao })
            .collect()
    }

    /// A caixa da busca: no meio, em cima, com o campo e até 9 resultados.
    fn retangulo_busca(&self) -> Retangulo {
        let altura = px(ALTURA_CAMPO_BUSCA)
            + px(16)
            + RESULTADOS_NA_BUSCA as i32 * px(ALTURA_RESULTADO)
            + 3 * px(ALTURA_GRUPO)
            + px(16);
        let largura = px(LARGURA_BUSCA).min(self.largura - px(40));
        Retangulo::novo((self.largura - largura) / 2, px(80), largura, altura)
    }

    /// As linhas da caixa da busca, com o lugar de cada uma.
    fn linhas_da_busca(&self, resultados: &[Resultado]) -> Vec<LinhaDaBusca> {
        let caixa = self.retangulo_busca();
        let mut y = caixa.y + px(12) + px(ALTURA_CAMPO_BUSCA) + px(8);
        let mut linhas = Vec::new();
        let mut grupo = None;
        for (i, r) in resultados.iter().enumerate() {
            if grupo != Some(r.grupo) {
                grupo = Some(r.grupo);
                let q = Retangulo::novo(
                    caixa.x + px(16),
                    y,
                    caixa.largura - px(32),
                    px(ALTURA_GRUPO),
                );
                linhas.push(LinhaDaBusca::Grupo(r.grupo.nome(), q));
                y += px(ALTURA_GRUPO);
            }
            let q = Retangulo::novo(
                caixa.x + px(12),
                y,
                caixa.largura - px(24),
                px(ALTURA_RESULTADO),
            );
            linhas.push(LinhaDaBusca::Resultado(i, q));
            y += px(ALTURA_RESULTADO);
        }
        linhas
    }

    fn desenhar_busca(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let t = tema::atual();
        let Some(b) = &self.busca else { return };
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let caixa = self.retangulo_busca();
        self.painel_flutuante(vista, desloca(caixa), px(12));
        let campo = Retangulo::novo(
            caixa.x + px(12),
            caixa.y + px(12),
            caixa.largura - px(24),
            px(ALTURA_CAMPO_BUSCA),
        );
        vista.arredondado(desloca(campo), px(6), self.nativa(t.controle), false);
        let (texto, letra) = if b.texto.is_empty() {
            (String::from("Buscar apps, janelas e ações"), t.texto_suave)
        } else {
            (format!("{}_", b.texto), t.texto)
        };
        let texto = cortar(&texto, campo.largura - px(24));
        vista.texto(
            &texto,
            campo.x + px(12) + ox,
            campo.y + px(16) + oy,
            2,
            self.nativa(letra),
        );
        let resultados = self.resultados();
        for linha in self.linhas_da_busca(&resultados) {
            match linha {
                LinhaDaBusca::Grupo(nome, q) => {
                    vista.escrever(
                        nome,
                        q.x + px(4) + ox,
                        q.y + px(7) + oy,
                        12.0,
                        libtela::letras::Estilo::Titulo,
                        self.nativa(t.texto_suave),
                    );
                }
                LinhaDaBusca::Resultado(i, q) => {
                    if i == b.item {
                        // O escolhido: fundo mais claro e um traço, para não
                        // depender só da cor.
                        vista.arredondado(desloca(q), px(6), self.nativa(t.controle_forte), false);
                        let traco = Retangulo::novo(q.x, q.y + px(6), px(3), q.altura - px(12));
                        vista.preencher(
                            desloca(traco),
                            self.nativa(self.cor_da_ilha(self.trilho.ilha())),
                        );
                    }
                    let nome = cortar(&resultados[i].nome, q.largura - px(24));
                    vista.texto(
                        &nome,
                        q.x + px(12) + ox,
                        q.y + px(9) + oy,
                        2,
                        self.nativa(t.texto),
                    );
                }
            }
        }
    }

    fn abrir_busca(&mut self, abrir: bool) {
        if self.busca.is_some() == abrir || (abrir && self.movel.is_some()) {
            return;
        }
        self.abrir_menu(false);
        let r = com_sombra(self.retangulo_busca());
        self.busca = abrir.then(|| Busca {
            texto: String::new(),
            item: 0,
        });
        if abrir {
            eimprimirln!("vitral: busca aberta");
        }
        self.recompor(r);
    }

    /// Faz o que o resultado `i` diz, e fecha a busca.
    fn escolher_na_busca(&mut self, i: usize) {
        let resultados = self.resultados();
        self.abrir_busca(false);
        let Some(r) = resultados.into_iter().nth(i) else {
            return;
        };
        eimprimirln!("vitral: busca: {}", r.nome);
        match r.acao {
            Acao::Focar(id) => self.focar(id),
            Acao::Abrir(programa) => self.abrir_app(&programa),
            Acao::Sistema("Nova ilha") => {
                self.guardar_foco();
                let n = self.trilho.ilhas.len();
                if self.trilho.ir_para(n) {
                    self.depois_de_trocar_ilha();
                }
            }
            Acao::Sistema(nome) if nome.starts_with("Reduzir movimento") => {
                self.mudar_reduzir_movimento(!self.reduzir_movimento);
            }
            Acao::Sistema(nome) if nome.starts_with("Tema") => {
                self.mudar_tema(nome == "Tema escuro");
            }
            Acao::Sistema(nome) => self.acao_do_sistema(nome),
        }
    }

    /// Liga ou desliga o "Reduzir movimento" e guarda a escolha.
    fn mudar_reduzir_movimento(&mut self, ligado: bool) {
        self.reduzir_movimento = ligado;
        self.animacao = None;
        let texto =
            format!("# Acessibilidade da área de trabalho.\nreduzir_movimento = {ligado}\n");
        if let Err(e) = guardar_config(ARQUIVO_ACESSIBILIDADE, &texto) {
            eimprimirln!("vitral: não consegui guardar o reduzir movimento: {e}");
        }
        eimprimirln!(
            "vitral: reduzir movimento {}",
            if ligado { "ligado" } else { "desligado" }
        );
    }

    /// Troca o tema: guarda a escolha, avisa todos os apps e redesenha.
    fn mudar_tema(&mut self, escuro: bool) {
        if !tema::mudar(escuro) {
            return;
        }
        if let Err(e) = guardar_aparencia() {
            eimprimirln!("vitral: não consegui guardar o tema: {e}");
        }
        self.avisar_tema();
        self.anunciar_tema();
        self.recompor(self.tela_toda());
    }

    /// Lê as resoluções da tela e, se a troca vale na hora, põe a que ficou
    /// guardada em `/config/tela.toml`.
    fn ler_modos(&mut self) {
        let (modos, na_hora) = libupaon::tela::modos().unwrap_or_default();
        let lista: Vec<String> = modos.iter().map(|(l, a)| format!("{l}x{a}")).collect();
        eimprimirln!(
            "vitral: resoluções {}; troca {}",
            lista.join(","),
            if na_hora {
                "na hora"
            } else {
                "no próximo boot"
            }
        );
        self.modos = modos;
        self.modos_na_hora = na_hora;
        self.saidas = libupaon::tela::saidas().unwrap_or_default();
        // O celular fica na resolução da tela dele, sem outros monitores.
        if !na_hora || self.saidas.is_empty() || self.movel.is_some() {
            self.ler_monitores();
            return;
        }
        // O que fica ligado: a resolução guardada no principal, e nos
        // outros a escolha guardada ou, sem ela, os monitores que o QEMU
        // diz que existem, no tamanho que eles preferem.
        let principal = ler_resolucao()
            .filter(|m| self.modos.contains(m))
            .unwrap_or((self.largura as u32, self.altura as u32));
        let escolha = ler_outros_monitores();
        let mut tamanhos = vec![Some(principal)];
        for (k, s) in self.saidas.iter().enumerate().skip(1) {
            let guardado = escolha.as_ref().map(|e| e.get(k - 1).copied().flatten());
            tamanhos.push(match guardado {
                Some(t) => t,
                None => (s.detectada != 0 && s.preferida_largura > 0)
                    .then_some((s.preferida_largura, s.preferida_altura)),
            });
        }
        let agora: Vec<Option<(u32, u32)>> = self
            .saidas
            .iter()
            .map(|s| (s.largura > 0).then_some((s.largura, s.altura)))
            .collect();
        if tamanhos != agora {
            self.mudar_monitores(&tamanhos);
        } else {
            self.ler_monitores();
        }
    }

    /// Lê onde cada monitor ligado fica e quantas ilhas aparecem.
    fn ler_monitores(&mut self) {
        self.saidas = libupaon::tela::saidas().unwrap_or_default();
        let mut monitores: Vec<Retangulo> = self
            .saidas
            .iter()
            .filter(|s| s.largura > 0)
            .map(|s| Retangulo::novo(s.x as i32, s.y as i32, s.largura as i32, s.altura as i32))
            .collect();
        if monitores.is_empty() || monitores[0].x != 0 {
            monitores = vec![Retangulo::novo(0, 0, self.total.0, self.total.1)];
        }
        if monitores.len() > 1 {
            self.girada = false;
        }
        if self.girada {
            // A imagem deitada: a largura e a altura trocam.
            self.total = (self.total.1, self.total.0);
            monitores = vec![Retangulo::novo(0, 0, self.total.0, self.total.1)];
        }
        self.largura = monitores[0].largura;
        self.altura = monitores[0].altura;
        self.trilho.usar_monitores(monitores.len() - 1);
        if self.saidas.len() > 1 {
            let lista: Vec<String> = self
                .saidas
                .iter()
                .map(|s| {
                    if s.largura > 0 {
                        format!("{}x{} em {},{}", s.largura, s.altura, s.x, s.y)
                    } else if s.detectada != 0 {
                        "desligado".into()
                    } else {
                        "desligado (sem monitor)".into()
                    }
                })
                .collect();
            eimprimirln!("vitral: monitores: {}", lista.join("; "));
        }
        self.monitores = monitores;
    }

    /// Liga, desliga ou muda os monitores de uma vez (um tamanho por saída
    /// de vídeo) e pega a tela de novo.
    fn mudar_monitores(&mut self, tamanhos: &[Option<(u32, u32)>]) -> bool {
        if let Err(e) = libupaon::tela::arrumar(tamanhos) {
            eimprimirln!("vitral: os monitores não mudaram: {e}");
            self.ler_monitores();
            return false;
        }
        self.retomar_tela();
        true
    }

    /// Pega a tela de novo depois de uma troca (de resolução ou de
    /// monitores) e arruma tudo no tamanho novo.
    fn retomar_tela(&mut self) {
        let info = match libupaon::tela::abrir() {
            Ok(info) => info,
            Err(e) => {
                eimprimirln!("vitral: não consegui pegar a tela de novo: {e}");
                return;
            }
        };
        // SEGURANÇA: o núcleo mapeou a tela nova inteira (passo x altura
        // bytes) só para este processo.
        self.tela = unsafe {
            Superficie::nova(
                info.endereco as *mut u32,
                info.largura as i32,
                info.altura as i32,
                (info.passo / 4) as i32,
            )
        };
        self.info = info;
        self.total = (info.largura as i32, info.altura as i32);
        self.quadro = vec![0u32; (self.total.0 * self.total.1) as usize];
        self.debaixo_da_seta = None;
        if let Some((x, y)) = self.seta {
            self.seta = Some((x.min(self.total.0 - 1), y.min(self.total.1 - 1)));
        }
        self.ler_monitores();
        eimprimirln!("vitral: tela {}x{}", self.largura, self.altura);
        if self.confirmar.is_some() {
            eimprimirln!(
                "vitral: confirmar a resolução {}x{} (volta em 15 s)",
                self.largura,
                self.altura
            );
        }
        self.avisar_tema();
        self.anunciar_tema();
        if self.tela_de_entrada.is_some() {
            self.anunciar_tela_de_entrada();
        } else {
            self.arrumar();
        }
        self.recompor(self.tela_toda());
    }

    /// As Configurações ligaram, desligaram ou mudaram um dos outros
    /// monitores (a saída `saida`, de 1 em diante).
    fn mudar_monitor(&mut self, saida: usize, tamanho: Option<(u32, u32)>) {
        let mut tamanhos: Vec<Option<(u32, u32)>> = self
            .saidas
            .iter()
            .map(|s| (s.largura > 0).then_some((s.largura, s.altura)))
            .collect();
        if saida == 0 || saida >= tamanhos.len() {
            eimprimirln!("vitral: não há a saída de vídeo {}", saida + 1);
            return;
        }
        tamanhos[saida] = tamanho;
        if self.mudar_monitores(&tamanhos) {
            let outros = &tamanhos[1..];
            if let Err(e) = guardar_tela((self.largura as u32, self.altura as u32), Some(outros)) {
                eimprimirln!("vitral: não consegui guardar os monitores: {e}");
            }
            match tamanho {
                Some((l, a)) => eimprimirln!("vitral: monitor {} ligado em {l}x{a}", saida + 1),
                None => eimprimirln!("vitral: monitor {} desligado", saida + 1),
            }
        }
    }

    /// Troca a resolução. Com a troca na hora, pega a tela de novo no
    /// tamanho novo, arruma as janelas e, com `confirmar`, pergunta se fica
    /// (volta sozinha em 15 s). Sem a troca na hora (a tela do firmware),
    /// guarda para o gerenciador de boot usar no próximo boot.
    fn mudar_resolucao(&mut self, largura: u32, altura: u32, confirmar: bool) {
        if self.movel.is_some() {
            eimprimirln!("vitral: o celular fica na resolução da tela dele");
            return;
        }
        if !self.modos.contains(&(largura, altura)) {
            eimprimirln!("vitral: a tela não aceita {largura}x{altura}");
            return;
        }
        if !self.modos_na_hora {
            // Vale no próximo boot, e lá a pessoa confirma: sem resposta em
            // 15 s, o Upaon volta para a de agora e reinicia.
            let agora = (self.largura as u32, self.altura as u32);
            let antes = ler_da_tela("confirmar_antes")
                .and_then(|t| tamanho_de(&t))
                .filter(|_| self.confirmar_no_boot)
                .unwrap_or(agora);
            let antes = (antes != (largura, altura)).then_some(antes);
            match guardar_tela_com((largura, altura), None, antes) {
                Ok(()) => {
                    eimprimirln!("vitral: resolução {largura}x{altura} no próximo boot");
                    self.avisar_sistema(&format!(
                        "A resolução {largura}x{altura} vale depois de reiniciar. No boot, você confirma se fica."
                    ));
                }
                Err(e) => eimprimirln!("vitral: não consegui guardar a resolução: {e}"),
            }
            return;
        }
        let antes = (self.largura as u32, self.altura as u32);
        if (largura, altura) == antes {
            return;
        }
        if let Err(e) = libupaon::tela::mudar(largura, altura) {
            eimprimirln!("vitral: a tela não trocou para {largura}x{altura}: {e}");
            return;
        }
        self.confirmar = confirmar.then(|| (antes, libupaon::tempo() + 15_000));
        self.retomar_tela();
    }

    /// Uma notificação do próprio sistema.
    fn avisar_sistema(&mut self, texto: &str) {
        self.avisar_de("Configurações", texto);
    }

    /// Uma notificação do sistema, com quem avisa.
    fn avisar_de(&mut self, de: &str, texto: &str) {
        self.notificacoes.insert(
            0,
            Notificacao {
                id: 0,
                de: de.into(),
                texto: texto.into(),
                ate: libupaon::tempo() + 2 * DURACAO_NOTIFICACAO,
            },
        );
        let r = self.area_das_notificacoes();
        self.recompor(r);
    }

    /// No boot, a resolução nova que a pessoa escolheu ainda espera
    /// confirmação (`confirmar_antes` em `/config/tela.toml`): a pergunta
    /// aparece, e sem resposta o Upaon volta para a de antes e reinicia.
    /// Vale também onde a troca é na hora (a escolha pode ter vindo de
    /// outra máquina ou de um boot que não confirmou).
    fn confirmar_resolucao_do_boot(&mut self) {
        let Some(antes) = ler_da_tela("confirmar_antes").and_then(|t| tamanho_de(&t)) else {
            return;
        };
        let agora = (self.largura as u32, self.altura as u32);
        if self.movel.is_some() || ler_resolucao() != Some(agora) || antes == agora {
            // O gerenciador de boot não conseguiu a resolução nova (ou é o
            // celular): não há o que confirmar.
            let _ = guardar_tela(ler_resolucao().unwrap_or(agora), None);
            return;
        }
        self.confirmar = Some((antes, libupaon::tempo() + 15_000));
        self.confirmar_no_boot = true;
        eimprimirln!(
            "vitral: confirmar a resolução {}x{} do boot (volta para {}x{} em 15 s)",
            agora.0,
            agora.1,
            antes.0,
            antes.1
        );
        self.recompor(self.tela_toda());
    }

    /// A pessoa ficou com a resolução nova: guarda.
    fn manter_resolucao(&mut self) {
        let Some(_) = self.confirmar.take() else {
            return;
        };
        self.confirmar_no_boot = false;
        let (l, a) = (self.largura as u32, self.altura as u32);
        if let Err(e) = guardar_resolucao(l, a) {
            eimprimirln!("vitral: não consegui guardar a resolução: {e}");
        }
        eimprimirln!("vitral: resolução {l}x{a} mantida");
        self.recompor(self.tela_toda());
    }

    /// Volta para a resolução de antes.
    fn voltar_resolucao(&mut self) {
        let Some(((l, a), _)) = self.confirmar.take() else {
            return;
        };
        if core::mem::take(&mut self.confirmar_no_boot) {
            // A resolução de agora veio do boot: a de antes só volta com
            // outro boot.
            if let Err(e) = guardar_resolucao(l, a) {
                eimprimirln!("vitral: não consegui guardar a resolução: {e}");
                return;
            }
            eimprimirln!("vitral: voltando para {l}x{a}; reiniciando");
            let e = libupaon::reiniciar();
            eimprimirln!("vitral: não consegui reiniciar: {e}");
            return;
        }
        eimprimirln!("vitral: voltando para {l}x{a}");
        self.mudar_resolucao(l, a, false);
    }

    /// Depois de cada mensagem: a pergunta da resolução passou dos 15 s?
    /// Também redesenha a contagem a cada segundo.
    fn conferir_resolucao(&mut self) {
        let Some((_, ate)) = self.confirmar else {
            return;
        };
        let agora = libupaon::tempo();
        if agora >= ate {
            eimprimirln!("vitral: ninguém confirmou a resolução");
            self.voltar_resolucao();
            return;
        }
        let r = com_sombra(self.caixa_da_confirmacao().0);
        self.recompor(r);
    }

    /// A caixa da pergunta, no meio da tela, e os botões Voltar e Manter.
    fn caixa_da_confirmacao(&self) -> (Retangulo, Retangulo, Retangulo) {
        let (l, a) = (px(440), px(150));
        let caixa = Retangulo::novo((self.largura - l) / 2, (self.altura - a) / 2, l, a);
        let (lb, ab) = (px(120), px(40));
        let baixo = caixa.y + caixa.altura - px(20) - ab;
        let manter = Retangulo::novo(caixa.x + caixa.largura - px(20) - lb, baixo, lb, ab);
        let voltar = Retangulo::novo(manter.x - px(12) - lb, baixo, lb, ab);
        (caixa, voltar, manter)
    }

    fn desenhar_confirmacao(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let Some(((l, a), ate)) = self.confirmar else {
            return;
        };
        let t = tema::atual();
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let (caixa, voltar, manter) = self.caixa_da_confirmacao();
        self.painel_flutuante(vista, desloca(caixa), px(12));
        let segundos = ate.saturating_sub(libupaon::tempo()).div_ceil(1000);
        vista.texto(
            "Manter esta resolução?",
            caixa.x + px(20) + ox,
            caixa.y + px(20) + oy,
            2,
            self.nativa(t.texto),
        );
        vista.texto(
            &if self.confirmar_no_boot {
                format!("Volta para {l}x{a} em {segundos} s (reinicia).")
            } else {
                format!("Volta para {l}x{a} em {segundos} s.")
            },
            caixa.x + px(20) + ox,
            caixa.y + px(50) + oy,
            2,
            self.nativa(t.texto_suave),
        );
        vista.arredondado(desloca(voltar), px(6), self.nativa(t.controle), false);
        vista.texto_centrado("Voltar", desloca(voltar), 2, self.nativa(t.texto));
        vista.arredondado(desloca(manter), px(6), self.nativa(t.destaque), false);
        vista.texto_centrado("Manter", desloca(manter), 2, self.nativa(t.sobre_destaque));
    }

    /// O tema, a escala e a resolução de agora, como os apps recebem.
    fn mensagem_do_tema(&self) -> Mensagem {
        Mensagem::Tema {
            escuro: tema::atual().escuro,
            escala: tema::escala() as u16,
            tela: (self.largura as u16, self.altura as u16),
            destaque: tema::destaque() as u8,
        }
    }

    /// Troca a cor de destaque: guarda, avisa os apps e desenha tudo de
    /// novo.
    fn mudar_destaque(&mut self, n: u32) {
        if !tema::mudar_destaque(n) {
            return;
        }
        if let Err(e) = guardar_aparencia() {
            eimprimirln!("vitral: não consegui guardar a cor de destaque: {e}");
        }
        eimprimirln!(
            "vitral: cor de destaque {}",
            tema::DESTAQUES[tema::destaque() as usize].nome
        );
        self.avisar_tema();
        let r = self.tela_toda();
        self.recompor(r);
    }

    /// A cor de uma ilha: a primeira cor das ilhas (a da Ilha 1) segue a cor
    /// de destaque que a pessoa escolheu.
    fn cor_da_ilha(&self, ilha: &trilho::Ilha) -> u32 {
        if ilha.cor == trilho::CORES[0] {
            tema::atual().destaque
        } else {
            ilha.cor
        }
    }

    /// Manda o tema e a escala de agora para todos os apps.
    fn avisar_tema(&self) {
        let mensagem = self.mensagem_do_tema();
        for app in &self.apps {
            let _ = mensagem.enviar(app.eventos.descritor());
        }
    }

    /// Troca a escala da interface: guarda, avisa os apps e arruma as
    /// janelas no tamanho novo (a barra, os títulos e os menus crescem).
    fn mudar_escala(&mut self, porcento: u32) {
        let porcento = tema::ESCALAS
            .iter()
            .copied()
            .min_by_key(|e| e.abs_diff(porcento))
            .unwrap_or(100);
        if !tema::mudar_escala(porcento) {
            return;
        }
        if let Err(e) = guardar_aparencia() {
            eimprimirln!("vitral: não consegui guardar a escala: {e}");
        }
        self.avisar_tema();
        self.anunciar_tema();
        if self.tela_de_entrada.is_none() {
            self.arrumar();
        } else {
            self.anunciar_tela_de_entrada();
        }
        self.recompor(self.tela_toda());
    }

    /// Escreve o tema e as cores principais (para os testes conferirem a
    /// tela): `barra` é a cor de um ponto da barra já misturada com o fundo.
    fn anunciar_tema(&self) {
        let t = tema::atual();
        eimprimirln!(
            "vitral: tema {}; escala={} fundo={:06x} superficie={:06x} destaque={:06x} titulo={:06x} barra={:06x}",
            tema::nome(t.escuro),
            tema::escala(),
            self.cor_do_fundo(self.altura / 3),
            t.superficie,
            t.destaque,
            t.titulo_foco,
            self.cor_da_barra(self.altura - 2),
        );
    }

    /// As teclas com a busca aberta.
    fn tecla_na_busca(&mut self, tecla: Tecla) {
        let Some(b) = &mut self.busca else { return };
        match tecla {
            Tecla::Voltar => {
                self.abrir_busca(false);
                return;
            }
            Tecla::Ok => {
                let i = b.item;
                self.escolher_na_busca(i);
                return;
            }
            Tecla::Apagar => {
                b.texto.pop();
                b.item = 0;
            }
            Tecla::Caractere(c) if b.texto.chars().count() < 40 && !c.is_control() => {
                b.texto.push(c);
                b.item = 0;
            }
            Tecla::Cima => b.item = b.item.saturating_sub(1),
            Tecla::Baixo => b.item += 1,
            _ => return,
        }
        let quantos = self.resultados().len();
        if let Some(b) = &mut self.busca {
            b.item = b.item.min(quantos.saturating_sub(1));
        }
        let r = com_sombra(self.retangulo_busca());
        self.recompor(r);
    }

    // ---- A seta do mouse ----

    /// Põe de volta o que estava debaixo da seta.
    fn esconder_seta(&mut self) {
        let Some(((sx, sy, k), pontos)) = self.debaixo_da_seta.take() else {
            return;
        };
        let mut i = 0;
        for y in sy..sy + SETA_ALTURA * k {
            for x in sx..sx + SETA_LARGURA * k {
                self.tela.pintar(x, y, pontos[i]);
                i += 1;
            }
        }
        self.marcar(Retangulo::novo(sx, sy, SETA_LARGURA * k, SETA_ALTURA * k));
    }

    /// Guarda o que está debaixo da seta e a desenha (com o dobro do
    /// tamanho a partir de 175% de escala).
    fn mostrar_seta(&mut self) {
        let Some((sx, sy)) = self.seta else {
            return;
        };
        if self.girada || self.movel.as_ref().is_some_and(|m| m.suspenso) {
            return;
        }
        let k = if tema::escala() >= 175 { 2 } else { 1 };
        let mut pontos = Vec::with_capacity((SETA_LARGURA * SETA_ALTURA * k * k) as usize);
        for y in sy..sy + SETA_ALTURA * k {
            for x in sx..sx + SETA_LARGURA * k {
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
                let (x, y) = (sx + dx as i32 * k, sy + dy as i32 * k);
                self.tela.preencher(Retangulo::novo(x, y, k, k), cor);
            }
        }
        self.debaixo_da_seta = Some(((sx, sy, k), pontos));
        self.marcar(Retangulo::novo(sx, sy, SETA_LARGURA * k, SETA_ALTURA * k));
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
        let tema_agora = self.mensagem_do_tema();
        let Some(app) = self.app_mut(id) else {
            return Ok(());
        };
        app.trocas += 1;
        let nome = format!("v{meu}j{}t{}", app.id, app.trocas);
        let (largura, altura) = (app.area.largura.max(1), app.area.altura.max(1));
        let bytes = (largura * altura * 4) as usize;
        let pontos = libupaon::tela::compartilhar(&nome, bytes, convidado)? as *mut u32;
        // A memória nova começa com a cor das janelas, não preta: se um
        // desenho velho do app chegar antes do novo, a janela fica lisa.
        // SEGURANÇA: `compartilhar` mapeou `bytes` bytes (largura x altura
        // pontos) só para este processo e o app.
        unsafe {
            core::slice::from_raw_parts_mut(pontos, (largura * altura) as usize)
                .fill(tema::atual().superficie);
        }
        let antiga = core::mem::replace(&mut app.pontos, pontos);
        if !antiga.is_null() {
            let _ = libupaon::tela::desmapear(antiga as *mut u8);
        }
        app.sem_desenho = true;
        let mut campo = [0u8; 16];
        let b = nome.as_bytes();
        campo[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
        // O tema vai antes, para o app já desenhar com ele.
        tema_agora.enviar(app.eventos.descritor())?;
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
        // Um app com falha crítica já explorada numa biblioteca fica
        // bloqueado até ser atualizado (Etapa 15).
        if let Some(r) = permissoes::Restricoes::ler()
            .do_app(programa)
            .filter(|r| r.bloqueado)
        {
            eimprimirln!(
                "vitral: {programa} está bloqueado por uma falha: {}",
                r.motivo
            );
            let nome = self.nome_do_app(programa);
            self.avisar_de(
                "Segurança",
                &format!("{nome} está bloqueado até ser atualizado: {}.", r.motivo),
            );
            return;
        }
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
                flutuante: false,
                permissoes: Vec::new(),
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
        // O instalador roda como a raiz, só na imagem de instalação.
        let como_raiz = programa == "instalador" && self.modo_imagem.is_some();
        // Um app de fora (Etapa 15) só usa o que a pessoa deu; o núcleo
        // ignora os acessos nos outros programas, que herdam os do vitral.
        let acessos = permissoes::acessos_do_app(programa, &entrada.permissoes);
        let pid = match &self.sessao {
            Some(_) if como_raiz => processo::criar(&caminho, &[programa], descritores)?,
            Some(s) => processo::criar_como(
                &caminho,
                &[programa],
                descritores,
                s.uid,
                s.gid,
                &s.grupos,
                acessos,
            )?,
            None => processo::criar_como(&caminho, &[programa], descritores, 0, 0, &[], acessos)?,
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
            aviso: None,
            aviso_chegando: Vec::new(),
            pergunta: None,
            permissao_chegando: Vec::new(),
            loja_chegando: Vec::new(),
            notificacao_chegando: Vec::new(),
            copia_chegando: Vec::new(),
            arraste_chegando: Vec::new(),
            sem_desenho: true,
            sem_moldura: self.movel.is_some(),
        });
        eimprimirln!("vitral: abri {programa} (processo {pid})");
        if self.movel.is_some() {
            // No celular, o app novo ocupa a tela.
            self.trilho.inserir(id, tamanho, None);
            self.mostrar_no_movel(Some(id));
            return Ok(());
        }
        let foco = self.foco.filter(|&f| self.app(f).is_some_and(|a| !a.fora));
        if self.classico() && !entrada.flutuante {
            // No modo clássico, uma janela solta, em cascata; volta ao
            // trilho se o modo for desligado.
            self.trilho.flutuar(id, None);
            self.soltas_pelo_classico.push(id);
            let k = self
                .apps
                .iter()
                .filter(|a| self.visivel(a))
                .count()
                .saturating_sub(1);
            let area = self.lugar_em_cascata(entrada.largura, entrada.altura, k);
            if let Some(app) = self.app_mut(id) {
                app.area = area;
            }
            self.dar_memoria(id)?;
            self.anunciar(id, "em");
            self.focar(id);
            self.anunciar_classico();
            return Ok(());
        }
        if entrada.flutuante {
            // Na camada flutuante, no meio da área, presa à janela em foco.
            self.trilho.flutuar(id, foco);
            let area = self.lugar_flutuante(entrada.largura, entrada.altura);
            if let Some(app) = self.app_mut(id) {
                app.area = area;
            }
            self.dar_memoria(id)?;
            self.anunciar(id, "em");
            self.focar(id);
            return Ok(());
        }
        // A coluna nova entra à direita da janela em foco, e o trilho rola
        // até ela, mostrando as de antes que couberem.
        self.trilho.inserir(id, tamanho, foco);
        self.rolar_ate(id, true);
        self.foco = Some(id);
        self.arrumar();
        self.focar(id);
        Ok(())
    }

    // ---- O modo clássico (Etapa 15b) ----

    /// O modo clássico vale (no Desktop; o celular não tem).
    fn classico(&self) -> bool {
        self.movel.is_none() && CLASSICO.load(core::sync::atomic::Ordering::Relaxed)
    }

    /// No modo clássico, os apps abertos numa dock (e não na barra).
    fn dock(&self) -> bool {
        self.classico() && DOCK.load(core::sync::atomic::Ordering::Relaxed)
    }

    /// Um lugar para a janela `k` do modo clássico: como a flutuante, um
    /// pouco mais abaixo e à direita a cada janela, em cascata.
    fn lugar_em_cascata(&self, largura: i32, altura: i32, k: usize) -> Retangulo {
        let trabalho = self.area_de_trabalho();
        let base = self.lugar_flutuante(largura, altura);
        let passo = px(36) * (k % 6) as i32;
        let x = (base.x / 3 + passo)
            .min(trabalho.largura - base.largura - 1)
            .max(1);
        let y = (base.y / 2 + passo)
            .min(trabalho.altura - base.altura - 1)
            .max(px(ALTURA_TITULO) + 1);
        Retangulo::novo(x, y, base.largura, base.altura)
    }

    /// O tamanho que o app pede no catálogo (ou o de agora).
    fn tamanho_pedido(&self, id: u32) -> (i32, i32) {
        let Some(app) = self.app(id) else {
            return (480, 360);
        };
        self.catalogo
            .iter()
            .find(|e| e.programa == app.programa)
            .map_or((app.area.largura, app.area.altura), |e| {
                (e.largura, e.altura)
            })
    }

    /// Liga o modo clássico: as janelas das ilhas fora da tela vêm para a
    /// de agora, e as do trilho viram janelas soltas, em cascata.
    fn entrar_no_classico(&mut self) {
        let atual = self.trilho.atual;
        let de_fora: Vec<u32> = self
            .apps
            .iter()
            .map(|a| a.id)
            .filter(|&id| {
                self.trilho
                    .ilha_de(id)
                    .is_some_and(|i| i != atual && !self.trilho.na_tela(i))
            })
            .collect();
        for id in de_fora {
            self.trilho.levar_para(id, atual);
        }
        self.trilho.atual = atual;
        let no_trilho: Vec<u32> = self
            .apps
            .iter()
            .map(|a| a.id)
            .filter(|&id| self.trilho.ilha_de(id) == Some(atual) && !self.trilho.flutuante(id))
            .collect();
        for (k, id) in no_trilho.into_iter().enumerate() {
            if !self.trilho.soltar(id) {
                continue;
            }
            self.soltas_pelo_classico.push(id);
            let (largura, altura) = self.tamanho_pedido(id);
            let lugar = self.lugar_em_cascata(largura, altura, k);
            if let Some(app) = self.app_mut(id) {
                app.minimizada = false;
                app.area = lugar;
            }
            let _ = self.dar_memoria(id);
            self.anunciar(id, "em");
        }
    }

    /// Desliga o modo clássico: as janelas que ele soltou voltam ao trilho,
    /// cada uma numa coluna do tamanho mais perto do dela.
    fn sair_do_classico(&mut self) {
        let tela = self.largura_do_trilho();
        let soltas = core::mem::take(&mut self.soltas_pelo_classico);
        self.maximizadas.clear();
        // Na ordem das janelas na tela, da de baixo para a de cima.
        let ordem: Vec<u32> = self
            .apps
            .iter()
            .map(|a| a.id)
            .filter(|id| soltas.contains(id))
            .collect();
        for id in ordem {
            if !self.trilho.flutuante(id) {
                continue;
            }
            let largura = self.app(id).map_or(tela / 2, |a| a.area.largura);
            self.trilho
                .prender(id, Tamanho::mais_perto(largura + 2, tela), None);
        }
        if let Some(id) = self.foco {
            self.rolar_ate(id, false);
        }
    }

    /// Troca o modo da área de trabalho (das Configurações, na Aparência):
    /// vale na hora, com as janelas abertas.
    fn mudar_area_de_trabalho(&mut self, classico: bool, dock: bool) {
        if self.movel.is_some() {
            return;
        }
        let antes = self.classico();
        let dock_antes = self.dock();
        CLASSICO.store(classico, core::sync::atomic::Ordering::Relaxed);
        DOCK.store(dock, core::sync::atomic::Ordering::Relaxed);
        if let Err(e) = guardar_aparencia() {
            eimprimirln!("vitral: não consegui guardar a área de trabalho: {e}");
        }
        if classico == antes && (!classico || dock == dock_antes) {
            return;
        }
        if classico && !antes {
            self.entrar_no_classico();
        } else if !classico && antes {
            self.sair_do_classico();
        }
        if classico {
            eimprimirln!(
                "vitral: área de trabalho clássica, com {}",
                if dock { "a dock" } else { "a barra" }
            );
        } else {
            eimprimirln!("vitral: área de trabalho Ilhas e Trilho");
        }
        self.menu = false;
        self.ultimo_classico.clear();
        self.ultimo_trilho.clear();
        self.arrumar();
        if let Some(id) = self.foco {
            self.focar(id);
        }
        self.recompor(self.tela_toda());
    }

    /// Os ícones da área de trabalho no modo clássico: um por app do
    /// catálogo, em colunas a partir do canto de cima.
    fn icones_da_area(&self) -> Vec<(String, String, Retangulo)> {
        if !self.classico() || self.tela_de_entrada.is_some() {
            return Vec::new();
        }
        let trabalho = self.area_de_trabalho();
        let (largura, altura) = (px(104), px(92));
        let x0 = px(12);
        let y0 = if self.modo_imagem == Some(ModoImagem::Teste) {
            icone_instalar().y + icone_instalar().altura + px(12)
        } else {
            px(12)
        };
        let linhas = ((trabalho.altura - y0) / altura).max(1);
        self.catalogo
            .iter()
            .filter(|e| e.programa != "instalador")
            .enumerate()
            .map(|(i, e)| {
                let (c, l) = (i as i32 / linhas, i as i32 % linhas);
                let q = Retangulo::novo(x0 + c * largura, y0 + l * altura, largura, altura);
                (e.programa.clone(), e.nome.clone(), q)
            })
            .collect()
    }

    /// Os itens da dock: o Início, os apps do catálogo e os abertos que não
    /// estão no catálogo, no meio, em cima da barra.
    fn itens_da_dock(&self) -> Vec<(ItemDaDock, Retangulo)> {
        let mut itens = alloc::vec![ItemDaDock::Inicio];
        for e in &self.catalogo {
            if e.programa != "instalador" {
                itens.push(ItemDaDock::App(e.programa.clone()));
            }
        }
        for a in &self.apps {
            let item = ItemDaDock::App(a.programa.clone());
            if !itens.contains(&item) {
                itens.push(item);
            }
        }
        let lado = px(ALTURA_BARRA) - px(8);
        let passo = lado + px(8);
        let total = itens.len() as i32 * passo - px(8);
        let x0 = (self.largura - total) / 2;
        let y = self.altura - px(ALTURA_BARRA) + px(4);
        itens
            .into_iter()
            .enumerate()
            .map(|(i, item)| (item, Retangulo::novo(x0 + i as i32 * passo, y, lado, lado)))
            .collect()
    }

    /// O painel atrás dos itens da dock.
    fn painel_da_dock(&self) -> Retangulo {
        let itens = self.itens_da_dock();
        let (Some((_, primeiro)), Some((_, ultimo))) = (itens.first(), itens.last()) else {
            return Retangulo::novo(0, 0, 0, 0);
        };
        Retangulo::novo(
            primeiro.x - px(6),
            primeiro.y - px(2),
            ultimo.x + ultimo.largura - primeiro.x + px(12),
            primeiro.altura + px(4),
        )
    }

    /// Um toque num item da dock: o Início abre o menu; um app aberto vem
    /// para a frente (ou minimiza, se já está em foco); um fechado abre.
    fn tocar_dock(&mut self, item: ItemDaDock) {
        let programa = match item {
            ItemDaDock::Inicio => {
                self.abrir_menu(!self.menu);
                return;
            }
            ItemDaDock::App(p) => p,
        };
        eimprimirln!("vitral: dock: {programa}");
        let Some(id) = self
            .apps
            .iter()
            .rev()
            .find(|a| a.programa == programa)
            .map(|a| a.id)
        else {
            self.abrir_app(&programa);
            return;
        };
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

    /// Escreve onde ficam os ícones e os itens da barra ou da dock, para
    /// quem acompanha e para os testes: `vitral: clássico: ícones
    /// terminal=60,50 ... | dock inicio=400,780 terminal*=440,780` (com `*`
    /// os apps abertos da dock).
    fn anunciar_classico(&mut self) {
        if !self.classico() {
            return;
        }
        let icones: Vec<String> = self
            .icones_da_area()
            .iter()
            .map(|(p, _, q)| {
                let (x, y) = q.centro();
                format!("{p}={x},{y}")
            })
            .collect();
        let itens: Vec<String> = if self.dock() {
            self.itens_da_dock()
                .iter()
                .map(|(item, q)| {
                    let (x, y) = q.centro();
                    let nome = match item {
                        ItemDaDock::Inicio => "inicio",
                        ItemDaDock::App(p) => p,
                    };
                    let aberto = match item {
                        ItemDaDock::App(p) if self.apps.iter().any(|a| a.programa == *p) => "*",
                        _ => "",
                    };
                    format!("{nome}{aberto}={x},{y}")
                })
                .collect()
        } else {
            let (x, y) = self.botao_inicio().centro();
            let mut v = alloc::vec![format!("inicio={x},{y}")];
            for (id, q) in self.botoes_da_barra() {
                if let Some(app) = self.app(id) {
                    let (x, y) = q.centro();
                    v.push(format!("{}={x},{y}", app.programa));
                }
            }
            v
        };
        let texto = format!(
            "clássico: ícones {} | {} {}",
            icones.join(" "),
            if self.dock() { "dock" } else { "barra" },
            itens.join(" ")
        );
        if texto != self.ultimo_classico {
            eimprimirln!("vitral: {texto}");
            self.ultimo_classico = texto;
        }
    }

    /// Os ícones da área de trabalho: um quadrado com a cor e a letra do
    /// app, e o nome embaixo.
    fn desenhar_icones(&self, vista: &mut Superficie, r: Retangulo, ox: i32, oy: i32) {
        let t = tema::atual();
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        for (programa, nome, q) in self.icones_da_area() {
            if cruzar(q, r).is_none() {
                continue;
            }
            let lado = px(48);
            let quadrado = Retangulo::novo(q.x + (q.largura - lado) / 2, q.y + px(6), lado, lado);
            self.desenhar_marca_do_app(vista, quadrado, &programa, ox, oy);
            let largura_nome = q.largura - px(8);
            let mut texto = nome.clone();
            let medir = |t: &str| {
                libtela::letras::medir(t, 12.0 * tema::fator(), libtela::letras::Estilo::Normal)
                    .map_or(0, |l| l as i32)
            };
            while medir(&texto) > largura_nome && !texto.is_empty() {
                texto.pop();
            }
            let x = q.x + (q.largura - medir(&texto)) / 2;
            let fundo = Retangulo::novo(x - px(4), q.y + px(58), medir(&texto) + px(8), px(20));
            vista.arredondado_translucido(desloca(fundo), px(6), self.nativa(t.elevada), 160);
            vista.escrever(
                &texto,
                x + ox,
                q.y + px(60) + oy,
                12.0,
                libtela::letras::Estilo::Normal,
                self.nativa(t.texto),
            );
        }
    }

    /// O quadrado de um app (ícone e item da dock): a cor do app e a
    /// primeira letra.
    fn desenhar_marca_do_app(
        &self,
        vista: &mut Superficie,
        q: Retangulo,
        programa: &str,
        ox: i32,
        oy: i32,
    ) {
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        vista.arredondado(
            desloca(q),
            q.largura / 4,
            self.nativa(cor_do_app(programa)),
            false,
        );
        let nome = self
            .catalogo
            .iter()
            .find(|e| e.programa == programa)
            .map_or(programa, |e| e.nome.as_str());
        let letra: String = nome.chars().take(1).flat_map(char::to_uppercase).collect();
        let tamanho = q.altura as f32 * 0.5 / tema::fator();
        let largura = libtela::letras::medir(
            &letra,
            tamanho * tema::fator(),
            libtela::letras::Estilo::Titulo,
        )
        .map_or(0, |l| l as i32);
        vista.escrever(
            &letra,
            q.x + (q.largura - largura) / 2 + ox,
            q.y + q.altura / 4 + oy,
            tamanho,
            libtela::letras::Estilo::Titulo,
            self.nativa(0xffffff),
        );
    }

    /// A dock: o painel translúcido no meio, o Início e os apps, com um
    /// ponto embaixo dos abertos (e um traço no que está em foco).
    fn desenhar_dock(&self, vista: &mut Superficie, ox: i32, oy: i32) {
        let t = tema::atual();
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let painel = self.painel_da_dock();
        vista.arredondado_translucido(
            desloca(painel),
            px(10),
            self.nativa(t.barra),
            t.barra_opacidade,
        );
        let foco = self
            .foco
            .and_then(|id| self.app(id))
            .filter(|a| !a.minimizada);
        for (item, q) in self.itens_da_dock() {
            match &item {
                ItemDaDock::Inicio => {
                    let fundo = if self.menu {
                        t.controle_forte
                    } else {
                        t.controle
                    };
                    vista.arredondado(desloca(q), q.largura / 4, self.nativa(fundo), false);
                    // A marca: o "U" e o ponto.
                    let letra = "U";
                    let x = q.x + (q.largura - largura_texto(letra, 2)) / 2;
                    vista.texto(letra, x + ox, q.y + px(8) + oy, 2, self.nativa(t.texto));
                    let ponto = Retangulo::novo(
                        x + largura_texto(letra, 2) + px(1),
                        q.y + px(18),
                        px(4),
                        px(4),
                    );
                    vista.preencher(desloca(ponto), self.nativa(t.marca));
                }
                ItemDaDock::App(programa) => {
                    self.desenhar_marca_do_app(vista, q, programa, ox, oy);
                    let aberto = self.apps.iter().any(|a| a.programa == *programa);
                    if aberto {
                        let em_foco = foco.is_some_and(|a| a.programa == *programa);
                        let largura = if em_foco { px(12) } else { px(4) };
                        let marca = Retangulo::novo(
                            q.x + (q.largura - largura) / 2,
                            q.y + q.altura + px(1),
                            largura,
                            px(2),
                        );
                        vista.preencher(desloca(marca), self.nativa(t.destaque));
                    }
                }
            }
        }
    }

    /// Um lugar para uma janela flutuante de `largura` x `altura`: no meio
    /// da área de trabalho, sem passar dela.
    fn lugar_flutuante(&self, largura: i32, altura: i32) -> Retangulo {
        let trabalho = self.area_de_trabalho();
        let largura = largura.clamp(MENOR_JANELA.0, (trabalho.largura - 2).max(MENOR_JANELA.0));
        let altura = altura.clamp(
            MENOR_JANELA.1,
            (trabalho.altura - px(ALTURA_TITULO) - 2).max(MENOR_JANELA.1),
        );
        let x = ((trabalho.largura - largura) / 2).max(1);
        let y = ((trabalho.altura - altura - px(ALTURA_TITULO)) / 2 + px(ALTURA_TITULO))
            .max(px(ALTURA_TITULO) + 1);
        Retangulo::novo(x, y, largura, altura)
    }

    /// Super+F: do trilho para a camada flutuante, e de volta.
    fn alternar_flutuante(&mut self, id: u32) {
        let Some(app) = self.app(id) else { return };
        let area = app.area;
        let programa = app.programa.clone();
        if self.trilho.flutuante(id) {
            let tela = self.largura_do_trilho();
            let tamanho = Tamanho::mais_perto(area.largura + 2, tela);
            self.trilho.prender(id, tamanho, None);
            eimprimirln!("vitral: {programa} no trilho");
            self.rolar_ate(id, false);
            self.arrumar();
        } else if self.trilho.soltar(id) {
            eimprimirln!("vitral: {programa} flutuante");
            let novo = self.lugar_flutuante(area.largura, area.altura * 2 / 3);
            if let Some(app) = self.app_mut(id) {
                app.area = novo;
            }
            let _ = self.dar_memoria(id);
            self.anunciar(id, "em");
            self.arrumar();
        }
        self.focar(id);
    }

    /// Muda o lugar ou o tamanho de uma janela flutuante.
    fn mudar_area(&mut self, id: u32, area: Retangulo) {
        let Some(app) = self.app_mut(id) else { return };
        let antes = app.moldura();
        let mudou_tamanho = (area.largura, area.altura) != (app.area.largura, app.area.altura);
        app.area = area;
        let depois = app.moldura();
        if mudou_tamanho {
            let _ = self.dar_memoria(id);
        }
        self.recompor(juntar(antes, depois));
    }

    /// Põe a janela em cima e em foco (e a mostra, se estava minimizada).
    fn focar(&mut self, id: u32) {
        let Some(i) = self.apps.iter().position(|a| a.id == id) else {
            return;
        };
        // Numa outra ilha: a tela vai para lá. Minimizada: volta ao trilho.
        let mudou_ilha = match self.trilho.achar(id) {
            Some((ilha, _, _)) if !self.trilho.na_tela(ilha) => {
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
        self.ilha_antes = atual;
        if let Some(ilha) = self.trilho.ilhas.get_mut(atual) {
            ilha.foco = foco;
        }
    }

    /// Depois de trocar de ilha: o foco que a ilha tinha, e tudo no lugar.
    fn depois_de_trocar_ilha(&mut self) {
        eimprimirln!("vitral: {}", self.trilho.ilha().nome);
        // As janelas da ilha nova entram de baixo ou de cima, como se as
        // ilhas estivessem empilhadas.
        self.entrada_de_ilha = if self.trilho.atual >= self.ilha_antes {
            1
        } else {
            -1
        };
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
        if self.classico() && self.trilho.flutuante(id) {
            // No modo clássico, a janela ocupa a área de trabalho, e de
            // novo volta ao lugar de antes.
            let Some(app) = self.app(id) else { return };
            let programa = app.programa.clone();
            let agora = app.area;
            if let Some(k) = self.maximizadas.iter().position(|&(j, _)| j == id) {
                let (_, antes) = self.maximizadas.remove(k);
                self.mudar_area(id, antes);
                eimprimirln!("vitral: {programa} restaurada");
            } else {
                self.maximizadas.push((id, agora));
                let tudo = area_de(self.area_de_trabalho());
                self.mudar_area(id, tudo);
                eimprimirln!("vitral: {programa} maximizada");
            }
            self.anunciar(id, "em");
            return;
        }
        if self.trilho.flutuante(id) {
            // Numa janela flutuante, o botão do meio a devolve ao trilho.
            self.alternar_flutuante(id);
            return;
        }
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

    // ---- A Edição Móvel (Etapa 13) ----

    /// Suspende o celular: a tela apaga e o toque para até um botão.
    fn suspender(&mut self) {
        let Some(m) = &mut self.movel else { return };
        m.suspenso = true;
        if libupaon::energia::tela(false).is_err() {
            // A tela do firmware não desliga: fica preta.
            self.tela.preencher(
                Retangulo::novo(0, 0, self.info.largura as i32, self.info.altura as i32),
                0,
            );
            let _ = libupaon::tela::trocar_quadro(0, 0, self.info.largura, self.info.altura);
        }
        self.parar_relogio();
        eimprimirln!("vitral: suspenso");
    }

    /// Acorda o celular: a tela acende como estava.
    fn acordar(&mut self) {
        let Some(m) = &mut self.movel else { return };
        m.suspenso = false;
        let _ = libupaon::energia::tela(true);
        self.minuto = None;
        eimprimirln!("vitral: acordou");
        self.recompor(self.tela_toda());
    }

    /// Como a tela fica agora: "em pé" (mais alta que larga) ou "deitada".
    fn em_pe_ou_deitada(&self) -> &'static str {
        if self.altura > self.largura {
            "em pé"
        } else {
            "deitada"
        }
    }

    /// Gira a tela 90° ou volta ao normal (só com um monitor).
    fn girar(&mut self, girada: bool) {
        if girada == self.girada {
            return;
        }
        if girada && self.monitores.len() > 1 {
            eimprimirln!("vitral: a tela só gira com um monitor");
            return;
        }
        self.girada = girada;
        if let Err(e) = guardar_girada(girada) {
            eimprimirln!("vitral: não consegui guardar a tela girada: {e}");
        }
        self.retomar_tela();
        eimprimirln!(
            "vitral: tela {} ({})",
            if girada { "girada" } else { "normal" },
            self.em_pe_ou_deitada()
        );
    }

    /// A área do app no celular: entre a barra de status e a de gestos, e
    /// acima do teclado quando ele está aberto.
    fn area_movel(&self) -> Retangulo {
        let teclado = self.movel.as_ref().is_some_and(|m| m.teclado);
        let topo = px(movel::ALTURA_STATUS);
        let baixo = px(movel::ALTURA_GESTOS) + if teclado { movel::altura_teclado() } else { 0 };
        Retangulo::novo(0, topo, self.largura, self.altura - topo - baixo)
    }

    /// Põe o app `app` na tela (`None`: a tela inicial).
    fn mostrar_no_movel(&mut self, app: Option<u32>) {
        // No tablet, o app escolhido depois de "dividir" vai para o outro
        // lado do que esperava.
        let esperando = self.movel.as_mut().and_then(|m| m.esperando_lado.take());
        if let (Some(id), Some(primeiro)) = (app, esperando)
            && id != primeiro
            && self.app(primeiro).is_some()
        {
            if let Some(m) = &mut self.movel {
                m.app = Some(primeiro);
                m.lado = Some(id);
            }
            self.foco = Some(id);
            self.arrumar();
            return;
        }
        let Some(m) = &mut self.movel else { return };
        m.app = app;
        m.lado = None;
        self.foco = app;
        self.arrumar();
        match app.and_then(|id| self.app(id)) {
            Some(a) => eimprimirln!("vitral: móvel: {} na tela", a.programa),
            None => self.anunciar_inicio(),
        }
    }

    /// No tablet (Etapa 14), o teclado acoplável é um teclado USB: ligado, o
    /// teclado na tela se fecha e o botão dele some da barra de gestos;
    /// solto, o botão volta.
    fn conferir_teclado_acoplado(&mut self) {
        if !self.movel.as_ref().is_some_and(|m| m.tablet) {
            return;
        }
        let ligado = libupaon::arquivos::ler_arquivo("/info/usb")
            .ok()
            .is_some_and(|t| String::from_utf8_lossy(&t).contains("teclado USB"));
        if ligado == self.teclado_acoplado {
            return;
        }
        self.teclado_acoplado = ligado;
        if ligado {
            eimprimirln!("vitral: tablet: teclado acoplado");
            if self.movel.as_ref().is_some_and(|m| m.teclado) {
                self.alternar_teclado();
            }
        } else {
            eimprimirln!("vitral: tablet: teclado solto");
        }
        let g = movel::gestos(self.largura, self.altura);
        self.recompor(g);
    }

    /// No tablet, o botão de dividir: com um app na tela, volta para a tela
    /// inicial para a pessoa escolher o outro lado; com dois, fica só o que
    /// está em foco.
    fn dividir(&mut self) {
        let Some(m) = &self.movel else { return };
        match (m.app, m.lado) {
            (Some(a), Some(b)) => {
                let fica = if self.foco == Some(b) { b } else { a };
                eimprimirln!("vitral: tablet: um app só");
                self.mostrar_no_movel(Some(fica));
            }
            (Some(a), None) => {
                eimprimirln!("vitral: tablet: escolha o app do outro lado");
                self.mostrar_no_movel(None);
                if let Some(m) = &mut self.movel {
                    m.esperando_lado = Some(a);
                }
            }
            _ => {}
        }
    }

    /// Os dois apps lado a lado no tablet, se há dois na tela: os lugares
    /// deles e o do divisor.
    fn lados_do_tablet(&self) -> Option<(u32, u32, Retangulo, Retangulo, Retangulo)> {
        let m = self.movel.as_ref()?;
        let (a, b) = (m.app?, m.lado?);
        if !m.tablet || self.app(a).is_none() || self.app(b).is_none() {
            return None;
        }
        let (primeiro, divisor, segundo) = movel::lados(self.area_movel(), m.divisao);
        Some((a, b, primeiro, divisor, segundo))
    }

    /// O divisor anda com o dedo: só o desenho dele, até soltar.
    fn mover_divisor(&mut self, x: i32, y: i32) {
        let area = self.area_movel();
        let antes = self.lados_do_tablet().map(|l| l.3);
        let Some(m) = &mut self.movel else { return };
        m.arrastando = Some(movel::divisao_em(area, x, y).clamp(5, 95));
        let agora = movel::lados(area, m.arrastando.unwrap_or(m.divisao)).1;
        let r = antes.map_or(agora, |a| juntar(a, agora));
        self.recompor(juntar(r, self.divisor_arrastado().unwrap_or(agora)));
    }

    /// O lugar do divisor enquanto a pessoa o arrasta.
    fn divisor_arrastado(&self) -> Option<Retangulo> {
        let m = self.movel.as_ref()?;
        Some(movel::lados(self.area_movel(), m.arrastando?).1)
    }

    /// Soltou o divisor: encaixa em 1/3, 1/2 ou 2/3, ou fica um app só se
    /// ele foi até a ponta.
    fn soltar_divisor(&mut self, x: i32, y: i32) {
        let area = self.area_movel();
        let Some((a, b, ..)) = self.lados_do_tablet() else {
            return;
        };
        let Some(m) = &mut self.movel else { return };
        m.arrastando = None;
        let divisao = movel::divisao_em(area, x, y);
        match movel::divisao_encaixada(divisao) {
            Some(d) => {
                m.divisao = d;
                self.arrumar();
            }
            None => {
                let fica = if divisao < 50 { b } else { a };
                eimprimirln!("vitral: tablet: um app só");
                self.mostrar_no_movel(Some(fica));
            }
        }
    }

    /// Escreve no registro onde fica cada coisa da tela inicial, para os
    /// testes: `vitral: móvel: tela inicial; calculadora=90,170 ...`.
    fn anunciar_inicio(&self) {
        let mut texto = String::from("vitral: móvel: tela inicial;");
        for (app, (linha, fechar)) in self
            .apps
            .iter()
            .zip(movel::abertos(self.largura, self.apps.len()))
        {
            let (x, y) = linha.centro();
            let (fx, fy) = fechar.centro();
            texto += &format!(
                " aberto:{}={x},{y} fechar:{}={fx},{fy}",
                app.programa, app.programa
            );
        }
        for (e, q) in self.catalogo.iter().zip(movel::icones(
            self.largura,
            self.apps.len(),
            self.catalogo.len(),
        )) {
            let (x, y) = q.centro();
            texto += &format!(" {}={x},{y}", e.programa);
        }
        let (px_, py) = movel::pilula(self.largura, self.altura).centro();
        let (tx, ty) = movel::botao_teclado(self.largura, self.altura).centro();
        texto += &format!(" pilula={px_},{py} teclado={tx},{ty}");
        if self.movel.as_ref().is_some_and(|m| m.tablet) {
            let (dx, dy) = movel::botao_dividir(self.altura).centro();
            texto += &format!(" dividir={dx},{dy}");
        }
        eimprimirln!("{texto}");
    }

    /// No celular, só o app da tela aparece, na área toda, sem moldura.
    fn arrumar_movel(&mut self) {
        let area = self.area_movel();
        let mostrado = self
            .movel
            .as_ref()
            .and_then(|m| m.app)
            .filter(|&id| self.app(id).is_some());
        if let Some(m) = &mut self.movel {
            m.app = mostrado;
        }
        // No tablet, dois apps lado a lado.
        let lados = self.lados_do_tablet();
        if lados.is_none()
            && let Some(m) = &mut self.movel
        {
            m.lado = None;
        }
        let lugar = |id: u32| match lados {
            Some((a, _, primeiro, _, _)) if id == a => Some(primeiro),
            Some((_, b, _, _, segundo)) if id == b => Some(segundo),
            Some(_) => None,
            None => (Some(id) == mostrado).then_some(area),
        };
        let mut mudaram = Vec::new();
        for app in &mut self.apps {
            app.sem_moldura = true;
            let Some(area) = lugar(app.id) else {
                app.fora = true;
                continue;
            };
            app.fora = false;
            if app.area != area {
                let tamanho = (area.largura, area.altura) != (app.area.largura, app.area.altura);
                app.area = area;
                mudaram.push((app.id, tamanho));
            }
        }
        for (id, tamanho) in mudaram {
            if tamanho {
                let _ = self.dar_memoria(id);
            }
            self.anunciar(id, "em");
        }
        if let Some((a, b, primeiro, divisor, segundo)) = lados {
            let nome = |id: u32| self.app(id).map_or("?", |a| a.programa.as_str());
            let (dx, dy) = divisor.centro();
            eimprimirln!(
                "vitral: tablet: lado a lado ({}%): {} {},{} {}x{} | {} {},{} {}x{}; divisor={dx},{dy}",
                self.movel.as_ref().map_or(50, |m| m.divisao),
                nome(a),
                primeiro.x,
                primeiro.y,
                primeiro.largura,
                primeiro.altura,
                nome(b),
                segundo.x,
                segundo.y,
                segundo.largura,
                segundo.altura
            );
        }
        self.recompor(self.tela_toda());
    }

    /// A barra de status, a de gestos e o teclado, por cima de tudo.
    fn desenhar_movel(&self, vista: &mut Superficie, r: Retangulo, ox: i32, oy: i32) {
        let Some(m) = &self.movel else { return };
        let (l, a) = (self.largura, self.altura);
        if cruzar(movel::status(l), r).is_some() {
            let segundos = libupaon::relogio().unwrap_or(0) as i64;
            let (_, _, _, hora, minuto, _) =
                libupaon::data((segundos + self.fuso.unwrap_or(0) * 60).max(0) as u64);
            let hora = format!("{hora:02}:{minuto:02}");
            let bateria = libupaon::energia::bateria().map(|(carga, _)| carga as u32);
            movel::desenhar_status(vista, l, &hora, bateria, |c| self.nativa(c), ox, oy);
        }
        if m.teclado && cruzar(movel::area_teclado(l, a), r).is_some() {
            movel::desenhar_teclado(vista, l, a, m.maiusculas, |c| self.nativa(c), ox, oy);
        }
        if cruzar(movel::gestos(l, a), r).is_some() {
            let dividir = m.tablet.then_some(m.lado.is_some());
            let teclado = (!self.teclado_acoplado).then_some(m.teclado);
            movel::desenhar_gestos(vista, l, a, (teclado, dividir), |c| self.nativa(c), ox, oy);
        }
        if let Some((_, _, _, divisor, _)) = self.lados_do_tablet() {
            let divisor = self.divisor_arrastado().unwrap_or(divisor);
            if cruzar(divisor, r).is_some() {
                movel::desenhar_divisor(
                    vista,
                    divisor,
                    m.arrastando.is_some(),
                    |c| self.nativa(c),
                    ox,
                    oy,
                );
            }
        }
    }

    /// Abre ou fecha o teclado na tela.
    fn alternar_teclado(&mut self) {
        let Some(m) = &mut self.movel else { return };
        m.teclado = !m.teclado;
        let aberto = m.teclado;
        if aberto {
            let mut texto = String::from("vitral: teclado na tela aberto;");
            for (t, q) in movel::teclas(self.largura, self.altura) {
                let (x, y) = q.centro();
                texto += &format!(" {}={x},{y}", t.nome());
            }
            eimprimirln!("{texto}");
        } else {
            eimprimirln!("vitral: teclado na tela fechado");
        }
        self.arrumar();
    }

    /// Uma tecla do teclado na tela: vai como a do teclado de verdade.
    fn tecla_na_tela(&mut self, t: TeclaNaTela) {
        let maiusculas = self.movel.as_ref().is_some_and(|m| m.maiusculas);
        let tecla = match t {
            TeclaNaTela::Letra(c) if maiusculas => {
                Tecla::Caractere(c.to_uppercase().next().unwrap_or(c))
            }
            TeclaNaTela::Letra(c) => Tecla::Caractere(c),
            TeclaNaTela::Espaco => Tecla::Caractere(' '),
            TeclaNaTela::Apagar => Tecla::Apagar,
            TeclaNaTela::Enter => Tecla::Ok,
            TeclaNaTela::Maiusculas => {
                if let Some(m) = &mut self.movel {
                    m.maiusculas = !m.maiusculas;
                }
                let r = movel::area_teclado(self.largura, self.altura);
                self.recompor(r);
                return;
            }
            TeclaNaTela::Esconder => {
                self.alternar_teclado();
                return;
            }
        };
        if let Some(m) = &mut self.movel
            && matches!(t, TeclaNaTela::Letra(_))
            && m.maiusculas
        {
            m.maiusculas = false;
            let r = movel::area_teclado(self.largura, self.altura);
            self.recompor(r);
        }
        self.tecla(tecla, true, 0);
        self.tecla(tecla, false, 0);
    }

    /// Um toque no celular. Devolve `false` quando o resto do `vitral`
    /// cuida dele (a tela de entrada e as notificações).
    fn toque_movel(&mut self, x: i32, y: i32) -> bool {
        let (l, a) = (self.largura, self.altura);
        let Some(m) = &self.movel else { return false };
        if m.teclado
            && let Some((t, _)) = movel::teclas(l, a)
                .into_iter()
                .find(|(_, q)| q.contem(x, y))
        {
            self.tecla_na_tela(t);
            return true;
        }
        if movel::botao_teclado(l, a).contem(x, y) {
            if !self.teclado_acoplado {
                self.alternar_teclado();
            }
            return true;
        }
        if m.tablet && movel::botao_dividir(a).contem(x, y) {
            if self.tela_de_entrada.is_none() {
                self.dividir();
            }
            return true;
        }
        if movel::gestos(l, a).contem(x, y) {
            if self.tela_de_entrada.is_none() {
                self.mostrar_no_movel(None);
            }
            return true;
        }
        if self.tela_de_entrada.is_some() {
            return false;
        }
        if movel::status(l).contem(x, y) {
            return true;
        }
        if self
            .lugares_das_notificacoes()
            .iter()
            .any(|(_, q)| q.contem(x, y))
        {
            return false;
        }
        // No tablet, o divisor (com uma margem para o dedo) e o app do lado
        // tocado, que fica em foco.
        if let Some((a, b, _, divisor, _)) = self.lados_do_tablet() {
            if divisor.dentro(-px(10)).contem(x, y) {
                self.toque = Toque::Divisor;
                return true;
            }
            let id = if self.app(b).is_some_and(|app| app.area.contem(x, y)) {
                b
            } else {
                a
            };
            if self.foco != Some(id) {
                self.foco = Some(id);
                if let Some(app) = self.app(id) {
                    eimprimirln!("vitral: tablet: {} em foco", app.programa);
                }
            }
        }
        let na_tela = self.foco.filter(|f| {
            self.lados_do_tablet()
                .is_some_and(|l| l.0 == *f || l.1 == *f)
        });
        match na_tela.or(m.app) {
            Some(id) => {
                let Some(app) = self.app(id).filter(|a| a.area.contem(x, y)) else {
                    return true;
                };
                if app.aviso.is_some() || app.pergunta.is_some() {
                    self.tocar_aviso(id, x, y);
                } else {
                    self.toque = Toque::App(id);
                    self.repassar_toque(id, Fase::Comeco, x, y);
                }
            }
            None => {
                let abertos = movel::abertos(l, self.apps.len());
                for (i, (linha, fechar)) in abertos.into_iter().enumerate() {
                    let id = self.apps[i].id;
                    if fechar.contem(x, y) {
                        self.fechar(id);
                        return true;
                    }
                    if linha.contem(x, y) {
                        self.mostrar_no_movel(Some(id));
                        return true;
                    }
                }
                let icones = movel::icones(l, self.apps.len(), self.catalogo.len());
                if let Some(i) = icones.iter().position(|q| q.contem(x, y)) {
                    let programa = self.catalogo[i].programa.clone();
                    // Já aberto: volta para ele.
                    match self.apps.iter().find(|a| a.programa == programa) {
                        Some(app) => {
                            let id = app.id;
                            self.mostrar_no_movel(Some(id));
                        }
                        None => self.abrir_app(&programa),
                    }
                }
            }
        }
        true
    }

    /// Leva a janela para o monitor `monitor` (0 é o principal), na ilha de
    /// lá, e deixa o foco nela.
    fn levar_para_monitor(&mut self, id: u32, monitor: usize) {
        if !self.trilho.levar_para_monitor(id, monitor) {
            return;
        }
        if let Some(app) = self.app(id) {
            eimprimirln!("vitral: {} no monitor {}", app.programa, monitor + 1);
        }
        self.foco = Some(id);
        self.arrumar();
        self.focar(id);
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
        self.soltas_pelo_classico.retain(|&j| j != app.id);
        self.maximizadas.retain(|&(j, _)| j != app.id);
        if self.balanco.as_ref().is_some_and(|b| b.id == app.id) {
            self.balanco = None;
        }
        if !app.pontos.is_null() {
            let _ = libupaon::tela::desmapear(app.pontos as *mut u8);
        }
        let do_app = match self.toque {
            Toque::App(id) => id == app.id,
            Toque::Arraste(
                Arraste::Mover { id, .. }
                | Arraste::Livre { id, .. }
                | Arraste::Redimensionar { id, .. }
                | Arraste::Pinca { id, .. },
            ) => id == app.id,
            _ => false,
        };
        if do_app {
            self.toque = Toque::Ignorado;
        }
        if let Some(m) = &mut self.movel {
            if m.esperando_lado == Some(app.id) {
                m.esperando_lado = None;
            }
            // No tablet, fechar um dos dois apps lado a lado deixa o outro
            // na tela toda.
            let outro = match (m.app, m.lado) {
                (Some(a), Some(b)) if a == app.id => Some(b),
                (Some(a), Some(b)) if b == app.id => Some(a),
                _ => None,
            };
            if let Some(outro) = outro {
                self.mostrar_no_movel(Some(outro));
            } else if m.app == Some(app.id) {
                // No celular, fechar o app da tela volta para a tela inicial.
                self.mostrar_no_movel(None);
            } else {
                self.arrumar();
                if m_app_none(&self.movel) {
                    self.anunciar_inicio();
                }
            }
            return;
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
        if m_app_none(&self.movel) {
            self.anunciar_inicio();
        }
    }

    /// A imagem de instalação ligou para testar ou para instalar (Etapa
    /// 12d): entra sem senha na conta de teste e, para instalar, abre o
    /// instalador na tela inteira.
    fn comecar_modo_imagem(&mut self, modo: ModoImagem) {
        self.catalogo.push(catalogo::Entrada {
            nome: "Instalar o Upaon".into(),
            programa: "instalador".into(),
            largura: 760,
            altura: 600,
            flutuante: false,
            permissoes: Vec::new(),
        });
        let Some(sessao) = entrar::sessao_de_teste() else {
            eimprimirln!("vitral: sem a conta de teste; mostrando a tela de entrada");
            self.anunciar_tela_de_entrada();
            return;
        };
        self.comecar_sessao(sessao);
        match modo {
            ModoImagem::Teste => {
                eimprimirln!(
                    "vitral: modo de teste; ícone Instalar o Upaon em {},{}",
                    icone_instalar().centro().0,
                    icone_instalar().centro().1
                );
                self.notificacoes.push(Notificacao {
                    id: 0,
                    de: "Upaon".into(),
                    texto: "Nada fica guardado".into(),
                    ate: libupaon::tempo() + 3 * DURACAO_NOTIFICACAO,
                });
                let r = self.area_das_notificacoes();
                self.recompor(r);
            }
            ModoImagem::Instalar => {
                eimprimirln!("vitral: modo de instalação");
                self.abrir_app("instalador");
                if let Some(id) = self.apps.last().map(|a| a.id) {
                    self.trilho.alternar_inteira(id);
                    self.depois_de_mudar_tamanho(id);
                }
            }
        }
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
        // A de cima entre as flutuantes (que ficam por cima do trilho), ou
        // a do trilho.
        let mut debaixo = self
            .apps
            .iter()
            .rev()
            .filter(|a| self.visivel(a) && a.moldura().contem(x, y));
        debaixo
            .clone()
            .find(|a| self.trilho.flutuante(a.id))
            .or_else(|| debaixo.next())
            .map(|a| a.id)
    }

    /// Onde a janela arrastada cairia com o dedo em (x, y), e o contorno que
    /// mostra isso.
    fn encaixe_em(&self, id: u32, x: i32, y: i32) -> Option<(Encaixe, Retangulo)> {
        // Para outro monitor: a janela vai para a ilha de lá. Dentro de um
        // monitor que não é o principal, ainda não há encaixes.
        let monitor = self.monitor_em(x, y);
        if monitor != self.monitor_da_janela(id) {
            return Some((Encaixe::Monitor(monitor), self.monitores[monitor]));
        }
        if monitor != 0 {
            return None;
        }
        let trabalho = self.area_de_trabalho();
        if self.barra().contem(x, y) {
            let (n, q) = self
                .botoes_das_ilhas()
                .into_iter()
                .find(|(_, q)| q.contem(x, y))?;
            return (Some(n) != self.trilho.achar(id).map(|(i, _, _)| i))
                .then_some((Encaixe::Ilha(n), q));
        }
        if y < px(FAIXA_NOVA_ILHA) {
            let q = Retangulo::novo(0, 0, trabalho.largura, px(FAIXA_NOVA_ILHA) * 2);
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
        if abrir && self.movel.is_some() {
            return;
        }
        if abrir && self.busca.is_some() {
            self.abrir_busca(false);
        }
        if self.menu == abrir {
            return;
        }
        self.menu = abrir;
        self.item_menu = 0;
        let r = juntar(com_sombra(self.retangulo_menu()), self.barra());
        self.recompor(r);
    }

    fn escolher_no_menu(&mut self, i: usize) {
        self.abrir_menu(false);
        if let Some(programa) = self.catalogo.get(i).map(|e| e.programa.clone()) {
            self.abrir_app(&programa);
            return;
        }
        let sistema = self.itens_do_sistema();
        if let Some(nome) = sistema.get(i - self.catalogo.len()).copied() {
            self.acao_do_sistema(nome);
        }
    }

    /// "Desligar" e "Sair", do menu ou da busca.
    fn acao_do_sistema(&mut self, nome: &str) {
        match nome {
            "Desligar" => self.desligar(),
            "Sair" if self.modo_sessao => self.encerrar_sessao(),
            "Sair" => {
                eimprimirln!("vitral: saindo da área de trabalho");
                self.sair = true;
            }
            _ => {}
        }
    }

    // ---- O que chega ----

    fn tratar(&mut self, mensagem: Mensagem) {
        // O serviço `entrada` conta os pontos no tamanho da tela de quando
        // começou; depois de uma troca de resolução, o `vitral` converte.
        let (el, ea) = self.tamanho_da_entrada;
        let converter = |x: i32, y: i32| {
            // O tamanho da imagem na tela (em pé, mesmo girada).
            let (tl, ta) = if self.girada {
                (self.total.1, self.total.0)
            } else {
                self.total
            };
            let (x, y) = if (el, ea) == (tl, ta) || el <= 0 || ea <= 0 {
                (x, y)
            } else {
                (
                    (x as i64 * tl as i64 / el as i64) as i32,
                    (y as i64 * ta as i64 / ea as i64) as i32,
                )
            };
            if self.girada { (y, tl - 1 - x) } else { (x, y) }
        };
        if self.movel.as_ref().is_some_and(|m| m.suspenso)
            && matches!(
                mensagem,
                Mensagem::Toque { .. }
                    | Mensagem::Caneta { .. }
                    | Mensagem::Ponteiro { .. }
                    | Mensagem::Pinca { .. }
            )
        {
            return;
        }
        let mensagem = match mensagem {
            Mensagem::Toque { fase, x, y } => {
                let (x, y) = converter(x, y);
                Mensagem::Toque { fase, x, y }
            }
            // A caneta toca como o dedo; o registro diz onde e com que
            // pressão cada traço começa.
            Mensagem::Caneta {
                fase,
                x,
                y,
                pressao,
                lateral,
            } => {
                let (x, y) = converter(x, y);
                if fase == Fase::Comeco {
                    eimprimirln!(
                        "vitral: caneta em {x},{y}, pressão {pressao}{}",
                        if lateral {
                            ", com o botão do lado"
                        } else {
                            ""
                        }
                    );
                }
                Mensagem::Toque { fase, x, y }
            }
            Mensagem::Ponteiro { x, y } => {
                let (x, y) = converter(x, y);
                Mensagem::Ponteiro { x, y }
            }
            Mensagem::Pinca {
                fase,
                x,
                y,
                distancia,
            } => {
                let (x, y) = converter(x, y);
                Mensagem::Pinca {
                    fase,
                    x,
                    y,
                    distancia,
                }
            }
            outra => outra,
        };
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
                self.expirar_notificacoes();
                self.conferir_teclado_acoplado();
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
            Mensagem::Batida => self.batida(),
            Mensagem::LojaFeito { sucesso, .. } => self.terminar_loja(sucesso),
            Mensagem::Notificar {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                let Some((programa, texto)) =
                    self.juntar_texto(id, |a| &mut a.notificacao_chegando, fim, tamanho, &bytes)
                else {
                    return;
                };
                eimprimirln!("vitral: notificação de {programa}: {texto}");
                let de = self.app(id).map_or(programa, |a| a.nome.clone());
                self.notificacoes.push(Notificacao {
                    id,
                    de,
                    texto,
                    ate: libupaon::tempo() + DURACAO_NOTIFICACAO,
                });
                if self.notificacoes.len() > 20 {
                    self.notificacoes.remove(0);
                }
                let r = self.area_das_notificacoes();
                self.recompor(r);
            }
            Mensagem::Copiar {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                if let Some((programa, texto)) =
                    self.juntar_texto(id, |a| &mut a.copia_chegando, fim, tamanho, &bytes)
                {
                    eimprimirln!("vitral: copiado de {programa} ({} bytes)", texto.len());
                    self.area_de_transferencia = texto;
                }
            }
            Mensagem::Arrastar {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                let Some((programa, texto)) =
                    self.juntar_texto(id, |a| &mut a.arraste_chegando, fim, tamanho, &bytes)
                else {
                    return;
                };
                // Só no toque que ainda está na janela desse app.
                if !matches!(self.toque, Toque::App(dono) if dono == id) {
                    return;
                }
                eimprimirln!("vitral: arrastando de {programa}: {texto}");
                self.toque = Toque::Texto;
                let (x, y) = self.ponto;
                self.arrastado = Some(TextoArrastado {
                    de: id,
                    texto,
                    x,
                    y,
                });
                if let Some(q) = self.retangulo_do_arrastado() {
                    self.recompor(q);
                }
            }
            Mensagem::Preferencia { id, chave, valor } => {
                let Some(app) = self.app(id) else { return };
                eimprimirln!(
                    "vitral: preferência {chave}={valor} pedida por {}",
                    app.programa
                );
                match chave {
                    libtela::protocolo::preferencia::TEMA => self.mudar_tema(valor != 0),
                    libtela::protocolo::preferencia::REDUZIR_MOVIMENTO => {
                        self.mudar_reduzir_movimento(valor != 0)
                    }
                    libtela::protocolo::preferencia::ESCALA => self.mudar_escala(valor as u32 * 25),
                    libtela::protocolo::preferencia::GIRAR => self.girar(valor != 0),
                    libtela::protocolo::preferencia::AREA_DE_TRABALHO => {
                        let dock = DOCK.load(core::sync::atomic::Ordering::Relaxed);
                        self.mudar_area_de_trabalho(valor != 0, dock)
                    }
                    libtela::protocolo::preferencia::DOCK => {
                        let classico = CLASSICO.load(core::sync::atomic::Ordering::Relaxed);
                        self.mudar_area_de_trabalho(classico, valor != 0)
                    }
                    libtela::protocolo::preferencia::DESTAQUE => self.mudar_destaque(valor as u32),
                    // Só as Configurações do sistema ligam o modo
                    // desenvolvedor (um app de desenvolvedor não pode ter
                    // o nome de um pacote do sistema).
                    libtela::protocolo::preferencia::DESENVOLVEDOR
                        if app.programa == "configuracoes" =>
                    {
                        mudar_desenvolvedor(valor != 0)
                    }
                    _ => {}
                }
            }
            Mensagem::PedirResolucao {
                id,
                saida,
                largura,
                altura,
            } => {
                let Some(app) = self.app(id) else { return };
                let tamanho = (largura > 0 && altura > 0).then_some((largura, altura));
                if saida == 0 {
                    let Some((largura, altura)) = tamanho else {
                        return;
                    };
                    eimprimirln!(
                        "vitral: resolução {largura}x{altura} pedida por {}",
                        app.programa
                    );
                    self.mudar_resolucao(largura, altura, true);
                } else {
                    eimprimirln!(
                        "vitral: monitor {} pedido por {}",
                        saida as usize + 1,
                        app.programa
                    );
                    self.mudar_monitor(saida as usize, tamanho);
                }
            }
            Mensagem::PedirPermissao { id, permissao } => self.pedir_permissao(id, permissao),
            Mensagem::MudarPermissao {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                let Some((programa, texto)) =
                    self.juntar_texto(id, |a| &mut a.permissao_chegando, fim, tamanho, &bytes)
                else {
                    return;
                };
                // Só as Configurações do sistema dão e tiram permissões.
                if programa != "configuracoes" {
                    eimprimirln!("vitral: {programa} tentou mudar uma permissão");
                    return;
                }
                let partes: Vec<&str> = texto.split_whitespace().collect();
                if let [app, nome, resposta] = partes[..]
                    && let Some(p) = Permissao::de_nome(nome)
                {
                    self.guardar_permissao(app, p, resposta == "sim");
                }
            }
            Mensagem::PedirLoja {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                let Some((programa, texto)) =
                    self.juntar_texto(id, |a| &mut a.loja_chegando, fim, tamanho, &bytes)
                else {
                    return;
                };
                // Só o app Loja do sistema instala e remove (um app de
                // fora não pode ter o nome de um pacote do sistema).
                if programa != "loja" {
                    eimprimirln!("vitral: {programa} tentou usar a loja");
                    return;
                }
                self.pedir_loja(id, &texto);
            }
            Mensagem::PedirColar { id } => {
                let Some(app) = self.app(id) else { return };
                eimprimirln!("vitral: colado em {}", app.programa);
                let destino = app.eventos.descritor();
                for (fim, tamanho, bytes) in
                    libtela::protocolo::pedacos_de_texto(&self.area_de_transferencia)
                {
                    let _ = Mensagem::Colado {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    }
                    .enviar(destino);
                }
            }
            Mensagem::Aviso {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                let Some((programa, texto)) =
                    self.juntar_texto(id, |a| &mut a.aviso_chegando, fim, tamanho, &bytes)
                else {
                    return;
                };
                eimprimirln!("vitral: aviso de {programa}: {texto}");
                if let Some(app) = self.app_mut(id) {
                    app.aviso = Some(texto);
                }
                self.focar(id);
                if let Some(m) = self.app(id).map(|a| a.moldura()) {
                    self.recompor(m);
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
        self.ponto = (x, y);
        if self.movel.is_some() && self.confirmar.is_none() && self.toque_movel(x, y) {
            return;
        }
        if self.confirmar.is_some() {
            let (_, voltar, manter) = self.caixa_da_confirmacao();
            if manter.contem(x, y) {
                self.manter_resolucao();
            } else if voltar.contem(x, y) {
                self.voltar_resolucao();
            }
            return;
        }
        let (largura, altura) = (self.largura, self.altura);
        if let Some(tela) = &mut self.tela_de_entrada {
            let pedido = tela.toque(x, y, largura, altura);
            self.atender(pedido);
            return;
        }
        let tocada = self
            .lugares_das_notificacoes()
            .into_iter()
            .find(|(_, q)| q.contem(x, y))
            .map(|(i, _)| i);
        if let Some(i) = tocada {
            // Um toque na notificação leva ao app e a tira da tela.
            let n = self.notificacoes.remove(i);
            eimprimirln!("vitral: notificação tocada: {}", n.texto);
            let r = self.area_das_notificacoes();
            self.recompor(r);
            self.focar(n.id);
            return;
        }
        if self.busca.is_some() {
            let resultados = self.resultados();
            let tocado = self
                .linhas_da_busca(&resultados)
                .into_iter()
                .find_map(|l| match l {
                    LinhaDaBusca::Resultado(i, q) if q.contem(x, y) => Some(i),
                    _ => None,
                });
            match tocado {
                Some(i) => self.escolher_na_busca(i),
                None if self.retangulo_busca().contem(x, y) => {}
                None => self.abrir_busca(false),
            }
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
        if self.barra().contem(x, y) && self.dock() {
            let item = self
                .itens_da_dock()
                .into_iter()
                .find(|(_, q)| q.contem(x, y))
                .map(|(item, _)| item);
            if let Some(item) = item {
                self.tocar_dock(item);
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
            // Um ícone da área de trabalho, no modo clássico: um toque abre
            // o app.
            let icone = self
                .icones_da_area()
                .into_iter()
                .find(|(_, _, q)| q.contem(x, y))
                .map(|(p, _, _)| p);
            if let Some(programa) = icone {
                eimprimirln!("vitral: ícone {programa} tocado");
                self.abrir_app(&programa);
                return;
            }
            // O ícone "Instalar o Upaon", no fundo da área de trabalho de
            // teste.
            if self.modo_imagem == Some(ModoImagem::Teste) && icone_instalar().contem(x, y) {
                eimprimirln!("vitral: ícone Instalar o Upaon tocado");
                self.abrir_app("instalador");
            }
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
                livre: self.trilho.flutuante(id),
            });
        } else if area.contem(x, y) && (app.aviso.is_some() || app.pergunta.is_some()) {
            // Com o aviso (ou a pergunta) aberto, a janela não recebe
            // toques: só os botões respondem.
            self.tocar_aviso(id, x, y);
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
            } else if self.trilho.flutuante(id) {
                self.ultimo_titulo = Some((id, agora));
                self.toque = Toque::Arraste(Arraste::Livre {
                    id,
                    dx: x - area.x,
                    dy: y - area.y,
                    comecou: false,
                });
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
        self.ponto = (x, y);
        match self.toque {
            Toque::Texto => self.mover_arrastado(x, y),
            Toque::Divisor => self.mover_divisor(x, y),
            Toque::App(id) => self.repassar_toque(id, Fase::Movendo, x, y),
            Toque::Arraste(Arraste::Mover {
                id,
                x0,
                y0,
                comecou,
                contorno,
                ..
            }) => {
                if !comecou && (x - x0).abs().max((y - y0).abs()) < px(COMECO_DO_ARRASTE) {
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
            Toque::Arraste(Arraste::Livre {
                id,
                dx,
                dy,
                comecou,
            }) => {
                let Some(app) = self.app(id) else { return };
                let trabalho = self.area_de_trabalho();
                let velha = app.area;
                let mut area = velha;
                area.x = (x - dx).clamp(80 - area.largura, trabalho.largura - 80);
                area.y = (y - dy).clamp(px(ALTURA_TITULO) + 1, trabalho.altura - 8);
                self.arrastar_solta(id, velha, area, comecou, dx, dy);
            }
            Toque::Arraste(Arraste::Redimensionar {
                id,
                nova,
                dx,
                dy,
                livre,
            }) => {
                let Some(app) = self.app(id) else { return };
                let (x, y) = (x + dx, y + dy);
                let a = app.area;
                let trabalho = self.area_de_trabalho();
                let novo = if livre {
                    let largura = (x - a.x)
                        .clamp(MENOR_JANELA.0, (trabalho.largura - a.x).max(MENOR_JANELA.0));
                    let altura = (y - a.y)
                        .clamp(MENOR_JANELA.1, (trabalho.altura - a.y).max(MENOR_JANELA.1));
                    moldura_de(Retangulo::novo(a.x, a.y, largura, altura))
                } else {
                    // O contorno mostra o tamanho fixo mais perto.
                    let tela = self.largura_do_trilho();
                    let tamanho = Tamanho::mais_perto(x - a.x + 2, tela);
                    let m = app.moldura();
                    Retangulo::novo(m.x, m.y, tamanho.largura(tela), m.altura)
                };
                self.toque = Toque::Arraste(Arraste::Redimensionar {
                    id,
                    nova: novo,
                    dx,
                    dy,
                    livre,
                });
                self.recompor(juntar(nova, novo));
            }
            _ => {}
        }
    }

    fn terminar_toque(&mut self, x: i32, y: i32) {
        match core::mem::replace(&mut self.toque, Toque::Nenhum) {
            Toque::App(id) => self.repassar_toque(id, Fase::Fim, x, y),
            Toque::Texto => self.soltar_arrastado(x, y),
            Toque::Divisor => self.soltar_divisor(x, y),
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
                    Some(Encaixe::Monitor(n)) => self.levar_para_monitor(id, n),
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
            Toque::Arraste(Arraste::Livre { id, .. }) => {
                // A janela volta a ficar opaca (o balanço, se houver, segue
                // até parar).
                if let Some(app) = self.app(id) {
                    let m = app.moldura();
                    let e = self.extensao_especial().map_or(m, |e| juntar(e, m));
                    self.recompor(e);
                }
                self.anunciar(id, "movida para");
            }
            Toque::Arraste(Arraste::Redimensionar {
                id,
                nova,
                livre: true,
                ..
            }) => {
                self.recompor(nova);
                self.mudar_area(id, area_de(nova));
                self.anunciar(id, "redimensionada para");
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
                // Só as colunas do trilho: a janela flutuante muda pelo
                // canto.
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
        if let Some(m) = &self.movel {
            // O botão de energia suspende e acorda; suspenso, qualquer
            // botão acorda (como os de volume do celular).
            if m.suspenso {
                if apertada {
                    self.acordar();
                }
                return;
            }
            if tecla == Tecla::Energia {
                if apertada {
                    self.suspender();
                }
                return;
            }
        }
        if self.confirmar.is_some() {
            // A pergunta da resolução nova: Enter mantém, Esc volta.
            match (tecla, apertada) {
                (Tecla::Ok, true) => self.manter_resolucao(),
                (Tecla::Voltar, true) => self.voltar_resolucao(),
                _ => {}
            }
            return;
        }
        let alt = modificadores & modificador::ALT != 0;
        let ctrl = modificadores & modificador::CTRL != 0;
        if self.movel.is_some() && tecla == Tecla::Sistema && self.tela_de_entrada.is_none() {
            if !apertada {
                self.mostrar_no_movel(None);
            }
            return;
        }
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
                let abrir = self.busca.is_none();
                self.abrir_busca(abrir);
            }
            return;
        }
        if sistema {
            self.sistema_sozinha = false;
            if apertada && tecla == Tecla::Caractere(' ') {
                let abrir = self.busca.is_none();
                self.abrir_busca(abrir);
            } else if apertada && !self.menu && self.busca.is_none() {
                self.atalho_do_sistema(tecla, shift);
            }
            return;
        }
        if self.busca.is_some() {
            if apertada {
                self.tecla_na_busca(tecla);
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
                let r = com_sombra(self.retangulo_menu());
                self.recompor(r);
                return;
            }
        } else if self.menu {
            return;
        }
        if let Some(app) = self.foco.and_then(|id| self.app(id))
            && (app.aviso.is_some() || app.pergunta.is_some())
        {
            // Com o aviso aberto, Enter e Esc fecham, e as outras teclas
            // não vão para a janela. Numa pergunta de permissão, Esc diz
            // não, e o sim só vem pelo botão.
            let id = app.id;
            match (app.pergunta.is_some(), apertada, tecla) {
                (true, true, Tecla::Voltar) => self.responder_pergunta(id, false),
                (false, true, Tecla::Ok | Tecla::Voltar) => self.fechar_aviso(id),
                _ => {}
            }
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
                    } else {
                        // Na ponta da ilha: para o monitor do lado, se há.
                        let monitor = self.monitor_da_janela(id);
                        let outro = if direita {
                            monitor + 1
                        } else {
                            monitor.wrapping_sub(1)
                        };
                        if outro < self.monitores.len() {
                            self.levar_para_monitor(id, outro);
                        }
                    }
                } else if let Some(outra) = self
                    .trilho
                    .vizinha(id, direita, |j| minimizadas.contains(&j))
                {
                    self.focar(outra);
                }
            }
            Tecla::Caractere('f' | 'F') => {
                if let Some(id) = foco {
                    self.alternar_flutuante(id);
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
                // Com o código 0, o app saiu do jeito normal: o aviso dele
                // (`Saiu`) pode chegar depois de o processo ser recolhido.
                if codigo == 0 {
                    eimprimirln!("vitral: {} saiu", self.apps[i].programa);
                } else {
                    eimprimirln!(
                        "vitral: {} terminou (código {codigo})",
                        self.apps[i].programa
                    );
                }
                self.remover(i);
            }
        }
    }
}
