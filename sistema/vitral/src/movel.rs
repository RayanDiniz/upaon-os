//! A Edição Móvel (Etapa 13): o `vitral` no celular.
//!
//! Em vez das janelas no trilho, um app por vez ocupa a tela inteira, entre
//! a barra de status (em cima: a hora, a rede e a bateria) e a barra de
//! gestos (embaixo: a pílula, que volta para a tela inicial, e o botão do
//! teclado na tela). A tela inicial mostra os apps do catálogo em grade e,
//! em cima deles, os apps abertos, com um "×" para fechar cada um.
//!
//! O `vitral` liga a Edição Móvel com `edicao = "movel"` em
//! `/config/edicao.toml`, ou com `edicao=movel` na linha de comando do
//! núcleo (a imagem do celular põe as duas coisas). Com `tablet` no lugar
//! de `movel`, liga a Edição Tablet (Etapa 14): o mesmo jeito, numa tela
//! grande, com dois apps lado a lado e o botão de dividir na barra de
//! gestos.
//!
//! Este módulo só sabe das medidas e do desenho; o resto (abrir, fechar e
//! mostrar os apps, mandar as teclas) fica no `vitral`.

use alloc::string::String;
use alloc::vec::Vec;

use libtela::letras::Estilo;
use libtela::tema::{self, px};
use libtela::{Retangulo, Superficie};

pub const ALTURA_STATUS: i32 = 28;
pub const ALTURA_GESTOS: i32 = 28;
const ALTURA_TECLA: i32 = 44;
const ESPACO_TECLA: i32 = 6;
/// A grade de ícones tem de 4 colunas (o celular) a 8 (o tablet deitado).
const COLUNAS_ICONES: (i32, i32) = (4, 8);
/// A largura de uma coluna da grade, para contar as colunas.
const LARGURA_COLUNA: i32 = 110;
/// A largura máxima de uma tecla comum e de uma linha de app aberto (no
/// tablet, para não ficarem enormes).
const TECLA_MAXIMA: i32 = 64;
const ABERTO_MAXIMO: i32 = 560;
/// A largura do divisor entre dois apps lado a lado, no tablet.
pub const LARGURA_DIVISOR: i32 = 12;
const LADO_ICONE: i32 = 60;
const ALTURA_ICONE: i32 = 92;
const ALTURA_ABERTO: i32 = 40;

/// O estado da Edição Móvel.
#[derive(Default)]
pub struct Movel {
    /// O app na tela (`None`: a tela inicial).
    pub app: Option<u32>,
    /// O teclado na tela está aberto.
    pub teclado: bool,
    /// A próxima letra sai maiúscula.
    pub maiusculas: bool,
    /// Suspenso pelo botão de energia: a tela apagada, sem toque.
    pub suspenso: bool,
    /// A Edição Tablet (Etapa 14): a tela grande, com dois apps lado a lado.
    pub tablet: bool,
    /// No tablet, o app do outro lado (à direita, ou embaixo com a tela em
    /// pé); `app` fica à esquerda (ou em cima).
    pub lado: Option<u32>,
    /// O app que espera o outro lado: a pessoa tocou em "dividir" e escolhe
    /// o segundo na tela inicial.
    pub esperando_lado: Option<u32>,
    /// Quanto da área fica com `app`, em porcento (33, 50 ou 67).
    pub divisao: i32,
    /// Onde o divisor está enquanto a pessoa o arrasta (em porcento).
    pub arrastando: Option<i32>,
}

/// Uma tecla do teclado na tela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeclaNaTela {
    Letra(char),
    Maiusculas,
    Apagar,
    Espaco,
    Enter,
    Esconder,
}

impl TeclaNaTela {
    fn rotulo(self, maiusculas: bool) -> String {
        match self {
            TeclaNaTela::Letra(c) if maiusculas => c.to_uppercase().collect(),
            TeclaNaTela::Letra(c) => c.into(),
            TeclaNaTela::Maiusculas => "⇧".into(),
            TeclaNaTela::Apagar => "⌫".into(),
            TeclaNaTela::Espaco => "espaço".into(),
            TeclaNaTela::Enter => "↵".into(),
            TeclaNaTela::Esconder => String::new(),
        }
    }

