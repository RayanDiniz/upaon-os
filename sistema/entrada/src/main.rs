//! `entrada`: o serviço que traduz o toque, o mouse e o teclado em eventos
//! comuns (Etapa 10). O `vitral` o roda com a saída ligada ao canal dele e
//! passa o tamanho da tela: `entrada <largura> <altura>`.
//!
//! Lê os eventos crus do núcleo (`ler_eventos`, os códigos do `evdev`) e
//! escreve mensagens da `libtela`:
//!
//! - o toque, ou o botão esquerdo do mouse, vira `Toque` com começo,
//!   movimento e fim, já nas coordenadas da tela;
//! - o mouse que manda quanto andou (o PS/2, Etapa 11) move uma seta que
//!   começa no meio da tela: cada movimento vira `Ponteiro`, para o
//!   `vitral` desenhar a seta, e o botão esquerdo vira `Toque` onde a seta
//!   está;
//! - as teclas viram `Tecla`: setas, Enter (OK), Esc (Voltar), Backspace,
//!   Tab, F1 a F12, a tecla do sistema e os caracteres do mapa americano (o
//!   ABNT2 vem depois), com o Ctrl, o Alt, o Shift e a tecla do sistema que
//!   estiverem apertados junto (para os atalhos da área de trabalho);
//! - a cada segundo sem eventos, `Tique`, para o relógio do `vitral`.
//!
//! Um app não precisa saber se a seta veio do teclado ou, depois, de um
//! controle remoto.

#![no_std]
#![no_main]

use libtela::{Fase, Mensagem, Tecla, modificador};
use libupaon::abi::{EventoBruto, evento};
use libupaon::eimprimirln;

libupaon::programa!(principal);

const SAIDA: usize = libupaon::abi::descritor::SAIDA;

fn principal() -> i32 {
    let mut args = libupaon::argumentos().skip(1);
    let mut numero = || args.next().and_then(|a| a.parse::<i64>().ok()).unwrap_or(0);
    let (largura, altura) = (numero(), numero());
    if largura <= 0 || altura <= 0 {
        eimprimirln!("entrada: uso: entrada <largura> <altura> (quem roda é o vitral)");
        return 2;
    }
    let mut estado = Estado {
        largura,
        altura,
        x: (largura / 2) as i32,
        y: (altura / 2) as i32,
        apertado: false,
        mudou_posicao: false,
        mudou_ponteiro: false,
        mudou_botao: false,
        modificadores: 0,
    };
    let mut eventos = [EventoBruto::default(); 64];
    loop {
        match libupaon::tela::ler_eventos(&mut eventos, 1000) {
            Ok(0) => {
                if Mensagem::Tique.enviar(SAIDA).is_err() {
                    return 0; // o vitral terminou
                }
            }
            Ok(n) => {
                for e in &eventos[..n] {
                    if estado.tratar(*e).is_err() {
                        return 0;
                    }
                }
            }
            Err(erro) => {
                eimprimirln!("entrada: não consegui ler os eventos: {erro}");
                return 1;
            }
        }
    }
}

struct Estado {
    largura: i64,
    altura: i64,
    x: i32,
    y: i32,
    apertado: bool,
    mudou_posicao: bool,
    /// O mouse relativo andou desde a última sincronia.
    mudou_ponteiro: bool,
    mudou_botao: bool,
    /// Os bits de `libtela::modificador` apertados agora.
    modificadores: u8,
}

