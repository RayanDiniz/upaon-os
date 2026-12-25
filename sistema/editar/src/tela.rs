//! Desenha a tela do editor com as sequências de controle do terminal
//! (ANSI). Só reescreve as linhas que mudaram desde o último desenho, o que
//! deixa a tela do aparelho rápida.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use libupaon::abi::descritor;
use libupaon::arquivos;

/// Uma linha da tela, já pronta para mandar ao terminal.
#[derive(PartialEq, Eq, Clone)]
pub struct Linha(String);

impl Linha {
    /// Texto comum. `cursor` é a coluna onde desenhar o cursor (em cores
    /// trocadas, porque a tela do aparelho não tem cursor próprio).
    pub fn texto(texto: &str, cursor: Option<usize>) -> Self {
        let mut saida = String::new();
        let letras: Vec<char> = texto.chars().collect();
        for (i, &c) in letras.iter().enumerate() {
            if cursor == Some(i) {
                let _ = write!(saida, "\x1b[7m{c}\x1b[0m");
            } else {
                saida.push(c);
            }
        }
        if cursor.is_some_and(|c| c >= letras.len()) {
            saida.push_str("\x1b[7m \x1b[0m");
        }
        Self(saida)
    }

    /// Uma barra em cores trocadas, da largura da tela.
    pub fn invertida(texto: &str, largura: usize) -> Self {
        let mut saida = String::from("\x1b[7m");
        let mut n = 0;
        for c in texto.chars().take(largura) {
            saida.push(c);
            n += 1;
        }
        for _ in n..largura {
            saida.push(' ');
        }
        saida.push_str("\x1b[0m");
        Self(saida)
    }
}

pub struct Tela {
    largura: usize,
    altura: usize,
    anterior: Vec<Linha>,
}

fn escrever(texto: &str) {
    let _ = libupaon::escrever_tudo(descritor::SAIDA, texto.as_bytes());
}

impl Tela {
    pub fn nova() -> Self {
        let (largura, altura) = arquivos::ler_arquivo("/info/console")
            .ok()
            .and_then(|b| {
                let texto = String::from_utf8(b).ok()?;
                let mut partes = texto.split_whitespace();
                Some((partes.next()?.parse().ok()?, partes.next()?.parse().ok()?))
            })
            .unwrap_or((80, 24));
        escrever("\x1b[2J\x1b[H");
        Self {
            largura: usize::max(largura, 20),
            altura: usize::max(altura, 6),
            anterior: Vec::new(),
        }
    }

    pub fn tamanho(&self) -> (usize, usize) {
        (self.largura, self.altura)
    }

    /// Mostra o quadro e põe o cursor do terminal em (linha, coluna).
    pub fn mostrar(&mut self, quadro: Vec<Linha>, cursor: (usize, usize)) {
        let mut saida = String::new();
        for (i, linha) in quadro.iter().enumerate() {
            if self.anterior.get(i) == Some(linha) {
                continue;
            }
            let _ = write!(saida, "\x1b[{};1H{}\x1b[K", i + 1, linha.0);
        }
        let _ = write!(saida, "\x1b[{};{}H", cursor.0 + 1, cursor.1 + 1);
        escrever(&saida);
        self.anterior = quadro;
    }

    /// Limpa a tela ao sair.
    pub fn sair(&mut self) {
        escrever("\x1b[2J\x1b[H");
    }
}