    /// O nome da tecla no registro (para os testes): a letra, ou uma
    /// palavra.
    pub fn nome(self) -> String {
        match self {
            TeclaNaTela::Letra(c) => c.into(),
            TeclaNaTela::Maiusculas => "maiusculas".into(),
            TeclaNaTela::Apagar => "apagar".into(),
            TeclaNaTela::Espaco => "espaco".into(),
            TeclaNaTela::Enter => "enter".into(),
            TeclaNaTela::Esconder => "esconder".into(),
        }
    }
}

/// A barra de status, em cima.
pub fn status(largura: i32) -> Retangulo {
    Retangulo::novo(0, 0, largura, px(ALTURA_STATUS))
}

/// A barra de gestos, embaixo.
pub fn gestos(largura: i32, altura: i32) -> Retangulo {
    Retangulo::novo(0, altura - px(ALTURA_GESTOS), largura, px(ALTURA_GESTOS))
}

/// A pílula no meio da barra de gestos: um toque (ou deslizar para cima)
/// volta para a tela inicial.
pub fn pilula(largura: i32, altura: i32) -> Retangulo {
    let g = gestos(largura, altura);
    let l = px(120);
    Retangulo::novo((largura - l) / 2, g.y, l, g.altura)
}

/// O botão do teclado, à direita na barra de gestos.
pub fn botao_teclado(largura: i32, altura: i32) -> Retangulo {
    let g = gestos(largura, altura);
    Retangulo::novo(largura - px(56), g.y, px(48), g.altura)
}

/// No tablet, o botão de dividir a tela, à esquerda na barra de gestos:
/// põe um segundo app ao lado do que está na tela, ou volta para um só.
pub fn botao_dividir(altura: i32) -> Retangulo {
    Retangulo::novo(px(8), altura - px(ALTURA_GESTOS), px(48), px(ALTURA_GESTOS))
}

/// Os dois lados da área do app no tablet e o divisor no meio: lado a lado
/// com a tela deitada, um em cima do outro com ela em pé. `divisao` é
/// quanto fica com o primeiro, em porcento.
pub fn lados(area: Retangulo, divisao: i32) -> (Retangulo, Retangulo, Retangulo) {
    let d = px(LARGURA_DIVISOR);
    if area.largura >= area.altura {
        let primeiro = (area.largura - d) * divisao / 100;
        (
            Retangulo::novo(area.x, area.y, primeiro, area.altura),
            Retangulo::novo(area.x + primeiro, area.y, d, area.altura),
            Retangulo::novo(
                area.x + primeiro + d,
                area.y,
                area.largura - primeiro - d,
                area.altura,
            ),
        )
    } else {
        let primeiro = (area.altura - d) * divisao / 100;
        (
            Retangulo::novo(area.x, area.y, area.largura, primeiro),
            Retangulo::novo(area.x, area.y + primeiro, area.largura, d),
            Retangulo::novo(
                area.x,
                area.y + primeiro + d,
                area.largura,
                area.altura - primeiro - d,
            ),
        )
    }
}

/// A divisão em porcento de um ponto (x, y) na área, pelo eixo do
/// divisor.
pub fn divisao_em(area: Retangulo, x: i32, y: i32) -> i32 {
    let d = px(LARGURA_DIVISOR);
    if area.largura >= area.altura {
        (x - area.x - d / 2) * 100 / (area.largura - d).max(1)
    } else {
        (y - area.y - d / 2) * 100 / (area.altura - d).max(1)
    }
}

/// Onde o divisor para quando a pessoa solta: perto das pontas, um app só
/// (`None`); no resto, a divisão mais perto entre 1/3, 1/2 e 2/3.
pub fn divisao_encaixada(divisao: i32) -> Option<i32> {
    match divisao {
        ..20 | 81.. => None,
        _ => [33, 50, 67].into_iter().min_by_key(|d| (d - divisao).abs()),
    }
}

