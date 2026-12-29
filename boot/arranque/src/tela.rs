//! A tela da ZinidTech no gerenciador de boot: o mesmo desenho da abertura
//! do núcleo ("Upaon." com o ponto vermelho e "ZinidTech" embaixo), e o
//! menu das gerações por baixo.

use font8x8::legacy::{BASIC_LEGACY, LATIN_LEGACY};

use crate::limine::Tela;

const FUNDO: u32 = 0x101114;
const BRANCO: u32 = 0xFFFFFF;
const CINZA: u32 = 0xA1A1AA;
const VERMELHO: u32 = 0xE32636;
const MARGEM: usize = 16;
const ESCALA: usize = 2;

fn desenho(c: char) -> [u8; 8] {
    let codigo = c as u32;
    match codigo {
        0x20..=0x7E => BASIC_LEGACY[codigo as usize],
        0xA0..=0xFF => LATIN_LEGACY[(codigo - 0xA0) as usize],
        _ => BASIC_LEGACY[b'?' as usize],
    }
}

pub struct Pintor<'a> {
    tela: &'a Tela,
}

impl<'a> Pintor<'a> {
    pub fn novo(tela: &'a Tela) -> Pintor<'a> {
        Pintor { tela }
    }

    fn cor(&self, rgb: u32) -> u32 {
        let [_, r, g, b] = rgb.to_be_bytes();
        let [vermelho, verde, azul] = self.tela.cores;
        (r as u32) << vermelho.1 | (g as u32) << verde.1 | (b as u32) << azul.1
    }

    fn retangulo(&self, x: usize, y: usize, l: usize, a: usize, rgb: u32) {
        let cor = self.cor(rgb);
        let (largura, altura) = (self.tela.largura as usize, self.tela.altura as usize);
        for linha in y..(y + a).min(altura) {
            let base = self.tela.fisico as usize + linha * self.tela.linha as usize;
            for coluna in x..(x + l).min(largura) {
                // SEGURANÇA: dentro da tela que o UEFI entregou.
                unsafe { ((base + coluna * 4) as *mut u32).write_volatile(cor) };
            }
        }
    }

    fn texto(&self, texto: &str, x: usize, y: usize, escala: usize, rgb: u32) {
        for (i, c) in texto.chars().enumerate() {
            let desenho = desenho(c);
            let xl = x + i * 8 * escala;
            for (linha, bits) in desenho.iter().enumerate() {
                for coluna in 0..8 {
                    if bits & (1 << coluna) != 0 {
                        self.retangulo(
                            xl + coluna * escala,
                            y + linha * escala,
                            escala,
                            escala,
                            rgb,
                        );
                    }
                }
            }
        }
    }

    /// Desenha a abertura e devolve onde o menu começa.
    pub fn abertura(&self) -> usize {
        let (largura, altura) = (self.tela.largura as usize, self.tela.altura as usize);
        self.retangulo(0, 0, largura, altura, FUNDO);
        let escala = if largura >= 1024 { 8 } else { 5 };
        let (x, y) = (MARGEM * 2, MARGEM * 2);
        self.texto("Upaon", x, y, escala, BRANCO);
        let lado = escala * 2;
        self.retangulo(
            x + 5 * 8 * escala + escala,
            y + 6 * escala,
            lado,
            lado,
            VERMELHO,
        );
        let y_sub = y + 8 * escala + MARGEM;
        self.texto("ZinidTech", x, y_sub, ESCALA, CINZA);
        let y_linha = y_sub + 8 * ESCALA + MARGEM;
        self.retangulo(x, y_linha, largura.saturating_sub(4 * MARGEM), 2, VERMELHO);
        y_linha + MARGEM
    }

    /// Com a tela só de cópia, manda o desenho para ela pelo `Blt` do UEFI.
    pub fn mostrar(&self) {
        use uefi::boot;
        use uefi::proto::console::gop::{BltOp, BltPixel, BltRegion, GraphicsOutput};
        if !self.tela.copia {
            return;
        }
        let Ok(h) = boot::get_handle_for_protocol::<GraphicsOutput>() else {
            return;
        };
        let Ok(mut gop) = boot::open_protocol_exclusive::<GraphicsOutput>(h) else {
            return;
        };
        let (largura, altura) = (self.tela.largura as usize, self.tela.altura as usize);
        // SEGURANÇA: a cópia tem largura x altura pontos de 4 bytes no
        // formato do `Blt` (azul, verde, vermelho, sem uso).
        let pontos = unsafe {
            core::slice::from_raw_parts(self.tela.fisico as *const BltPixel, largura * altura)
        };
        let _ = gop.blt(BltOp::BufferToVideo {
            buffer: pontos,
            src: BltRegion::Full,
            dest: (0, 0),
            dims: (largura, altura),
        });
    }

    /// Uma linha de andamento (`n` a partir de 0) na parte de baixo da
    /// tela, depois da escolha no menu: quem olha a tela vê até onde o
    /// gerenciador de boot chegou, mesmo sem a serial.
    pub fn passo(&self, n: usize, texto: &str) {
        let (largura, altura) = (self.tela.largura as usize, self.tela.altura as usize);
        let altura_linha = 12;
        let topo = altura.saturating_sub(MARGEM * 2 + altura_linha * 20);
        let y = topo + n * altura_linha;
        if y + altura_linha > altura {
            return;
        }
        self.retangulo(0, y, largura, altura_linha, FUNDO);
        self.texto(texto, MARGEM * 2, y, 1, CINZA);
        self.mostrar();
    }

    /// O menu: uma linha por entrada, a escolhida marcada em vermelho.
    /// `linhas_antes`: quantas entradas o menu tinha antes (o submenu pode
    /// ter mais), para apagar todas.
    pub fn menu(
        &self,
        topo: usize,
        itens: &[&str],
        escolhido: usize,
        rodape: &str,
        linhas_antes: usize,
    ) {
        let largura = self.tela.largura as usize;
        let altura_linha = 8 * ESCALA + 8;
        let x = MARGEM * 2;
        let linhas = itens.len().max(linhas_antes);
        self.retangulo(0, topo, largura, altura_linha * (linhas + 3), FUNDO);
        for (i, item) in itens.iter().enumerate() {
            let y = topo + i * altura_linha;
            if i == escolhido {
                self.retangulo(x, y + 2, 6, 8 * ESCALA - 4, VERMELHO);
                self.texto(item, x + 16, y, ESCALA, BRANCO);
            } else {
                self.texto(item, x + 16, y, ESCALA, CINZA);
            }
        }
        self.texto(rodape, x, topo + (itens.len() + 1) * altura_linha, 1, CINZA);
    }
}
