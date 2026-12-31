//! Texto na tela gráfica. Desenha no processador.
//!
//! A tela começa sendo a que o firmware deixou pronta (o gerenciador de
//! boot entrega o endereço). Com o virtio-gpu do QEMU, o driver troca a
//! memória da tela por uma dele (`trocar_memoria`), e o que é desenhado só
//! aparece depois de mandado ao dispositivo: a cada tique, o que mudou vai
//! para a tela (`tique`).
//!
//! Desde a Etapa 10, um processo da raiz pode pegar a tela inteira
//! (`abrir`, o compositor `vitral`): ele desenha direto nessa memória, e o
//! console para de desenhar até ele terminar (`soltar`).

mod fonte;

use upaon_abi::{InfoTela, erro};

use crate::memoria::TAMANHO_PAGINA;
use crate::proc::Pid;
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
    /// Endereço físico da memória da tela.
    fisico: u64,
    /// Algo mudou desde a última vez que a tela foi mandada ao dispositivo.
    sujo: bool,
    /// O processo que pegou a tela (o `vitral`), se algum.
    dono: Option<Pid>,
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
    /// Letras em cores trocadas (`ESC [ 7 m`), como a barra do editor.
    invertido: bool,
    /// Lendo uma sequência de controle (`ESC [ ...`).
    escape: Escape,
}

/// Onde está a leitura de uma sequência de controle do terminal (ANSI).
/// O console entende o que um editor de tela cheia precisa: mover o
/// cursor, limpar a tela ou o resto da linha e trocar as cores.
#[derive(Clone, Copy)]
enum Escape {
    Nada,
    Esc,
    Csi {
        numeros: [u16; 4],
        quantos: usize,
        privada: bool,
    },
}

// SEGURANÇA: o ponteiro aponta para a memória da tela, mapeada pelo Limine
// por toda a vida do núcleo; o acesso passa sempre pela trava.
unsafe impl Send for Tela {}

static TELA: Trava<Option<Tela>> = Trava::new(None);

/// As resoluções que a tela aceita (Etapa 12e) e se a troca vale na hora
/// (o virtio-gpu) ou só no próximo boot (a tela do firmware, que o
/// gerenciador de boot escolhe).
static MODOS: Trava<(alloc::vec::Vec<(u32, u32)>, bool)> =
    Trava::new((alloc::vec::Vec::new(), false));

/// Guarda a lista das resoluções da tela, sem repetir e em ordem.
pub fn definir_modos(mut lista: alloc::vec::Vec<(u32, u32)>, na_hora: bool) {
    lista.retain(|&(l, a)| l >= 640 && a >= 480);
    lista.sort_unstable();
    lista.dedup();
    *MODOS.pegar() = (lista, na_hora);
}

/// As resoluções da tela e se a troca vale na hora.
pub fn modos() -> (alloc::vec::Vec<(u32, u32)>, bool) {
    let guarda = MODOS.pegar();
    (guarda.0.clone(), guarda.1)
}

/// O dono da tela pediu outra resolução: só a placa que troca na hora (o
/// virtio-gpu) muda; depois o dono pega a tela de novo com `abrir`.
pub fn mudar(pid: Pid, largura: usize, altura: usize) -> Result<(), isize> {
    {
        let guarda = TELA.pegar();
        let tela = guarda.as_ref().ok_or(erro::NAO_SUPORTADO)?;
        if tela.dono != Some(pid) {
            return Err(erro::SEM_PERMISSAO);
        }
    }
    let (lista, na_hora) = modos();
    if !na_hora {
        return Err(erro::NAO_SUPORTADO);
    }
    if !lista.contains(&(largura as u32, altura as u32)) {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    crate::drivers::virtio_gpu::mudar(largura, altura).map_err(|_| erro::NAO_SUPORTADO)
}

/// O processo que pegou a tela (o `vitral`), se algum.
pub fn dono() -> Option<Pid> {
    TELA.pegar().as_ref().and_then(|t| t.dono)
}

/// As saídas de vídeo (os monitores): com o virtio-gpu, as dele; com a tela
/// do firmware, uma só, a de agora.
pub fn saidas() -> alloc::vec::Vec<upaon_abi::SaidaTela> {
    let do_gpu = crate::drivers::virtio_gpu::saidas();
    if do_gpu.is_empty() {
        let guarda = TELA.pegar();
        return guarda
            .as_ref()
            .map(|t| {
                let (l, a) = (t.largura as u32, t.altura as u32);
                alloc::vec![upaon_abi::SaidaTela {
                    largura: l,
                    altura: a,
                    preferida_largura: l,
                    preferida_altura: a,
                    detectada: 1,
                    ..Default::default()
                }]
            })
            .unwrap_or_default();
    }
    let mut x = 0;
    do_gpu
        .iter()
        .map(|s| {
            let (l, a) = s.tamanho.unwrap_or((0, 0));
            let saida = upaon_abi::SaidaTela {
                x: if l > 0 { x } else { 0 },
                y: 0,
                largura: l,
                altura: a,
                preferida_largura: s.preferida.0,
                preferida_altura: s.preferida.1,
                detectada: s.detectada as u32,
                reservado: 0,
            };
            x += l;
            saida
        })
        .collect()
}

/// O dono da tela liga, desliga ou muda o tamanho dos monitores (Etapa
/// 12e). Depois o dono pega a tela de novo com `abrir`.
pub fn arrumar(pid: Pid, tamanhos: &[Option<(u32, u32)>]) -> Result<(), isize> {
    {
        let guarda = TELA.pegar();
        let tela = guarda.as_ref().ok_or(erro::NAO_SUPORTADO)?;
        if tela.dono != Some(pid) {
            return Err(erro::SEM_PERMISSAO);
        }
    }
    if crate::drivers::virtio_gpu::saidas().is_empty() {
        return Err(erro::NAO_SUPORTADO);
    }
    crate::drivers::virtio_gpu::arrumar(tamanhos).map_err(|_| erro::ARGUMENTO_INVALIDO)
}

/// Descrição da tela vinda do carregador.
pub struct Quadro {
    pub endereco: *mut u8,
    pub fisico: u64,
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
        fisico: quadro.fisico,
        sujo: true,
        dono: None,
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
        invertido: false,
        escape: Escape::Nada,
    };
    tela.desenhar_abertura();
    *TELA.pegar() = Some(tela);
}