/// Desenha o divisor: uma faixa com uma alça no meio (na cor de destaque
/// enquanto a pessoa arrasta).
pub fn desenhar_divisor(
    vista: &mut Superficie,
    divisor: Retangulo,
    arrastando: bool,
    nativa: impl Fn(u32) -> u32,
    ox: i32,
    oy: i32,
) {
    let t = tema::atual();
    vista.preencher(
        Retangulo::novo(
            divisor.x + ox,
            divisor.y + oy,
            divisor.largura,
            divisor.altura,
        ),
        nativa(t.fundo_base),
    );
    let (cx, cy) = divisor.centro();
    let (l, a) = if divisor.altura >= divisor.largura {
        (px(4), px(48))
    } else {
        (px(48), px(4))
    };
    let alca = Retangulo::novo(cx - l / 2 + ox, cy - a / 2 + oy, l, a);
    let cor = if arrastando {
        t.destaque
    } else {
        t.texto_suave
    };
    vista.arredondado(alca, px(2), nativa(cor), false);
}

/// As linhas do teclado, de cima para baixo.
fn linhas() -> [Vec<TeclaNaTela>; 5] {
    let letras = |s: &str| s.chars().map(TeclaNaTela::Letra).collect::<Vec<_>>();
    let mut terceira = Vec::new();
    terceira.push(TeclaNaTela::Maiusculas);
    terceira.extend(letras("zxcvbnm"));
    terceira.push(TeclaNaTela::Apagar);
    [
        letras("1234567890"),
        letras("qwertyuiop"),
        letras("asdfghjklç"),
        terceira,
        alloc::vec![
            TeclaNaTela::Esconder,
            TeclaNaTela::Letra(','),
            TeclaNaTela::Espaco,
            TeclaNaTela::Letra('.'),
            TeclaNaTela::Enter,
        ],
    ]
}

/// A altura do teclado na tela.
pub fn altura_teclado() -> i32 {
    5 * px(ALTURA_TECLA) + 6 * px(ESPACO_TECLA)
}

/// O teclado, logo acima da barra de gestos.
pub fn area_teclado(largura: i32, altura: i32) -> Retangulo {
    let a = altura_teclado();
    Retangulo::novo(0, altura - px(ALTURA_GESTOS) - a, largura, a)
}

/// Cada tecla e o lugar dela.
pub fn teclas(largura: i32, altura: i32) -> Vec<(TeclaNaTela, Retangulo)> {
    let area = area_teclado(largura, altura);
    let espaco = px(ESPACO_TECLA);
    let alta = px(ALTURA_TECLA);
    // Uma tecla comum: a largura de dez teclas por linha.
    let comum = ((largura - 11 * espaco) / 10).min(px(TECLA_MAXIMA));
    let mut lista = Vec::new();
    for (n, linha) in linhas().into_iter().enumerate() {
        let y = area.y + espaco + n as i32 * (alta + espaco);
        let largura_de = |t: TeclaNaTela| match t {
            TeclaNaTela::Espaco => comum * 5 + espaco * 4,
            TeclaNaTela::Maiusculas | TeclaNaTela::Apagar => comum + comum / 2,
            TeclaNaTela::Esconder | TeclaNaTela::Enter => comum + comum / 2,
            TeclaNaTela::Letra(_) => comum,
        };
        let total: i32 =
            linha.iter().map(|&t| largura_de(t)).sum::<i32>() + (linha.len() as i32 - 1) * espaco;
        let mut x = (largura - total) / 2;
        for t in linha {
            let l = largura_de(t);
            lista.push((t, Retangulo::novo(x, y, l, alta)));
            x += l + espaco;
        }
    }
    lista
}

