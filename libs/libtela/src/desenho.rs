//! Desenho no processador: uma superfície de pontos de 32 bits no formato
//! `0x00RRGGBB`, com retângulos, cantos arredondados e texto.
//!
//! Desde a Etapa 12e, o texto sai com as fontes do pacote `fontes` (a
//! Inter na interface e a JetBrains Mono no Terminal), pelo módulo
//! [`letras`](crate::letras). Sem o pacote, volta para a fonte de 8x8
//! pontos do núcleo (crate `font8x8`), ampliada com suavização.

use font8x8::legacy::{BASIC_LEGACY, LATIN_LEGACY};

/// As cores da marca ZinidTech, as mesmas da calculadora na web.
pub mod cor {
    pub const FUNDO: u32 = 0x101114;
    pub const PAINEL: u32 = 0x17181d;
    pub const TECLA: u32 = 0x22232a;
    pub const TECLA_SINAL: u32 = 0x2c2d35;
    pub const BORDA: u32 = 0x24252c;
    pub const VERMELHO: u32 = 0xe32636;
    pub const BRANCO: u32 = 0xffffff;
    pub const CINZA: u32 = 0xa1a1aa;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Retangulo {
    pub x: i32,
    pub y: i32,
    pub largura: i32,
    pub altura: i32,
}

impl Retangulo {
    pub const fn novo(x: i32, y: i32, largura: i32, altura: i32) -> Self {
        Self {
            x,
            y,
            largura,
            altura,
        }
    }

    pub fn contem(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.largura && y < self.y + self.altura
    }

    pub fn centro(&self) -> (i32, i32) {
        (self.x + self.largura / 2, self.y + self.altura / 2)
    }

    /// O retângulo encolhido `n` pontos de cada lado.
    pub fn dentro(&self, n: i32) -> Self {
        Self::novo(
            self.x + n,
            self.y + n,
            (self.largura - 2 * n).max(0),
            (self.altura - 2 * n).max(0),
        )
    }
}

/// Mistura `frente` sobre `fundo` com a cobertura `alfa` (0 a 255).
pub fn misturar(fundo: u32, frente: u32, alfa: u32) -> u32 {
    let canal = |desloc: u32| {
        let a = (fundo >> desloc) & 0xff;
        let b = (frente >> desloc) & 0xff;
        ((a * (255 - alfa) + b * alfa) / 255) << desloc
    };
    canal(16) | canal(8) | canal(0)
}

/// Quanto do ponto (x, y) cai dentro do retângulo de cantos arredondados,
/// de 0 a 16 (4 x 4 amostras nos cantos).
pub fn cobertura(r: Retangulo, raio: i32, x: i32, y: i32) -> u32 {
    if x < r.x || y < r.y || x >= r.x + r.largura || y >= r.y + r.altura {
        return 0;
    }
    let raio = raio.min(r.largura / 2).min(r.altura / 2).max(0);
    let esquerda = x < r.x + raio;
    let direita = x >= r.x + r.largura - raio;
    let em_cima = y < r.y + raio;
    let embaixo = y >= r.y + r.altura - raio;
    if !((esquerda || direita) && (em_cima || embaixo)) {
        return 16;
    }
    let cx = if esquerda {
        r.x + raio
    } else {
        r.x + r.largura - raio
    } as f32;
    let cy = if em_cima {
        r.y + raio
    } else {
        r.y + r.altura - raio
    } as f32;
    let raio = raio as f32;
    let mut dentro = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let ax = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
            let ay = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
            if ax * ax + ay * ay <= raio * raio {
                dentro += 1;
            }
        }
    }
    dentro
}

/// Uma imagem para desenhar: a janela de um app ou a tela do `vitral`.
pub struct Superficie {
    pontos: *mut u32,
    pub largura: i32,
    pub altura: i32,
    /// Pontos de uma linha para a próxima.
    passo: i32,
}

