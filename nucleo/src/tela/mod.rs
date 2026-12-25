//! Texto na tela gráfica que o firmware deixou pronta (o Limine entrega o
//! endereço). Desenha no processador, sem driver de GPU.

mod fonte;

use crate::trava::Trava;

/// Cores da marca ZinidTech (ver o padrão visual dos apps).
pub mod cor {
    pub const FUNDO: u32 = 0x101114;
    pub const BRANCO: u32 = 0xFFFFFF;
    pub const CINZA: u32 = 0xA1A1AA;
    pub const VERMELHO: u32 = 0xE32636;
}

/// Escala da fonte do console: a fonte tem 8x8 pontos, desenhada 2x.
const ESCALA: usize = 2;
const LARGURA_LETRA: usize = 8 * ESCALA;
const ALTURA_LINHA: usize = 8 * ESCALA + 4;
const MARGEM: usize = 16;

struct Tela {
    endereco: *mut u8,
    largura: usize,
    altura: usize,
    passo: usize,
    bytes_por_ponto: usize,
    deslocamento_r: u8,
    deslocamento_g: u8,
    deslocamento_b: u8,
    /// Primeira linha de pontos da área do console (abaixo da abertura).
    topo: usize,
    coluna: usize,
    linha: usize,
    colunas: usize,
    linhas: usize,
    cor_texto: u32,
}

// SEGURANÇA: o ponteiro aponta para a memória da tela, mapeada pelo Limine
// por toda a vida do núcleo; o acesso passa sempre pela trava.
unsafe impl Send for Tela {}

static TELA: Trava<Option<Tela>> = Trava::new(None);

/// Descrição da tela vinda do carregador.
pub struct Quadro {
    pub endereco: *mut u8,
    pub largura: usize,
    pub altura: usize,
    pub passo: usize,
    pub bits_por_ponto: usize,
    pub deslocamento_r: u8,
    pub deslocamento_g: u8,
    pub deslocamento_b: u8,
}

/// Começa a usar a tela e desenha a abertura da ZinidTech.
pub fn iniciar(quadro: Quadro) {
    if quadro.bits_por_ponto != 32 {
        return; // só 32 bits por ponto por enquanto
    }
    let mut tela = Tela {
        endereco: quadro.endereco,
        largura: quadro.largura,
        altura: quadro.altura,
        passo: quadro.passo,
        bytes_por_ponto: 4,
        deslocamento_r: quadro.deslocamento_r,
        deslocamento_g: quadro.deslocamento_g,
        deslocamento_b: quadro.deslocamento_b,
        topo: 0,
        coluna: 0,
        linha: 0,
        colunas: 0,
        linhas: 0,
        cor_texto: cor::BRANCO,
    };
    tela.desenhar_abertura();
    *TELA.pegar() = Some(tela);
}

/// Escreve texto no console da tela, se houver tela.
pub fn escrever(texto: &str) {
    if let Some(tela) = TELA.pegar().as_mut() {
        for c in texto.chars() {
            tela.escrever_char(c);
        }
    }
}

/// Tela de erro do núcleo: substitui tudo o que está na tela por um aviso
/// de que o Upaon parou, com a mensagem do erro e onde ele aconteceu.
/// Usada só no pânico, por isso não espera a trava da tela.
pub fn tela_de_erro(mensagem: &str, local: &str, rodape: &str) {
    // SEGURANÇA: só no pânico, com as interrupções desligadas e um
    // processador só; ninguém mais vai usar a tela depois disto.
    let Some(tela) = (unsafe { TELA.forcar() }).as_mut() else {
        return;
    };
    tela.desenhar_erro(mensagem, local, rodape);
}

/// Limpa a área do console.
pub fn limpar() {
    if let Some(tela) = TELA.pegar().as_mut() {
        tela.limpar_console();
    }
}

/// Resolução da tela, se houver.
pub fn resolucao() -> Option<(usize, usize)> {
    TELA.pegar().as_ref().map(|t| (t.largura, t.altura))
}

impl Tela {
    fn cor_nativa(&self, rgb: u32) -> u32 {
        let r = (rgb >> 16) & 0xFF;
        let g = (rgb >> 8) & 0xFF;
        let b = rgb & 0xFF;
        (r << self.deslocamento_r) | (g << self.deslocamento_g) | (b << self.deslocamento_b)
    }