/// O lugar de cada app aberto (uma linha em cima da grade) e o "×" dele.
pub fn abertos(largura: i32, quantos: usize) -> Vec<(Retangulo, Retangulo)> {
    let margem = px(16);
    let topo = px(ALTURA_STATUS) + px(40);
    let comprimento = (largura - 2 * margem).min(px(ABERTO_MAXIMO));
    (0..quantos)
        .map(|i| {
            let linha = Retangulo::novo(
                (largura - comprimento) / 2,
                topo + i as i32 * (px(ALTURA_ABERTO) + px(8)),
                comprimento,
                px(ALTURA_ABERTO),
            );
            let fechar = Retangulo::novo(
                linha.x + linha.largura - px(ALTURA_ABERTO),
                linha.y,
                px(ALTURA_ABERTO),
                px(ALTURA_ABERTO),
            );
            (linha, fechar)
        })
        .collect()
}

/// O lugar de cada ícone da grade de apps, abaixo dos abertos.
pub fn icones(largura: i32, abertos: usize, quantos: usize) -> Vec<Retangulo> {
    let topo = px(ALTURA_STATUS)
        + px(40)
        + abertos as i32 * (px(ALTURA_ABERTO) + px(8))
        + if abertos > 0 { px(32) } else { 0 };
    let colunas = (largura / px(LARGURA_COLUNA)).clamp(COLUNAS_ICONES.0, COLUNAS_ICONES.1);
    let celula = largura / colunas;
    (0..quantos)
        .map(|i| {
            let (c, l) = (i as i32 % colunas, i as i32 / colunas);
            Retangulo::novo(
                c * celula,
                topo + l * px(ALTURA_ICONE),
                celula,
                px(ALTURA_ICONE),
            )
        })
        .collect()
}

/// A cor do ícone de um app (do nome, para cada um ter a sua).
fn cor_do_icone(nome: &str) -> u32 {
    const CORES: [u32; 6] = [0x2566c8, 0x1f9d8a, 0xd9822b, 0x8a4fd1, 0xc8484f, 0x3c8d3f];
    let soma: u32 = nome.bytes().map(u32::from).sum();
    CORES[(soma as usize) % CORES.len()]
}

fn largura_do_texto(texto: &str, tamanho: f32, estilo: Estilo) -> i32 {
    libtela::letras::medir(texto, tamanho * tema::fator(), estilo).map_or(0, |l| l as i32)
}

/// Desenha a barra de status: a hora no meio e a bateria à direita.
pub fn desenhar_status(
    vista: &mut Superficie,
    largura: i32,
    hora: &str,
    bateria: Option<u32>,
    nativa: impl Fn(u32) -> u32,
    ox: i32,
    oy: i32,
) {
    let t = tema::atual();
    let q = status(largura);
    vista.preencher(
        Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura),
        nativa(t.barra),
    );
    let tamanho = 13.0;
    let l = largura_do_texto(hora, tamanho, Estilo::Titulo);
    vista.escrever(
        hora,
        px(16) + ox,
        px(7) + oy,
        tamanho,
        Estilo::Titulo,
        nativa(t.texto),
    );
    let _ = l;
    // A bateria: o contorno, a carga e a porcentagem (ou "—" sem bateria).
    let corpo = Retangulo::novo(largura - px(44) + ox, px(9) + oy, px(24), px(11));
    vista.preencher(corpo, nativa(t.texto));
    vista.preencher(corpo.dentro(px(1)), nativa(t.barra));
    vista.preencher(
        Retangulo::novo(corpo.x + corpo.largura, corpo.y + px(3), px(2), px(5)),
        nativa(t.texto),
    );
    let texto = match bateria {
        Some(p) => {
            let cheio = (corpo.largura - px(4)) * p.min(100) as i32 / 100;
            vista.preencher(
                Retangulo::novo(
                    corpo.x + px(2),
                    corpo.y + px(2),
                    cheio,
                    corpo.altura - px(4),
                ),
                nativa(t.texto),
            );
            alloc::format!("{p}%")
        }
        None => "—".into(),
    };
    let l = largura_do_texto(&texto, 12.0, Estilo::Normal);
    vista.escrever(
        &texto,
        corpo.x - px(6) - l,
        px(8) + oy,
        12.0,
        Estilo::Normal,
        nativa(t.texto),
    );
}

