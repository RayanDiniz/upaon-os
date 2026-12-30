//! A grade de letras do terminal e o pedaço das sequências de terminal
//! (ANSI) que os programas do Upaon usam: cores (`ESC[31m`), apagar a tela
//! (`ESC[2J`), ir para um lugar (`ESC[H`) e apagar o resto da linha
//! (`ESC[K`). O resto das sequências é ignorado.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// A cor de uma célula guarda qual cor é, não o tom: o tom vem do tema na
/// hora de desenhar ([`tom`]), e trocar de tema troca as letras que já estão
/// na tela. 0 a 7 são as cores de 30 a 37 e 8 a 15 as de 90 a 97.
pub const COR_PADRAO: u32 = 16;

/// As cores de 30 a 37 e de 90 a 97 no tema escuro.
const CORES_NO_ESCURO: [u32; 16] = [
    0x3f3f46, 0xe32636, 0x4ade80, 0xfacc15, 0x60a5fa, 0xc084fc, 0x22d3ee, 0xd4d4d8, 0x71717a,
    0xf87171, 0x86efac, 0xfde047, 0x93c5fd, 0xd8b4fe, 0x67e8f9, 0xffffff,
];
/// As mesmas no tema claro, mais escuras para ler bem no fundo branco.
const CORES_NO_CLARO: [u32; 16] = [
    0x3f3f46, 0xc4202f, 0x15803d, 0xa16207, 0x1d4ed8, 0x7e22ce, 0x0e7490, 0x52525b, 0x71717a,
    0xdc2626, 0x16a34a, 0xca8a04, 0x2563eb, 0x9333ea, 0x0891b2, 0x18181b,
];