    fn ponto(&mut self, x: usize, y: usize, rgb: u32) {
        if x >= self.largura || y >= self.altura {
            return;
        }
        let valor = self.cor_nativa(rgb);
        let deslocamento = y * self.passo + x * self.bytes_por_ponto;
        // SEGURANÇA: x e y estão dentro da tela, então o endereço está
        // dentro da memória da tela entregue pelo Limine.
        unsafe { (self.endereco.add(deslocamento) as *mut u32).write_volatile(valor) };
    }

    fn retangulo(&mut self, x: usize, y: usize, largura: usize, altura: usize, rgb: u32) {
        for yy in y..(y + altura).min(self.altura) {
            for xx in x..(x + largura).min(self.largura) {
                self.ponto(xx, yy, rgb);
            }
        }
    }

    fn letra(
        &mut self,
        c: char,
        x: usize,
        y: usize,
        escala: usize,
        frente: u32,
        fundo: Option<u32>,
    ) {
        let desenho = fonte::desenho(c);
        for (linha, bits) in desenho.iter().enumerate() {
            for coluna in 0..8 {
                let aceso = bits & (1 << coluna) != 0;
                let cor = if aceso { Some(frente) } else { fundo };
                if let Some(cor) = cor {
                    self.retangulo(x + coluna * escala, y + linha * escala, escala, escala, cor);
                }
            }
        }
    }

    fn texto(&mut self, texto: &str, x: usize, y: usize, escala: usize, cor: u32) {
        for (i, c) in texto.chars().enumerate() {
            self.letra(c, x + i * 8 * escala, y, escala, cor, None);
        }
    }

    /// Fundo escuro, "Upaon." em letras grandes com o ponto vermelho da
    /// marca, e "ZinidTech" embaixo. O console começa abaixo.
    fn desenhar_abertura(&mut self) {
        self.retangulo(0, 0, self.largura, self.altura, cor::FUNDO);
        let escala_titulo = if self.largura >= 1024 { 8 } else { 5 };
        let x = MARGEM * 2;
        let y = MARGEM * 2;
        self.texto("Upaon", x, y, escala_titulo, cor::BRANCO);
        // Ponto vermelho no fim do título, como nos títulos da marca.
        let lado = escala_titulo * 2;
        let x_ponto = x + 5 * 8 * escala_titulo + escala_titulo;
        let y_ponto = y + 6 * escala_titulo;
        self.retangulo(x_ponto, y_ponto, lado, lado, cor::VERMELHO);
        let y_sub = y + 8 * escala_titulo + MARGEM;
        self.texto("ZinidTech", x, y_sub, ESCALA, cor::CINZA);
        let y_linha = y_sub + 8 * ESCALA + MARGEM;
        self.retangulo(
            x,
            y_linha,
            self.largura.saturating_sub(4 * MARGEM),
            2,
            cor::VERMELHO,
        );

        self.topo = y_linha + MARGEM;
        self.colunas = (self.largura.saturating_sub(4 * MARGEM)) / LARGURA_LETRA;
        self.linhas = (self.altura.saturating_sub(self.topo + MARGEM)) / ALTURA_LINHA;
    }

    /// Escreve `texto` quebrando em linhas de até `colunas` letras, a partir
    /// de `y`. Devolve a altura usada.
    fn paragrafo(&mut self, texto: &str, x: usize, y: usize, escala: usize, cor: u32) -> usize {
        let colunas = (self.largura.saturating_sub(x + MARGEM * 2) / (8 * escala)).max(1);
        let altura_linha = 8 * escala + 4 * escala;
        let mut linha = 0;
        for trecho in texto.split('\n') {
            let mut resto = trecho;
            loop {
                let mut corte = resto
                    .char_indices()
                    .nth(colunas)
                    .map_or(resto.len(), |(i, _)| i);
                // Quebra no último espaço, para não partir palavras.
                if corte < resto.len()
                    && let Some(espaco) = resto[..corte].rfind(' ')
                {
                    corte = espaco + 1;
                }
                let (pedaco, depois) = resto.split_at(corte);
                self.texto(pedaco, x, y + linha * altura_linha, escala, cor);
                linha += 1;
                resto = depois;
                if resto.is_empty() {
                    break;
                }
            }
        }
        linha * altura_linha
    }

