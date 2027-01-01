//! Olá SDK: o app que os testes do Upaon criam com o `upaon-sdk novo` e
//! instalam pelo modo desenvolvedor. O `cargo xtask` põe este arquivo no
//! lugar do `src/main.rs` do modelo e `permissoes = ["rede"]` no
//! `upaon.toml` (Etapa 15).
//!
//! Um botão conta os toques; o outro usa a internet (um `ping` no
//! computador, 10.0.2.2 no QEMU). Sem a permissão, o núcleo recusa, e o app
//! pede à pessoa; com o sim, o `ping` responde.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;

use libtela::tema::{self, px};
use libtela::{Botao, Evento, Fase, Janela, Permissao, Retangulo};
use libupaon::eimprimirln;
use libupaon::rede::Ipv4;

libupaon::programa!(principal);

const NOME: &str = "@nome@";

fn principal() -> i32 {
    let mut janela = match Janela::abrir() {
        Ok(j) => j,
        Err(e) => {
            eimprimirln!("{NOME}: {e}");
            return 1;
        }
    };
    let mut toques = 0u32;
    let mut internet = String::from("Usar a internet");
    desenhar(&mut janela, toques, &internet);
    janela.pronto();
    let (bx, by) = botao(&janela).centro();
    let (ix, iy) = botao_internet(&janela).centro();
    eimprimirln!("{NOME}: janela aberta; botao={bx},{by} internet={ix},{iy}");
    while let Some(evento) = janela.proximo_evento() {
        match evento {
            Evento::Fechar => break,
            Evento::Toque {
                fase: Fase::Fim,
                x,
                y,
            } if botao(&janela).contem(x, y) => {
                toques += 1;
                eimprimirln!("{NOME}: toques = {toques}");
            }
            Evento::Toque {
                fase: Fase::Fim,
                x,
                y,
            } if botao_internet(&janela).contem(x, y) => {
                // Sem a permissão, o núcleo recusa: o app pede à pessoa.
                if !usar_a_internet(&mut internet) {
                    janela.pedir_permissao(Permissao::Rede);
                }
            }
            Evento::Permissao { permissao, dada } => {
                eimprimirln!(
                    "{NOME}: permissão {} = {}",
                    permissao.nome(),
                    if dada { "sim" } else { "não" }
                );
                if dada {
                    usar_a_internet(&mut internet);
                }
            }
            Evento::Tema | Evento::Redimensionar { .. } => {}
            _ => continue,
        }
        desenhar(&mut janela, toques, &internet);
    }
    0
}

/// Um `ping` no computador. `false` quando o app não tem a permissão.
fn usar_a_internet(rotulo: &mut String) -> bool {
    match libupaon::rede::ping(Ipv4([10, 0, 2, 2]), 2000) {
        Ok(ms) => {
            eimprimirln!("{NOME}: internet = resposta em {ms} ms");
            *rotulo = format!("Resposta em {ms} ms");
            true
        }
        Err(libupaon::Erro::SemPermissao) => {
            eimprimirln!("{NOME}: internet = sem permissão");
            *rotulo = String::from("Sem permissão");
            false
        }
        Err(e) => {
            eimprimirln!("{NOME}: internet = erro: {e}");
            *rotulo = format!("Erro: {e}");
            true
        }
    }
}

fn botao(janela: &Janela) -> Retangulo {
    let (l, a) = (px(240), px(48));
    Retangulo::novo((janela.largura() - l) / 2, janela.altura() / 2, l, a)
}

fn botao_internet(janela: &Janela) -> Retangulo {
    let b = botao(janela);
    Retangulo::novo(b.x, b.y + b.altura + px(16), b.largura, b.altura)
}

fn desenhar(janela: &mut Janela, toques: u32, internet: &str) {
    let t = tema::atual();
    let (l, a) = (janela.largura(), janela.altura());
    let area = botao(janela);
    let area_internet = botao_internet(janela);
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
    Botao::novo(area_internet, internet, t.controle_forte, t.texto).desenhar(
        s,
        t.superficie,
        2,
        false,
        false,
    );
    janela.mostrar_tudo();
}
