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
//!   está. O tablet USB (o apontador do VirtualBox e do QEMU) manda a
//!   posição na tela, também sem o botão: a partir do primeiro movimento
//!   assim, ele também move a seta;
//! - as teclas viram `Tecla`: setas, Enter (OK), Esc (Voltar), Backspace,
//!   Tab, F1 a F12, a tecla do sistema e os caracteres do mapa americano (o
//!   ABNT2 vem depois), com o Ctrl, o Alt, o Shift e a tecla do sistema que
//!   estiverem apertados junto (para os atalhos da área de trabalho);
//! - numa tela de toque com vários dedos (o `virtio-multitouch`), um dedo é
//!   um `Toque` como os outros, e dois dedos viram `Pinca`, com o ponto
//!   entre eles e a distância; depois de uma pinça, o dedo que fica é
//!   ignorado até todos saírem;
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
        absoluto_mudou: false,
        apontador: false,
        mudou_botao: false,
        modificadores: 0,
        dedos: [Dedo::default(); DEDOS],
        dedo: 0,
        varios_dedos: false,
        mudou_dedos: false,
        gesto: Gesto::Nenhum,
        da_caneta: false,
        pressao: 0,
        lateral: false,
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
    /// O x ou o y absoluto mudou desde a última sincronia.
    absoluto_mudou: bool,
    /// O aparelho de posição absoluta é um tablet, não uma tela de toque:
    /// ele manda a posição também sem o botão apertado (o tablet USB do
    /// VirtualBox e do QEMU). Com ele, a seta aparece, como com o mouse.
    apontador: bool,
    mudou_botao: bool,
    /// Os bits de `libtela::modificador` apertados agora.
    modificadores: u8,
    /// A tela de toque com vários dedos.
    dedos: [Dedo; DEDOS],
    /// O dedo que os próximos eventos descrevem.
    dedo: usize,
    /// O aparelho manda os eventos de vários dedos: os eventos de um dedo
    /// só (o botão do toque e os eixos X e Y) ficam de lado.
    varios_dedos: bool,
    mudou_dedos: bool,
    gesto: Gesto,
    /// Os eventos até a próxima sincronia vêm da caneta (Etapa 14): eles
    /// valem mesmo com a tela de toque de vários dedos.
    da_caneta: bool,
    /// A pressão da ponta da caneta (0 a 255) e o botão do lado.
    pressao: i32,
    lateral: bool,
}

const DEDOS: usize = 2;