/// Desenha a barra de gestos: a pílula e o botão do teclado.
pub fn desenhar_gestos(
    vista: &mut Superficie,
    largura: i32,
    altura: i32,
    (teclado, dividir): (Option<bool>, Option<bool>),
    nativa: impl Fn(u32) -> u32,
    ox: i32,
    oy: i32,
) {
    let t = tema::atual();
    let g = gestos(largura, altura);
    vista.preencher(
        Retangulo::novo(g.x + ox, g.y + oy, g.largura, g.altura),
        nativa(t.barra),
    );
    let p = pilula(largura, altura);
    let traco = Retangulo::novo(
        p.x + px(10) + ox,
        p.y + p.altura / 2 - px(3) + oy,
        p.largura - px(20),
        px(6),
    );
    vista.arredondado(traco, px(3), nativa(t.texto), false);
    // No tablet, o botão de dividir: dois retângulos lado a lado (o da
    // direita cheio quando há dois apps na tela).
    if let Some(dividida) = dividir {
        let b = botao_dividir(altura);
        let cor = nativa(if dividida { t.destaque } else { t.texto_suave });
        let (cx, cy) = b.centro();
        let esquerdo = Retangulo::novo(cx - px(12) + ox, cy - px(8) + oy, px(11), px(16));
        let direito = Retangulo::novo(cx + px(1) + ox, cy - px(8) + oy, px(11), px(16));
        vista.arredondado(esquerdo, px(2), cor, false);
        vista.arredondado(esquerdo.dentro(px(2)), px(1), nativa(t.barra), false);
        vista.arredondado(direito, px(2), cor, false);
        if !dividida {
            vista.arredondado(direito.dentro(px(2)), px(1), nativa(t.barra), false);
        }
    }
    // Sem o botão do teclado (`None`) com o teclado acoplável ligado.
    let Some(teclado) = teclado else {
        return;
    };
    let b = botao_teclado(largura, altura);
    let cor = if teclado { t.destaque } else { t.texto_suave };
    // Um teclado pequeno: um retângulo com três fileiras de pontos.
    let caixa = Retangulo::novo(
        b.x + b.largura / 2 - px(12) + ox,
        b.y + b.altura / 2 - px(8) + oy,
        px(24),
        px(16),
    );
    vista.arredondado(caixa, px(3), nativa(cor), false);
    vista.arredondado(caixa.dentro(px(2)), px(2), nativa(t.barra), false);
    for linha in 0..3 {
        for coluna in 0..4 {
            let ponto = Retangulo::novo(
                caixa.x + px(4) + coluna * px(5),
                caixa.y + px(4) + linha * px(3),
                px(2),
                px(2),
            );
            vista.preencher(ponto, nativa(cor));
        }
    }
}