impl Estado {
    fn tratar(&mut self, e: EventoBruto) -> Result<(), libupaon::Erro> {
        match e.tipo {
            evento::ABSOLUTO => {
                let maximo = evento::MAXIMO_ABSOLUTO as i64 + 1;
                match e.codigo {
                    evento::EIXO_X => {
                        self.x = (e.valor as i64 * self.largura / maximo) as i32;
                        self.mudou_posicao = true;
                    }
                    evento::EIXO_Y => {
                        self.y = (e.valor as i64 * self.altura / maximo) as i32;
                        self.mudou_posicao = true;
                    }
                    _ => {}
                }
            }
            evento::RELATIVO => {
                match e.codigo {
                    evento::EIXO_X => {
                        self.x = (self.x as i64 + e.valor as i64).clamp(0, self.largura - 1) as i32
                    }
                    evento::EIXO_Y => {
                        self.y = (self.y as i64 + e.valor as i64).clamp(0, self.altura - 1) as i32
                    }
                    _ => return Ok(()),
                }
                self.mudou_posicao = true;
                self.mudou_ponteiro = true;
            }
            evento::TECLA if matches!(e.codigo, evento::BOTAO_ESQUERDO | evento::BOTAO_TOQUE) => {
                let apertado = e.valor != 0;
                if apertado != self.apertado {
                    self.apertado = apertado;
                    self.mudou_botao = true;
                }
            }
            evento::TECLA => self.tecla(e.codigo, e.valor)?,
            evento::SINCRONIA => {
                let fase = if self.mudou_botao {
                    Some(if self.apertado {
                        Fase::Comeco
                    } else {
                        Fase::Fim
                    })
                } else if self.mudou_posicao && self.apertado {
                    Some(Fase::Movendo)
                } else {
                    None
                };
                if self.mudou_ponteiro {
                    Mensagem::Ponteiro {
                        x: self.x,
                        y: self.y,
                    }
                    .enviar(SAIDA)?;
                }
                self.mudou_botao = false;
                self.mudou_posicao = false;
                self.mudou_ponteiro = false;
                if let Some(fase) = fase {
                    Mensagem::Toque {
                        fase,
                        x: self.x,
                        y: self.y,
                    }
                    .enviar(SAIDA)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn tecla(&mut self, codigo: u16, valor: i32) -> Result<(), libupaon::Erro> {
        let bit = match codigo {
            42 | 54 => modificador::SHIFT,
            29 | 97 => modificador::CTRL,
            56 | 100 => modificador::ALT,
            125 | 126 => modificador::SISTEMA,
            _ => 0,
        };
        if bit != 0 {
            if valor != 0 {
                self.modificadores |= bit;
            } else {
                self.modificadores &= !bit;
            }
            // A tecla do sistema sozinha também vale (abre o menu).
            if bit != modificador::SISTEMA {
                return Ok(());
            }
        }
        let shift = self.modificadores & modificador::SHIFT != 0;
        let tecla = match codigo {
            15 => Tecla::Tab,
            125 | 126 => Tecla::Sistema,
            59..=68 => Tecla::F((codigo - 58) as u8),
            87 => Tecla::F(11),
            88 => Tecla::F(12),
            103 => Tecla::Cima,
            108 => Tecla::Baixo,
            105 => Tecla::Esquerda,
            106 => Tecla::Direita,
            28 | 96 => Tecla::Ok,
            1 => Tecla::Voltar,
            14 => Tecla::Apagar,
            111 => Tecla::Excluir,
            102 => Tecla::Inicio,
            107 => Tecla::Fim,
            55 => Tecla::Caractere('*'), // o * do teclado numérico
            78 => Tecla::Caractere('+'),
            74 => Tecla::Caractere('-'),
            98 => Tecla::Caractere('/'),
            _ => match caractere(codigo, shift) {
                Some(c) => Tecla::Caractere(c),
                None => return Ok(()),
            },
        };
        Mensagem::Tecla {
            tecla,
            apertada: valor != 0,
            modificadores: self.modificadores,
        }
        .enviar(SAIDA)
    }
}

/// O mapa americano, o mesmo do console do núcleo.
fn caractere(codigo: u16, shift: bool) -> Option<char> {
    const NORMAL: &[u8; 58] =
        b"\x00\x001234567890-=\x00\x00qwertyuiop[]\x00\x00asdfghjkl;'`\x00\\zxcvbnm,./\x00*\x00 ";
    const COM_SHIFT: &[u8; 58] =
        b"\x00\x00!@#$%^&*()_+\x00\x00QWERTYUIOP{}\x00\x00ASDFGHJKL:\"~\x00|ZXCVBNM<>?\x00*\x00 ";
    let tabela = if shift { COM_SHIFT } else { NORMAL };
    match tabela.get(codigo as usize) {
        Some(0) | None => None,
        Some(&b) => Some(b as char),
    }
}