/// O tom de uma cor de célula no tema atual.
pub fn tom(cor: u32) -> u32 {
    let t = libtela::tema::atual();
    match cor {
        0..=15 if t.escuro => CORES_NO_ESCURO[cor as usize],
        0..=15 => CORES_NO_CLARO[cor as usize],
        _ => t.texto,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Celula {
    pub letra: char,
    pub cor: u32,
}

const VAZIA: Celula = Celula {
    letra: ' ',
    cor: COR_PADRAO,
};

enum Estado {
    Normal,
    Escape,
    Sequencia(String),
    /// `ESC ]` até o BEL: um comando para o terminal. O Upaon usa
    /// `upaon;eco=0` e `upaon;eco=1` para esconder a senha que se digita.
    Comando(String),
}

pub struct Grade {
    pub colunas: usize,
    pub linhas: usize,
    celulas: Vec<Celula>,
    pub cx: usize,
    pub cy: usize,
    cor: u32,
    estado: Estado,
    /// Bytes de uma letra UTF-8 que chegou partida.
    pendente: Vec<u8>,
    /// As linhas que mudaram desde o último desenho.
    pub sujas: Vec<bool>,
    /// Mostrar o que se digita (desligado enquanto se digita uma senha).
    pub eco: bool,
}

impl Grade {
    pub fn nova(colunas: usize, linhas: usize) -> Self {
        let (colunas, linhas) = (colunas.max(1), linhas.max(1));
        Self {
            colunas,
            linhas,
            celulas: vec![VAZIA; colunas * linhas],
            cx: 0,
            cy: 0,
            cor: COR_PADRAO,
            estado: Estado::Normal,
            eco: true,
            pendente: Vec::new(),
            sujas: vec![true; linhas],
        }
    }

    /// Outro tamanho, com as últimas linhas que cabem.
    pub fn redimensionar(&mut self, colunas: usize, linhas: usize) {
        let mut nova = Grade::nova(colunas, linhas);
        let pular = (self.cy + 1).saturating_sub(nova.linhas);
        for y in pular..self.linhas.min(pular + nova.linhas) {
            for x in 0..self.colunas.min(nova.colunas) {
                nova.celulas[(y - pular) * nova.colunas + x] = self.celulas[y * self.colunas + x];
            }
        }
        nova.cx = self.cx.min(nova.colunas - 1);
        nova.cy = self.cy - pular;
        nova.cor = self.cor;
        *self = nova;
    }

    pub fn celula(&self, x: usize, y: usize) -> Celula {
        self.celulas[y * self.colunas + x]
    }

    fn sujar(&mut self, y: usize) {
        if let Some(s) = self.sujas.get_mut(y) {
            *s = true;
        }
    }

    pub fn sujar_tudo(&mut self) {
        self.sujas.iter_mut().for_each(|s| *s = true);
    }

    fn rolar(&mut self) {
        self.celulas.drain(..self.colunas);
        self.celulas
            .extend(core::iter::repeat_n(VAZIA, self.colunas));
        self.sujar_tudo();
    }

    pub fn nova_linha(&mut self) {
        self.sujar(self.cy);
        self.cx = 0;
        if self.cy + 1 >= self.linhas {
            self.rolar();
        } else {
            self.cy += 1;
        }
        self.sujar(self.cy);
    }

    pub fn escrever_letra(&mut self, letra: char) {
        if self.cx >= self.colunas {
            self.nova_linha();
        }
        let i = self.cy * self.colunas + self.cx;
        self.celulas[i] = Celula {
            letra,
            cor: self.cor,
        };
        self.sujar(self.cy);
        self.cx += 1;
    }

    /// Volta uma letra e a apaga (o Backspace da linha que se digita).
    pub fn apagar_letra(&mut self) {
        if self.cx == 0 {
            if self.cy == 0 {
                return;
            }
            self.sujar(self.cy);
            self.cy -= 1;
            self.cx = self.colunas;
        }
        self.cx -= 1;
        let i = self.cy * self.colunas + self.cx;
        self.celulas[i] = VAZIA;
        self.sujar(self.cy);
    }

    fn limpar(&mut self) {
        self.celulas.iter_mut().for_each(|c| *c = VAZIA);
        self.sujar_tudo();
    }

    /// Escreve o que um programa mandou. Devolve as linhas que terminaram
    /// (sem as cores), para quem acompanha pelos erros.
    pub fn receber(&mut self, bytes: &[u8], linha_atual: &mut String) -> Vec<String> {
        let mut prontas = Vec::new();
        self.pendente.extend_from_slice(bytes);
        let dados = core::mem::take(&mut self.pendente);
        let mut texto = match core::str::from_utf8(&dados) {
            Ok(t) => t,
            Err(e) => {
                let valido = e.valid_up_to();
                if e.error_len().is_none() {
                    // Uma letra partida no fim: espera o resto.
                    self.pendente = dados[valido..].to_vec();
                }
                core::str::from_utf8(&dados[..valido]).unwrap_or("")
            }
        };
        if texto.is_empty() && !dados.is_empty() && self.pendente.is_empty() {
            texto = "?";
        }
        for c in texto.chars() {
            self.letra(c, linha_atual, &mut prontas);
        }
        prontas
    }

    fn letra(&mut self, c: char, linha_atual: &mut String, prontas: &mut Vec<String>) {
        match core::mem::replace(&mut self.estado, Estado::Normal) {
            Estado::Normal => match c {
                '\u{1b}' => self.estado = Estado::Escape,
                '\n' => {
                    self.nova_linha();
                    prontas.push(core::mem::take(linha_atual));
                }
                '\r' => self.cx = 0,
                '\t' => {
                    let proxima = (self.cx / 8 + 1) * 8;
                    while self.cx < proxima.min(self.colunas) {
                        self.escrever_letra(' ');
                        linha_atual.push(' ');
                    }
                }
                '\u{8}' => self.cx = self.cx.saturating_sub(1),
                c if (c as u32) < 0x20 => {}
                c => {
                    self.escrever_letra(c);
                    linha_atual.push(c);
                }
            },
            Estado::Escape => {
                if c == '[' {
                    self.estado = Estado::Sequencia(String::new());
                } else if c == ']' {
                    self.estado = Estado::Comando(String::new());
                }
            }
            Estado::Comando(mut texto) => match c {
                '\u{7}' => match texto.as_str() {
                    "upaon;eco=0" => self.eco = false,
                    "upaon;eco=1" => self.eco = true,
                    _ => {}
                },
                c if texto.len() < 64 => {
                    texto.push(c);
                    self.estado = Estado::Comando(texto);
                }
                _ => {}
            },
            Estado::Sequencia(mut parametros) => {
                if c.is_ascii_digit() || c == ';' || c == '?' {
                    parametros.push(c);
                    self.estado = Estado::Sequencia(parametros);
                } else {
                    self.sequencia(c, &parametros);
                }
            }
        }
    }

    fn sequencia(&mut self, comando: char, parametros: &str) {
        let numeros: Vec<usize> = parametros
            .trim_start_matches('?')
            .split(';')
            .map(|p| p.parse().unwrap_or(0))
            .collect();
        let primeiro = numeros.first().copied().unwrap_or(0);
        match comando {
            'm' => {
                for &n in &numeros {
                    self.cor = match n {
                        0 | 39 => COR_PADRAO,
                        30..=37 => (n - 30) as u32,
                        90..=97 => (n - 90 + 8) as u32,
                        _ => self.cor,
                    };
                }
            }
            'J' if primeiro == 2 || primeiro == 3 => self.limpar(),
            'J' => {
                for y in self.cy..self.linhas {
                    let de = if y == self.cy { self.cx } else { 0 };
                    for x in de..self.colunas {
                        self.celulas[y * self.colunas + x] = VAZIA;
                    }
                    self.sujar(y);
                }
            }
            'H' | 'f' => {
                let linha = numeros.first().copied().unwrap_or(1).max(1) - 1;
                let coluna = numeros.get(1).copied().unwrap_or(1).max(1) - 1;
                self.sujar(self.cy);
                self.cy = linha.min(self.linhas - 1);
                self.cx = coluna.min(self.colunas - 1);
                self.sujar(self.cy);
            }
            'K' => {
                for x in self.cx..self.colunas {
                    self.celulas[self.cy * self.colunas + x] = VAZIA;
                }
                self.sujar(self.cy);
            }
            _ => {}
        }
    }
}