impl Superficie {
    /// # Segurança
    /// `pontos` aponta para `passo * altura` pontos que só esta superfície
    /// escreve enquanto existir.
    pub unsafe fn nova(pontos: *mut u32, largura: i32, altura: i32, passo: i32) -> Self {
        Self {
            pontos,
            largura,
            altura,
            passo,
        }
    }

    pub fn ponto(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.largura || y >= self.altura {
            return 0;
        }
        // SEGURANÇA: dentro da superfície (ver `nova`).
        unsafe {
            self.pontos
                .add((y * self.passo + x) as usize)
                .read_volatile()
        }
    }

    pub fn pintar(&mut self, x: i32, y: i32, cor: u32) {
        if x < 0 || y < 0 || x >= self.largura || y >= self.altura {
            return;
        }
        // SEGURANÇA: dentro da superfície (ver `nova`).
        unsafe {
            self.pontos
                .add((y * self.passo + x) as usize)
                .write_volatile(cor)
        }
    }

    /// Pinta com cobertura parcial (0 a 255), misturando com o que já há.
    pub fn misturar(&mut self, x: i32, y: i32, cor: u32, alfa: u32) {
        if alfa == 0 {
            return;
        }
        let nova = if alfa >= 255 {
            cor
        } else {
            misturar(self.ponto(x, y), cor, alfa)
        };
        self.pintar(x, y, nova);
    }

    pub fn preencher(&mut self, r: Retangulo, cor: u32) {
        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let x1 = (r.x + r.largura).min(self.largura);
        let y1 = (r.y + r.altura).min(self.altura);
        for y in y0..y1 {
            for x in x0..x1 {
                self.pintar(x, y, cor);
            }
        }
    }

    /// Põe a cor sobre o retângulo com a opacidade (0 a 255): o que está
    /// embaixo aparece um pouco (a transparência simples da Etapa 12e).
    pub fn preencher_translucido(&mut self, r: Retangulo, cor: u32, opacidade: u32) {
        if opacidade >= 255 {
            return self.preencher(r, cor);
        }
        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let x1 = (r.x + r.largura).min(self.largura);
        let y1 = (r.y + r.altura).min(self.altura);
        for y in y0..y1 {
            for x in x0..x1 {
                self.misturar(x, y, cor, opacidade);
            }
        }
    }

    /// O retângulo arredondado com opacidade (0 a 255), como em
    /// [`Superficie::preencher_translucido`].
    pub fn arredondado_translucido(&mut self, r: Retangulo, raio: i32, cor: u32, opacidade: u32) {
        let opacidade = opacidade.min(255);
        for y in r.y.max(0)..(r.y + r.altura).min(self.altura) {
            for x in r.x.max(0)..(r.x + r.largura).min(self.largura) {
                let dentro = cobertura(r, raio, x, y);
                self.misturar(x, y, cor, opacidade * dentro / 16);
            }
        }
    }

    /// Só a borda de um ponto de largura do retângulo arredondado, sem
    /// mexer no miolo (para os painéis translúcidos).
    pub fn contorno_arredondado(&mut self, r: Retangulo, raio: i32, cor: u32) {
        let miolo = r.dentro(1);
        for y in r.y.max(0)..(r.y + r.altura).min(self.altura) {
            for x in r.x.max(0)..(r.x + r.largura).min(self.largura) {
                let fora = cobertura(r, raio, x, y);
                let dentro = cobertura(miolo, raio - 1, x, y);
                self.misturar(x, y, cor, 255 * fora.saturating_sub(dentro) / 16);
            }
        }
    }