    fn desenhar_erro(&mut self, mensagem: &str, local: &str, rodape: &str) {
        self.retangulo(0, 0, self.largura, self.altura, cor::FUNDO);
        let grande = if self.largura >= 1024 { 3 } else { 2 };
        let x = MARGEM * 2;
        // Faixa vermelha no topo, com o título.
        let altura_faixa = 8 * grande + MARGEM * 2;
        self.retangulo(0, 0, self.largura, altura_faixa, cor::VERMELHO);
        self.texto(
            "O Upaon parou por causa de um erro",
            x,
            MARGEM,
            grande,
            cor::BRANCO,
        );
        let mut y = altura_faixa + MARGEM * 2;
        self.texto("O que aconteceu:", x, y, ESCALA, cor::CINZA);
        y += ALTURA_LINHA + MARGEM / 2;
        y += self.paragrafo(mensagem, x, y, ESCALA, cor::BRANCO) + MARGEM;
        self.texto("Onde:", x, y, ESCALA, cor::CINZA);
        y += ALTURA_LINHA + MARGEM / 2;
        y += self.paragrafo(local, x, y, ESCALA, cor::BRANCO) + MARGEM * 2;
        self.paragrafo(rodape, x, y, ESCALA, cor::CINZA);
        // A marca no canto de baixo.
        let y_marca = self.altura.saturating_sub(MARGEM * 2 + 8 * ESCALA);
        self.texto("Upaon", x, y_marca, ESCALA, cor::BRANCO);
        self.retangulo(
            x + 5 * LARGURA_LETRA + 2,
            y_marca + 6 * ESCALA,
            2 * ESCALA,
            2 * ESCALA,
            cor::VERMELHO,
        );
        self.texto(
            "ZinidTech",
            x + 7 * LARGURA_LETRA,
            y_marca,
            ESCALA,
            cor::CINZA,
        );
    }

    fn limpar_console(&mut self) {
        let altura = self.altura - self.topo;
        self.retangulo(0, self.topo, self.largura, altura, cor::FUNDO);
        self.coluna = 0;
        self.linha = 0;
    }

    fn rolar(&mut self) {
        let linha_bytes = self.passo;
        let inicio = self.topo + ALTURA_LINHA;
        let fim = self.topo + self.linhas * ALTURA_LINHA;
        // SEGURANÇA: as duas regiões ficam dentro da memória da tela;
        // `copy` aceita regiões que se sobrepõem.
        unsafe {
            core::ptr::copy(
                self.endereco.add(inicio * linha_bytes),
                self.endereco.add(self.topo * linha_bytes),
                (fim - inicio) * linha_bytes,
            );
        }
        let y = self.topo + (self.linhas - 1) * ALTURA_LINHA;
        self.retangulo(0, y, self.largura, ALTURA_LINHA, cor::FUNDO);
    }

    fn nova_linha(&mut self) {
        self.coluna = 0;
        if self.linha + 1 < self.linhas {
            self.linha += 1;
        } else {
            self.rolar();
        }
    }

    fn escrever_char(&mut self, c: char) {
        if self.colunas == 0 || self.linhas == 0 {
            return;
        }
        match c {
            '\n' => self.nova_linha(),
            '\r' => self.coluna = 0,
            // Avanço de página: limpa a área do console (o `clear`).
            '\u{c}' => self.limpar_console(),
            '\u{8}' => {
                // Apagar: volta uma coluna e pinta o fundo.
                if self.coluna > 0 {
                    self.coluna -= 1;
                    let (x, y) = self.posicao();
                    self.retangulo(x, y, LARGURA_LETRA, ALTURA_LINHA, cor::FUNDO);
                }
            }
            c => {
                if self.coluna >= self.colunas {
                    self.nova_linha();
                }
                let (x, y) = self.posicao();
                let cor_texto = self.cor_texto;
                self.letra(c, x, y + 2, ESCALA, cor_texto, Some(cor::FUNDO));
                self.coluna += 1;
            }
        }
    }

    fn posicao(&self) -> (usize, usize) {
        (
            MARGEM * 2 + self.coluna * LARGURA_LETRA,
            self.topo + self.linha * ALTURA_LINHA,
        )
    }
}
