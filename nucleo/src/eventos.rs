//! Eventos crus do toque, do mouse e do teclado (Etapa 10).
//!
//! Os drivers virtio-input põem aqui o que os dispositivos mandam. Enquanto
//! ninguém pediu os eventos, as teclas do virtio-keyboard viram caracteres
//! para o console (como o teclado PS/2), e o resto é descartado. Quando o
//! serviço `entrada` chama `ler_eventos`, ele passa a ser o dono: tudo vai
//! para a fila dele, até ele terminar.

use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, Ordering};

use upaon_abi::{EventoBruto, evento};

use crate::proc::{self, Evento, Pid};
use crate::trava::Trava;

const CAPACIDADE: usize = 512;

struct Fila {
    dono: Option<Pid>,
    eventos: VecDeque<EventoBruto>,
}

static FILA: Trava<Fila> = Trava::new(Fila {
    dono: None,
    eventos: VecDeque::new(),
});

static SHIFT: AtomicBool = AtomicBool::new(false);
static CTRL: AtomicBool = AtomicBool::new(false);

/// Um evento chegou de um dispositivo.
pub fn chegou(e: EventoBruto) {
    let com_dono = {
        let mut fila = FILA.pegar();
        if fila.dono.is_some() {
            if fila.eventos.len() == CAPACIDADE {
                fila.eventos.pop_front();
            }
            fila.eventos.push_back(e);
            true
        } else {
            false
        }
    };
    if com_dono {
        proc::acordar(Evento::Eventos);
    } else if e.tipo == evento::TECLA {
        para_o_console(e);
    }
}

/// Sem dono dos eventos, a tecla vai para o console.
fn para_o_console(e: EventoBruto) {
    let apertada = e.valor != 0;
    match e.codigo {
        42 | 54 => SHIFT.store(apertada, Ordering::Relaxed),
        29 | 97 => CTRL.store(apertada, Ordering::Relaxed),
        _ if !apertada => {}
        codigo => {
            let sequencia: &[u8] = match codigo {
                103 => b"\x1b[A",
                108 => b"\x1b[B",
                106 => b"\x1b[C",
                105 => b"\x1b[D",
                102 => b"\x1b[H",
                107 => b"\x1b[F",
                111 => b"\x1b[3~",
                96 => b"\n", // Enter do teclado numérico
                _ => {
                    if let Some(mut byte) =
                        crate::teclas::traduzir(codigo, SHIFT.load(Ordering::Relaxed))
                    {
                        if CTRL.load(Ordering::Relaxed) && byte.is_ascii_alphabetic() {
                            byte &= 0x1f;
                        }
                        crate::entrada::colocar(byte);
                    }
                    return;
                }
            };
            for &byte in sequencia {
                crate::entrada::colocar(byte);
            }
        }
    }
}

/// O processo atual pede eventos: se ninguém é dono, passa a ser. Devolve
/// se ele é o dono.
pub fn pegar_dono(pid: Pid) -> bool {
    let mut fila = FILA.pegar();
    match fila.dono {
        None => {
            fila.dono = Some(pid);
            fila.eventos.clear();
            true
        }
        Some(dono) => dono == pid,
    }
}

/// Tira até `destino.len()` eventos da fila. Devolve quantos.
pub fn tirar(destino: &mut [EventoBruto]) -> usize {
    let mut fila = FILA.pegar();
    let n = destino.len().min(fila.eventos.len());
    for (d, e) in destino.iter_mut().zip(fila.eventos.drain(..n)) {
        *d = e;
    }
    n
}

/// O processo terminou: se era o dono, o teclado volta para o console.
/// Chamado com a trava do agendador pega: não acorda ninguém.
pub fn soltar(pid: Pid) {
    let mut fila = FILA.pegar();
    if fila.dono == Some(pid) {
        fila.dono = None;
        fila.eventos.clear();
    }
}