    /// Retângulo com cantos arredondados (só os de cima, se `so_em_cima`),
    /// com a borda dos cantos suavizada.
    pub fn arredondado(&mut self, r: Retangulo, raio: i32, cor: u32, so_em_cima: bool) {
        let raio = raio.min(r.largura / 2).min(r.altura / 2).max(0);
        let raio_f = raio as f32;
        for y in r.y.max(0)..(r.y + r.altura).min(self.altura) {
            for x in r.x.max(0)..(r.x + r.largura).min(self.largura) {
                let esquerda = x < r.x + raio;
                let direita = x >= r.x + r.largura - raio;
                let em_cima = y < r.y + raio;
                let embaixo = !so_em_cima && y >= r.y + r.altura - raio;
                if !(esquerda || direita) || !(em_cima || embaixo) {
                    self.pintar(x, y, cor);
                    continue;
                }
                // O centro do círculo do canto.
                let cx = if esquerda {
                    (r.x + raio) as f32
                } else {
                    (r.x + r.largura - raio) as f32
                };
                let cy = if em_cima {
                    (r.y + raio) as f32
                } else {
                    (r.y + r.altura - raio) as f32
                };
                // Cobertura do ponto: 4x4 amostras dentro dele.
                let mut dentro = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let ax = x as f32 + (sx as f32 + 0.5) / 4.0 - cx;
                        let ay = y as f32 + (sy as f32 + 0.5) / 4.0 - cy;
                        if ax * ax + ay * ay <= raio_f * raio_f {
                            dentro += 1;
                        }
                    }
                }
                self.misturar(x, y, cor, dentro * 255 / 16);
            }
        }
    }

    /// Escreve `texto` com o canto de cima à esquerda em (x, y), na linha
    /// de `8 × escala` pontos de altura (a medida da fonte de emergência):
    /// com a Inter, as maiúsculas ocupam quase a linha toda.
    pub fn texto(&mut self, texto: &str, x: i32, y: i32, escala: i32, cor: u32) {
        let escrito = crate::letras::escrever_na_base(
            self,
            texto,
            x as f32,
            (y + base_da_linha(escala)) as f32,
            tamanho_da_escala(escala),
            crate::letras::Estilo::Normal,
            cor,
        );
        if escrito.is_none() {
            for (i, c) in texto.chars().enumerate() {
                self.letra(c, x + i as i32 * 8 * escala, y, escala, cor);
            }
        }
    }

    /// Escreve uma letra do Terminal na célula de `8 × escala` pontos de
    /// largura com o canto em (x, y), com a JetBrains Mono (todas as letras
    /// com a mesma largura).
    pub fn texto_mono(&mut self, texto: &str, x: i32, y: i32, escala: i32, cor: u32) {
        let tamanho = 11.0 * escala as f32 * crate::tema::fator();
        let celula = crate::tema::px(8 * escala);
        let largura = crate::letras::medir("0", tamanho, crate::letras::Estilo::Mono);
        let escrito = largura.and_then(|largura| {
            let mut fim = x;
            for (i, c) in texto.chars().enumerate() {
                let mut letra = [0u8; 4];
                let esquerda = x + i as i32 * celula;
                crate::letras::escrever_na_base(
                    self,
                    c.encode_utf8(&mut letra),
                    esquerda as f32 + (celula as f32 - largura) / 2.0,
                    (y + base_da_linha(escala)) as f32,
                    tamanho,
                    crate::letras::Estilo::Mono,
                    cor,
                )?;
                fim = esquerda + celula;
            }
            Some(fim)
        });
        if escrito.is_none() {
            for (i, c) in texto.chars().enumerate() {
                self.letra(c, x + i as i32 * celula, y, escala, cor);
            }
        }
    }

    /// Escreve com uma fonte de verdade no tamanho em pontos, com o topo da
    /// linha em `y`. Devolve a largura escrita (zero sem as fontes: aí cai
    /// na fonte de emergência, na escala mais perto).
    pub fn escrever(
        &mut self,
        texto: &str,
        x: i32,
        y: i32,
        tamanho: f32,
        estilo: crate::letras::Estilo,
        cor: u32,
    ) -> i32 {
        let pontos = tamanho;
        let tamanho = tamanho * crate::tema::fator();
        let alturas = crate::letras::altura_da_linha(tamanho, estilo)
            .zip(crate::letras::altura_maiusculas(tamanho, estilo));
        if let Some((linha, maiusculas)) = alturas {
            let base = y as f32 + (linha + maiusculas) / 2.0;
            let base = libm_round(base);
            if let Some(l) =
                crate::letras::escrever_na_base(self, texto, x as f32, base, tamanho, estilo, cor)
            {
                return libm_ceil(l);
            }
        }
        let escala = ((pontos / 8.5) + 0.5).max(1.0) as i32;
        self.texto(texto, x, y, escala, cor);
        largura_texto(texto, escala)
    }

    /// Escreve `texto` centrado no retângulo.
    pub fn texto_centrado(&mut self, texto: &str, r: Retangulo, escala: i32, cor: u32) {
        let (cx, cy) = r.centro();
        let x = cx - largura_texto(texto, escala) / 2;
        let y = cy - crate::tema::px(4 * escala);
        self.texto(texto, x, y, escala, cor);
    }

    fn letra(&mut self, c: char, x: i32, y: i32, escala: i32, cor: u32) {
        let desenho = desenho(c);
        let aceso = |coluna: i32, linha: i32| -> f32 {
            if !(0..8).contains(&coluna) || !(0..8).contains(&linha) {
                return 0.0;
            }
            if desenho[linha as usize] & (1 << coluna) != 0 {
                1.0
            } else {
                0.0
            }
        };
        let lado = 8 * escala;
        let e = escala as f32;
        for py in -1..=lado {
            for px in -1..=lado {
                // Ponto da fonte (com frações) no centro deste ponto.
                let u = (px as f32 + 0.5) / e - 0.5;
                let v = (py as f32 + 0.5) / e - 0.5;
                let (cu, cv) = (piso(u), piso(v));
                let (fu, fv) = (u - cu as f32, v - cv as f32);
                let amostra = aceso(cu, cv) * (1.0 - fu) * (1.0 - fv)
                    + aceso(cu + 1, cv) * fu * (1.0 - fv)
                    + aceso(cu, cv + 1) * (1.0 - fu) * fv
                    + aceso(cu + 1, cv + 1) * fu * fv;
                // Afia a borda: o meio-termo vira uma faixa estreita.
                let cobertura = ((amostra - 0.5) * 3.0 + 0.5).clamp(0.0, 1.0);
                if cobertura > 0.0 {
                    self.misturar(x + px, y + py, cor, (cobertura * 255.0) as u32);
                }
            }
        }
    }
}

