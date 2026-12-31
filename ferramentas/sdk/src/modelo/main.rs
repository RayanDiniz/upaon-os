//! @titulo@: um app do Upaon feito com o SDK.
//!
//! Abre uma janela com um botão que conta os toques. A libtela desenha e
//! conversa com o vitral (o compositor do Upaon); a libupaon traz as
//! chamadas de sistema, os arquivos e o `imprimirln!`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;

use libtela::tema::{self, px};
use libtela::{Botao, Evento, Fase, Janela, Retangulo};
use libupaon::eimprimirln;

libupaon::programa!(principal);

fn principal() -> i32 {
    let mut janela = match Janela::abrir() {
        Ok(j) => j,
        Err(e) => {
            eimprimirln!("@nome@: {e}");
            return 1;
        }
    };
    let mut toques = 0u32;
    desenhar(&mut janela, toques);
    janela.pronto();
    // Os erros do app saem no diário e na serial; os testes do Upaon leem
    // esta linha para saber onde tocar.
    let (bx, by) = botao(&janela).centro();
    eimprimirln!("@nome@: janela aberta; botao={bx},{by}");
    while let Some(evento) = janela.proximo_evento() {
        match evento {
            Evento::Fechar => break,
            Evento::Toque {
                fase: Fase::Fim,
                x,
                y,
            } if botao(&janela).contem(x, y) => {
                toques += 1;
                eimprimirln!("@nome@: toques = {toques}");
                desenhar(&mut janela, toques);
            }
            Evento::Tema | Evento::Redimensionar { .. } => desenhar(&mut janela, toques),
            _ => {}
        }
    }
    0
}

/// A área do botão, no meio da janela.
fn botao(janela: &Janela) -> Retangulo {
    let (l, a) = (px(200), px(48));
    Retangulo::novo((janela.largura() - l) / 2, janela.altura() / 2, l, a)
}

fn desenhar(janela: &mut Janela, toques: u32) {
    let t = tema::atual();
    let (l, a) = (janela.largura(), janela.altura());
    let area = botao(janela);
    let s = janela.superficie();
    s.preencher(Retangulo::novo(0, 0, l, a), t.superficie);
    let titulo = Retangulo::novo(0, a / 2 - px(80), l, px(40));
    s.texto_centrado("Olá, Upaon!", titulo, 3, t.texto);
    let rotulo: String = match toques {
        0 => "Tocar".into(),
        1 => "1 toque".into(),
        n => format!("{n} toques"),
    };
    Botao::novo(area, &rotulo, t.destaque, t.sobre_destaque).desenhar(
        s,
        t.superficie,
        2,
        false,
        false,
    );
    janela.mostrar_tudo();
}
