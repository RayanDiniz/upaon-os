//! Os temas claro e escuro (Etapa 12e), com as cores do documento do Ilhas
//! e Trilho ([documento 21](../../../docs/21-ilhas-e-trilho.md)): o
//! azul-maré como a cor de destaque padrão (a pessoa escolhe outra nas
//! Configurações, Etapa 15b), e, no escuro, a elevação mostrada pelo fundo
//! mais claro, sem preto nem branco puros.
//!
//! O `vitral` escolhe o tema e avisa os apps (`Mensagem::Tema`); a `Janela`
//! troca o tema atual na hora e o app recebe `Evento::Tema` para desenhar
//! tudo de novo. As cores próprias de um app (o vermelho da calculadora,
//! por exemplo) continuam com ele: o tema cuida das superfícies, do texto e
//! do foco.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// As cores de um tema, todas `0x00RRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tema {
    pub escuro: bool,
    /// O fundo da tela, num degradê do topo para a base.
    pub fundo_topo: u32,
    pub fundo_base: u32,
    /// A superfície das janelas.
    pub superficie: u32,
    /// Um nível acima da janela: painéis, menus, notificações.
    pub elevada: u32,
    /// Botões e teclas.
    pub controle: u32,
    /// Um controle em destaque leve (uma tecla de operação, um item
    /// escolhido num menu).
    pub controle_forte: u32,
    /// O fundo dos campos de texto.
    pub campo: u32,
    pub texto: u32,
    pub texto_suave: u32,
    /// Texto de algo desligado ou minimizado.
    pub texto_apagado: u32,
    pub borda: u32,
    pub borda_foco: u32,
    /// O azul-maré: foco, seleção e botão principal.
    pub destaque: u32,
    /// O texto em cima do destaque.
    pub sobre_destaque: u32,
    /// O vermelho da marca ZinidTech (o ponto do "Upaon.").
    pub marca: u32,
    /// Erros e o botão de fechar.
    pub perigo: u32,
    pub perigo_fundo: u32,
    /// A barra de baixo, com a opacidade (0 a 255): o que está atrás
    /// aparece um pouco.
    pub barra: u32,
    pub barra_opacidade: u32,
    /// A barra de título de uma janela fora de foco e em foco.
    pub titulo: u32,
    pub titulo_foco: u32,
    /// Opacidade dos menus, da busca e das notificações (0 a 255).
    pub flutuante_opacidade: u32,
}

/// O tema escuro.
pub const ESCURO: Tema = Tema {
    escuro: true,
    fundo_topo: 0x191c21,
    fundo_base: 0x101216,
    superficie: 0x1e2126,
    elevada: 0x262a30,
    controle: 0x2b2f36,
    controle_forte: 0x353a42,
    campo: 0x15171b,
    texto: 0xe4e7eb,
    texto_suave: 0x9aa2ad,
    texto_apagado: 0x6b727c,
    borda: 0x2e333a,
    borda_foco: 0x454b55,
    destaque: 0x5a9bf0,
    sobre_destaque: 0x0f1722,
    marca: 0xe32636,
    perigo: 0xf07a84,
    perigo_fundo: 0x3e2228,
    barra: 0x111317,
    barra_opacidade: 222,
    titulo: 0x1b1e23,
    titulo_foco: 0x2a2e35,
    flutuante_opacidade: 236,
};

/// O tema claro, o padrão (decisão do Rayan em 30/12/2026).
pub const CLARO: Tema = Tema {
    escuro: false,
    fundo_topo: 0xf3f5f7,
    fundo_base: 0xe6e9ed,
    superficie: 0xfafbfc,
    elevada: 0xffffff,
    controle: 0xedeff2,
    controle_forte: 0xe1e5ea,
    campo: 0xffffff,
    texto: 0x1a1d22,
    texto_suave: 0x5b626c,
    texto_apagado: 0x9aa0a8,
    borda: 0xd8dce1,
    borda_foco: 0xb3bac3,
    destaque: 0x2566c8,
    sobre_destaque: 0xffffff,
    marca: 0xe32636,
    perigo: 0xc62835,
    perigo_fundo: 0xf9dadd,
    barra: 0xf5f6f8,
    barra_opacidade: 214,
    titulo: 0xf1f3f5,
    titulo_foco: 0xe6e9ed,
    flutuante_opacidade: 232,
};

/// Uma cor de destaque que a pessoa pode escolher (Etapa 15b, pedido do
/// Rayan): a do foco, da seleção, dos botões principais e da listra da
/// janela em foco, num tom para o tema claro e outro para o escuro, com o
/// texto que vai em cima de cada um.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CorDeDestaque {
    /// O nome no arquivo de configuração e no registro.
    pub nome: &'static str,
    /// O nome que a pessoa vê.
    pub rotulo: &'static str,
    pub claro: u32,
    pub sobre_claro: u32,
    pub escuro: u32,
    pub sobre_escuro: u32,
}