fn piso(v: f32) -> i32 {
    let i = v as i32;
    if (i as f32) > v { i - 1 } else { i }
}

/// Largura em pontos de `texto` com a `escala` dada.
pub fn largura_texto(texto: &str, escala: i32) -> i32 {
    match crate::letras::medir(
        texto,
        tamanho_da_escala(escala),
        crate::letras::Estilo::Normal,
    ) {
        Some(l) => libm_ceil(l),
        None => texto.chars().count() as i32 * 8 * escala,
    }
}

/// O tamanho da Inter que ocupa a linha de `8 × escala` pontos da fonte de
/// emergência: as maiúsculas ficam com perto de 6 × escala.
fn tamanho_da_escala(escala: i32) -> f32 {
    8.5 * escala.max(1) as f32 * crate::tema::fator()
}

/// Onde fica a linha de base dentro da linha de `8 × escala` pontos: a mesma
/// da fonte de emergência, cujas letras ocupam as 7 primeiras linhas.
fn base_da_linha(escala: i32) -> i32 {
    crate::tema::px(7 * escala.max(1))
}

fn libm_ceil(v: f32) -> i32 {
    let i = v as i32;
    if (i as f32) < v { i + 1 } else { i }
}

fn libm_round(v: f32) -> f32 {
    piso(v + 0.5) as f32
}

fn desenho(c: char) -> [u8; 8] {
    let c = match c {
        '\u{2212}' => '-', // o sinal de menos tipográfico
        outro => outro,
    };
    let codigo = c as u32;
    match codigo {
        0x20..=0x7E => BASIC_LEGACY[codigo as usize],
        0xA0..=0xFF => LATIN_LEGACY[(codigo - 0xA0) as usize],
        _ => BASIC_LEGACY[b'?' as usize],
    }
}