/// Troca a memória da tela pela do driver da placa de vídeo (virtio-gpu)
/// e desenha a abertura de novo nela.
pub fn trocar_memoria(quadro: Quadro) {
    let dono = TELA.pegar().as_ref().and_then(|t| t.dono);
    iniciar(quadro);
    if let Some(tela) = TELA.pegar().as_mut() {
        tela.dono = dono;
    }
}

/// Escreve texto no console da tela, se houver tela e ninguém a pegou.
pub fn escrever(texto: &str) {
    if let Some(tela) = TELA.pegar().as_mut()
        && tela.dono.is_none()
    {
        for c in texto.chars() {
            tela.escrever_char(c);
        }
        tela.sujo = true;
    }
}

/// A cada tique do relógio: se o console mudou a tela, manda para o
/// dispositivo. Com a tela de um processo, quem manda é ele
/// (`trocar_quadro`).
pub fn tique() {
    let tamanho = {
        let mut guarda = TELA.pegar();
        let Some(tela) = guarda.as_mut() else {
            return;
        };
        if !tela.sujo || tela.dono.is_some() {
            return;
        }
        tela.sujo = false;
        (tela.largura, tela.altura)
    };
    crate::drivers::virtio_gpu::enviar(0, 0, tamanho.0, tamanho.1);
}

/// Dá a tela inteira ao processo `pid`. Devolve as páginas físicas dela e
/// a descrição (sem o endereço no processo, que quem chama preenche).
pub fn abrir(pid: Pid) -> Result<(alloc::vec::Vec<u64>, InfoTela), isize> {
    let mut guarda = TELA.pegar();
    let tela = guarda.as_mut().ok_or(erro::NAO_SUPORTADO)?;
    match tela.dono {
        Some(dono) if dono != pid => return Err(erro::JA_EXISTE),
        _ => {}
    }
    tela.dono = Some(pid);
    let bytes = (tela.passo * tela.altura) as u64;
    let primeira = tela.fisico & !(TAMANHO_PAGINA - 1);
    let fim = tela.fisico + bytes;
    let paginas = (primeira..fim).step_by(TAMANHO_PAGINA as usize).collect();
    let info = InfoTela {
        endereco: tela.fisico - primeira, // deslocamento dentro da primeira página
        largura: tela.largura as u32,
        altura: tela.altura as u32,
        passo: tela.passo as u32,
        deslocamento_r: tela.deslocamento_r,
        deslocamento_g: tela.deslocamento_g,
        deslocamento_b: tela.deslocamento_b,
        _reservado: 0,
    };
    Ok((paginas, info))
}

/// O dono da tela mandou mostrar um retângulo.
pub fn trocar_quadro(
    pid: Pid,
    x: usize,
    y: usize,
    largura: usize,
    altura: usize,
) -> Result<(), isize> {
    let (l, a) = {
        let guarda = TELA.pegar();
        let tela = guarda.as_ref().ok_or(erro::NAO_SUPORTADO)?;
        if tela.dono != Some(pid) {
            return Err(erro::SEM_PERMISSAO);
        }
        (tela.largura, tela.altura)
    };
    if x >= l || y >= a {
        return Ok(());
    }
    let largura = largura.min(l - x);
    let altura = altura.min(a - y);
    if largura > 0 && altura > 0 {
        crate::drivers::virtio_gpu::enviar(x, y, largura, altura);
    }
    Ok(())
}