/// Desenha o teclado na tela.
pub fn desenhar_teclado(
    vista: &mut Superficie,
    largura: i32,
    altura: i32,
    maiusculas: bool,
    nativa: impl Fn(u32) -> u32,
    ox: i32,
    oy: i32,
) {
    let t = tema::atual();
    let area = area_teclado(largura, altura);
    vista.preencher(
        Retangulo::novo(area.x + ox, area.y + oy, area.largura, area.altura),
        nativa(t.titulo),
    );
    for (tecla, q) in teclas(largura, altura) {
        let especial = !matches!(tecla, TeclaNaTela::Letra(_) | TeclaNaTela::Espaco);
        let ligada = tecla == TeclaNaTela::Maiusculas && maiusculas;
        let fundo = if ligada {
            t.destaque
        } else if especial {
            t.controle_forte
        } else {
            t.elevada
        };
        let letra = if ligada { t.sobre_destaque } else { t.texto };
        let q = Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        vista.arredondado(q, px(6), nativa(fundo), false);
        if tecla == TeclaNaTela::Esconder {
            // Uma seta para baixo: o teclado desce.
            let (cx, cy) = q.centro();
            let cor = nativa(letra);
            for d in 0..=px(7) {
                for g in 0..px(2) {
                    vista.pintar(cx - px(7) + d, cy - px(3) + d + g, cor);
                    vista.pintar(cx + px(7) - d, cy - px(3) + d + g, cor);
                }
            }
            continue;
        }
        let rotulo = tecla.rotulo(maiusculas);
        let tamanho = if tecla == TeclaNaTela::Espaco {
            13.0
        } else {
            17.0
        };
        let l = largura_do_texto(&rotulo, tamanho, Estilo::Normal);
        vista.escrever(
            &rotulo,
            q.x + (q.largura - l) / 2,
            q.y + (q.altura - px(tamanho as i32 + 4)) / 2,
            tamanho,
            Estilo::Normal,
            nativa(letra),
        );
    }
}

/// Desenha a tela inicial: o título, os apps abertos e a grade de ícones.
pub fn desenhar_inicio(
    vista: &mut Superficie,
    largura: i32,
    abertos_nomes: &[String],
    apps: &[String],
    nativa: impl Fn(u32) -> u32,
    ox: i32,
    oy: i32,
) {
    let t = tema::atual();
    if !abertos_nomes.is_empty() {
        vista.escrever(
            "Abertos",
            px(16) + ox,
            px(ALTURA_STATUS) + px(12) + oy,
            13.0,
            Estilo::Titulo,
            nativa(t.texto_suave),
        );
    }
    for (nome, (linha, fechar)) in abertos_nomes
        .iter()
        .zip(abertos(largura, abertos_nomes.len()))
    {
        let q = Retangulo::novo(linha.x + ox, linha.y + oy, linha.largura, linha.altura);
        vista.arredondado(q, px(10), nativa(t.elevada), false);
        vista.escrever(
            nome,
            q.x + px(14),
            q.y + px(11),
            15.0,
            Estilo::Normal,
            nativa(t.texto),
        );
        let (cx, cy) = fechar.centro();
        let cor = nativa(t.texto_suave);
        for d in -px(6)..=px(6) {
            for g in 0..px(2) {
                vista.pintar(cx + d + g + ox, cy + d + oy, cor);
                vista.pintar(cx + d + g + ox, cy - d + oy, cor);
            }
        }
    }
    let topo_grade = icones(largura, abertos_nomes.len(), 1)
        .first()
        .map_or(0, |q| q.y);
    if !abertos_nomes.is_empty() {
        vista.escrever(
            "Apps",
            px(16) + ox,
            topo_grade - px(26) + oy,
            13.0,
            Estilo::Titulo,
            nativa(t.texto_suave),
        );
    }
    for (nome, celula) in apps
        .iter()
        .zip(icones(largura, abertos_nomes.len(), apps.len()))
    {
        let lado = px(LADO_ICONE);
        let icone = Retangulo::novo(
            celula.x + (celula.largura - lado) / 2 + ox,
            celula.y + px(4) + oy,
            lado,
            lado,
        );
        vista.arredondado(icone, px(16), nativa(cor_do_icone(nome)), false);
        let inicial: String = nome.chars().take(1).collect();
        let l = largura_do_texto(&inicial, 26.0, Estilo::Titulo);
        vista.escrever(
            &inicial,
            icone.x + (lado - l) / 2,
            icone.y + px(14),
            26.0,
            Estilo::Titulo,
            nativa(0xffffff),
        );
        let l = largura_do_texto(nome, 12.0, Estilo::Normal);
        vista.escrever(
            nome,
            celula.x + (celula.largura - l) / 2 + ox,
            icone.y - oy + lado + px(6) + oy,
            12.0,
            Estilo::Normal,
            nativa(t.texto),
        );
    }
}