#[derive(Clone, Copy, Default)]
struct Dedo {
    ativo: bool,
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gesto {
    Nenhum,
    /// Um dedo: um toque comum, deste dedo.
    Um(usize),
    Pinca,
    /// Depois de uma pinça, até todos os dedos saírem.
    Resto,
}

impl Estado {
    fn tratar(&mut self, e: EventoBruto) -> Result<(), libupaon::Erro> {
        match e.tipo {
            evento::ABSOLUTO => {
                let maximo = evento::MAXIMO_ABSOLUTO as i64 + 1;
                match e.codigo {
                    evento::DEDO => {
                        self.varios_dedos = true;
                        self.dedo = e.valor.max(0) as usize;
                    }
                    evento::DEDO_NUMERO => {
                        self.varios_dedos = true;
                        if let Some(d) = self.dedos.get_mut(self.dedo) {
                            d.ativo = e.valor >= 0;
                            self.mudou_dedos = true;
                        }
                    }
                    evento::DEDO_X => {
                        if let Some(d) = self.dedos.get_mut(self.dedo) {
                            d.x = (e.valor as i64 * self.largura / maximo) as i32;
                            self.mudou_dedos = true;
                        }
                    }
                    evento::DEDO_Y => {
                        if let Some(d) = self.dedos.get_mut(self.dedo) {
                            d.y = (e.valor as i64 * self.altura / maximo) as i32;
                            self.mudou_dedos = true;
                        }
                    }
                    evento::PRESSAO => self.pressao = e.valor.clamp(0, 255),
                    _ if self.varios_dedos && !self.da_caneta => {}
                    evento::EIXO_X => {
                        self.x = (e.valor as i64 * self.largura / maximo) as i32;
                        self.mudou_posicao = true;
                        self.absoluto_mudou = true;
                    }
                    evento::EIXO_Y => {
                        self.y = (e.valor as i64 * self.altura / maximo) as i32;
                        self.mudou_posicao = true;
                        self.absoluto_mudou = true;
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
            evento::TECLA if e.codigo == evento::FERRAMENTA_CANETA => self.da_caneta = true,
            evento::TECLA if e.codigo == evento::BOTAO_CANETA => self.lateral = e.valor != 0,
            evento::TECLA
                if e.codigo == evento::BOTAO_TOQUE && self.varios_dedos && !self.da_caneta => {}
            evento::TECLA if matches!(e.codigo, evento::BOTAO_ESQUERDO | evento::BOTAO_TOQUE) => {
                let apertado = e.valor != 0;
                if apertado != self.apertado {
                    self.apertado = apertado;
                    self.mudou_botao = true;
                }
            }
            evento::TECLA => self.tecla(e.codigo, e.valor)?,
            evento::SINCRONIA if self.mudou_dedos => {
                self.mudou_dedos = false;
                self.dedos_mudaram()?;
            }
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
                // Uma tela de toque só manda a posição com o dedo na tela;
                // posição nova sem o botão é de um tablet, que move a seta.
                if self.absoluto_mudou && !self.apertado && !self.mudou_botao {
                    self.apontador = true;
                }
                if self.absoluto_mudou && self.apontador {
                    self.mudou_ponteiro = true;
                }
                self.absoluto_mudou = false;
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
                    if self.da_caneta {
                        Mensagem::Caneta {
                            fase,
                            x: self.x,
                            y: self.y,
                            pressao: self.pressao as u8,
                            lateral: self.lateral,
                        }
                        .enviar(SAIDA)?;
                    } else {
                        Mensagem::Toque {
                            fase,
                            x: self.x,
                            y: self.y,
                        }
                        .enviar(SAIDA)?;
                    }
                }
                self.da_caneta = false;
            }
            _ => {}
        }
        Ok(())
    }

    /// Os dedos mudaram: um toque, uma pinça ou o fim deles.
    fn dedos_mudaram(&mut self) -> Result<(), libupaon::Erro> {
        let ativos: dedos::Ativos = dedos::ativos(&self.dedos);
        let toque = |fase, d: Dedo| Mensagem::Toque {
            fase,
            x: d.x,
            y: d.y,
        };
        let pinca = |fase, a: Dedo, b: Dedo| {
            let (dx, dy) = ((a.x - b.x) as i64, (a.y - b.y) as i64);
            Mensagem::Pinca {
                fase,
                x: (a.x + b.x) / 2,
                y: (a.y + b.y) / 2,
                distancia: raiz((dx * dx + dy * dy) as u64) as u32,
            }
        };
        let (mensagem, gesto) = match (self.gesto, ativos) {
            (Gesto::Nenhum, dedos::Ativos::Um(i)) => {
                (Some(toque(Fase::Comeco, self.dedos[i])), Gesto::Um(i))
            }
            (Gesto::Um(i), dedos::Ativos::Um(j)) if i == j => {
                (Some(toque(Fase::Movendo, self.dedos[i])), Gesto::Um(i))
            }
            (Gesto::Um(i), dedos::Ativos::Nenhum) => {
                (Some(toque(Fase::Fim, self.dedos[i])), Gesto::Nenhum)
            }
            (Gesto::Nenhum | Gesto::Um(_), dedos::Ativos::Dois) => (
                Some(pinca(Fase::Comeco, self.dedos[0], self.dedos[1])),
                Gesto::Pinca,
            ),
            (Gesto::Pinca, dedos::Ativos::Dois) => (
                Some(pinca(Fase::Movendo, self.dedos[0], self.dedos[1])),
                Gesto::Pinca,
            ),
            (Gesto::Pinca, _) => (
                Some(pinca(Fase::Fim, self.dedos[0], self.dedos[1])),
                if ativos == dedos::Ativos::Nenhum {
                    Gesto::Nenhum
                } else {
                    Gesto::Resto
                },
            ),
            (Gesto::Resto, dedos::Ativos::Nenhum) => (None, Gesto::Nenhum),
            (gesto, _) => (None, gesto),
        };
        self.gesto = gesto;
        match mensagem {
            Some(m) => m.enviar(SAIDA),
            None => Ok(()),
        }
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
            104 => Tecla::PaginaCima,
            109 => Tecla::PaginaBaixo,
            116 => Tecla::Energia,
            115 => Tecla::VolumeMais,
            114 => Tecla::VolumeMenos,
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

/// Quantos dedos estão na tela.
mod dedos {
    use super::{DEDOS, Dedo};

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Ativos {
        Nenhum,
        Um(usize),
        Dois,
    }

    pub fn ativos(dedos: &[Dedo; DEDOS]) -> Ativos {
        match (dedos[0].ativo, dedos[1].ativo) {
            (false, false) => Ativos::Nenhum,
            (true, false) => Ativos::Um(0),
            (false, true) => Ativos::Um(1),
            (true, true) => Ativos::Dois,
        }
    }
}

/// A raiz quadrada inteira (para a distância entre os dedos).
fn raiz(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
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