/// O processo terminou: se tinha a tela, ela volta para o console, que
/// recomeça com a abertura. Chamado com a trava do agendador pega.
pub fn soltar(pid: Pid) {
    if let Some(tela) = TELA.pegar().as_mut()
        && tela.dono == Some(pid)
    {
        tela.dono = None;
        tela.invertido = false;
        tela.cor_texto = cor::BRANCO;
        tela.escape = Escape::Nada;
        tela.coluna = 0;
        tela.linha = 0;
        tela.desenhar_abertura();
        tela.sujo = true;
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
    crate::drivers::virtio_gpu::enviar_no_panico(tela.largura, tela.altura);
}

/// Limpa a área do console.
pub fn limpar() {
    if let Some(tela) = TELA.pegar().as_mut()
        && tela.dono.is_none()
    {
        tela.limpar_console();
        tela.sujo = true;
    }
}

/// Resolução da tela, se houver.
/// Colunas e linhas de texto da área do console, se houver tela.
pub fn tamanho_console() -> Option<(usize, usize)> {
    TELA.pegar()
        .as_ref()
        .filter(|t| t.colunas > 0 && t.linhas > 0)
        .map(|t| (t.colunas, t.linhas))
}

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

    /// Trata uma sequência `ESC [ números letra` que terminou.
    fn executar_escape(&mut self, numeros: [u16; 4], quantos: usize, privada: bool, letra: char) {
        if privada {
            return; // `ESC [ ? 25 l` e parecidas: nada a fazer
        }
        let n = |i: usize, padrao: u16| {
            if i < quantos && numeros[i] != 0 {
                numeros[i]
            } else {
                padrao
            }
        };
        match letra {
            'H' | 'f' => {
                self.linha = (n(0, 1) as usize - 1).min(self.linhas - 1);
                self.coluna = (n(1, 1) as usize - 1).min(self.colunas - 1);
            }
            'A' => self.linha = self.linha.saturating_sub(n(0, 1) as usize),
            'B' => self.linha = (self.linha + n(0, 1) as usize).min(self.linhas - 1),
            'C' => self.coluna = (self.coluna + n(0, 1) as usize).min(self.colunas - 1),
            'D' => self.coluna = self.coluna.saturating_sub(n(0, 1) as usize),
            'J' => {
                if n(0, 0) == 2 {
                    let (coluna, linha) = (self.coluna, self.linha);
                    self.limpar_console();
                    (self.coluna, self.linha) = (coluna, linha);
                } else {
                    // Do cursor até o fim da tela.
                    self.limpar_resto_da_linha();
                    let y = self.topo + (self.linha + 1) * ALTURA_LINHA;
                    if y < self.altura {
                        self.retangulo(0, y, self.largura, self.altura - y, cor::FUNDO);
                    }
                }
            }
            'K' => self.limpar_resto_da_linha(),
            'm' => {
                for i in 0..quantos.max(1) {
                    match n(i, 0) {
                        0 => self.invertido = false,
                        7 => self.invertido = true,
                        27 => self.invertido = false,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn limpar_resto_da_linha(&mut self) {
        let (x, y) = self.posicao();
        if x < self.largura {
            self.retangulo(x, y, self.largura - x, ALTURA_LINHA, cor::FUNDO);
        }
    }

    fn escrever_char(&mut self, c: char) {
        if self.colunas == 0 || self.linhas == 0 {
            return;
        }
        match self.escape {
            Escape::Nada if c == '\u{1b}' => {
                self.escape = Escape::Esc;
                return;
            }
            Escape::Nada => {}
            Escape::Esc => {
                self.escape = if c == '[' {
                    Escape::Csi {
                        numeros: [0; 4],
                        quantos: 0,
                        privada: false,
                    }
                } else {
                    Escape::Nada
                };
                return;
            }
            Escape::Csi {
                mut numeros,
                mut quantos,
                mut privada,
            } => {
                match c {
                    '0'..='9' => {
                        if quantos == 0 {
                            quantos = 1;
                        }
                        let i = (quantos - 1).min(3);
                        numeros[i] = numeros[i]
                            .saturating_mul(10)
                            .saturating_add(c as u16 - '0' as u16);
                    }
                    ';' => quantos = (quantos.max(1) + 1).min(4),
                    '?' => privada = true,
                    _ => {
                        self.escape = Escape::Nada;
                        self.executar_escape(numeros, quantos, privada, c);
                        return;
                    }
                }
                self.escape = Escape::Csi {
                    numeros,
                    quantos,
                    privada,
                };
                return;
            }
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
                let (frente, fundo) = if self.invertido {
                    (cor::FUNDO, self.cor_texto)
                } else {
                    (self.cor_texto, cor::FUNDO)
                };
                // Pinta a célula inteira, para não sobrar resto de uma letra
                // em cores trocadas (o cursor do editor) por cima ou por baixo.
                self.retangulo(x, y, LARGURA_LETRA, ALTURA_LINHA, fundo);
                self.letra(c, x, y + 2, ESCALA, frente, None);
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