/// As cores de destaque, a primeira (o azul-maré) é o padrão. No claro,
/// todas têm contraste de pelo menos 4,5:1 com o texto branco em cima.
pub const DESTAQUES: [CorDeDestaque; 6] = [
    CorDeDestaque {
        nome: "mare",
        rotulo: "Maré",
        claro: 0x2566c8,
        sobre_claro: 0xffffff,
        escuro: 0x5a9bf0,
        sobre_escuro: 0x0f1722,
    },
    CorDeDestaque {
        nome: "zinidtech",
        rotulo: "ZinidTech",
        claro: 0xc81e2c,
        sobre_claro: 0xffffff,
        escuro: 0xf0606c,
        sobre_escuro: 0x230b0e,
    },
    CorDeDestaque {
        nome: "roxo",
        rotulo: "Roxo",
        claro: 0x7438cc,
        sobre_claro: 0xffffff,
        escuro: 0xac8cf5,
        sobre_escuro: 0x170f26,
    },
    CorDeDestaque {
        nome: "laranja",
        rotulo: "Laranja",
        claro: 0xb45000,
        sobre_claro: 0xffffff,
        escuro: 0xf29a4a,
        sobre_escuro: 0x24140a,
    },
    CorDeDestaque {
        nome: "verde",
        rotulo: "Verde",
        claro: 0x1c7a48,
        sobre_claro: 0xffffff,
        escuro: 0x4cc38a,
        sobre_escuro: 0x0a1f14,
    },
    CorDeDestaque {
        nome: "rosa",
        rotulo: "Rosa",
        claro: 0xb8276f,
        sobre_claro: 0xffffff,
        escuro: 0xf07ab3,
        sobre_escuro: 0x260d19,
    },
];

const fn com_destaque(base: Tema, cor: u32, sobre: u32) -> Tema {
    let mut t = base;
    t.destaque = cor;
    t.sobre_destaque = sobre;
    t
}

/// Cada tema com cada cor de destaque: `TEMAS[cor][escuro]`.
static TEMAS: [[Tema; 2]; DESTAQUES.len()] = {
    let mut temas = [[CLARO, ESCURO]; DESTAQUES.len()];
    let mut i = 0;
    while i < DESTAQUES.len() {
        let d = DESTAQUES[i];
        temas[i] = [
            com_destaque(CLARO, d.claro, d.sobre_claro),
            com_destaque(ESCURO, d.escuro, d.sobre_escuro),
        ];
        i += 1;
    }
    temas
};

static DESTAQUE_EM_USO: AtomicU32 = AtomicU32::new(0);

/// A cor de destaque em uso (o número em [`DESTAQUES`]).
pub fn destaque() -> u32 {
    DESTAQUE_EM_USO.load(Ordering::Relaxed)
}

/// Troca a cor de destaque deste programa (um número fora da lista vira o
/// azul-maré). Devolve se mudou.
pub fn mudar_destaque(n: u32) -> bool {
    let n = if (n as usize) < DESTAQUES.len() { n } else { 0 };
    DESTAQUE_EM_USO.swap(n, Ordering::Relaxed) != n
}

/// O número da cor de destaque pelo nome dela (`"roxo"`).
pub fn destaque_pelo_nome(nome: &str) -> Option<u32> {
    DESTAQUES
        .iter()
        .position(|d| d.nome == nome)
        .map(|n| n as u32)
}

/// O tema claro ou o escuro com a cor de destaque em uso (para as
/// prévias das Configurações).
pub fn com_o_destaque(escuro: bool) -> &'static Tema {
    &TEMAS[destaque() as usize][escuro as usize]
}

static ESCURO_EM_USO: AtomicBool = AtomicBool::new(false);

static ESCALA_EM_USO: AtomicU32 = AtomicU32::new(100);

/// As escalas da interface, em porcento (Etapa 12e).
pub const ESCALAS: [u32; 5] = [100, 125, 150, 175, 200];

/// A escala da interface em uso neste programa, em porcento (100 a 200).
/// O `vitral` manda junto com o tema; o texto já sai na escala, e o app
/// passa as medidas dele por [`px`].
pub fn escala() -> u32 {
    ESCALA_EM_USO.load(Ordering::Relaxed)
}

/// Troca a escala deste programa (presa entre 100 e 200). Devolve se mudou.
pub fn mudar_escala(porcento: u32) -> bool {
    let porcento = porcento.clamp(100, 200);
    ESCALA_EM_USO.swap(porcento, Ordering::Relaxed) != porcento
}

/// Uma medida de pontos a 100% na escala de agora: `px(40)` dá 60 a 150%.
pub fn px(v: i32) -> i32 {
    let e = escala() as i32;
    if v >= 0 {
        (v * e + 50) / 100
    } else {
        -((-v * e + 50) / 100)
    }
}

static TELA: AtomicU32 = AtomicU32::new(0);

/// A resolução da tela, como o `vitral` avisou (0 x 0 se ainda não).
pub fn tela() -> (u32, u32) {
    let t = TELA.load(Ordering::Relaxed);
    (t >> 16, t & 0xffff)
}

/// Guarda a resolução da tela. Devolve se mudou.
pub fn mudar_tela(largura: u32, altura: u32) -> bool {
    let t = (largura.min(0xffff) << 16) | altura.min(0xffff);
    TELA.swap(t, Ordering::Relaxed) != t
}

/// A escala como fração (1.0 a 2.0), para os tamanhos das letras.
pub fn fator() -> f32 {
    escala() as f32 / 100.0
}

/// O tema em uso neste programa.
pub fn atual() -> &'static Tema {
    com_o_destaque(ESCURO_EM_USO.load(Ordering::Relaxed))
}

/// Troca o tema deste programa. Devolve se mudou.
pub fn mudar(escuro: bool) -> bool {
    ESCURO_EM_USO.swap(escuro, Ordering::Relaxed) != escuro
}

/// O nome do tema, como na busca e no arquivo de configuração.
pub fn nome(escuro: bool) -> &'static str {
    if escuro { "escuro" } else { "claro" }
}
