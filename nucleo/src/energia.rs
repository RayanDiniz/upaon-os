//! A energia do aparelho (Etapa 13): o botão de energia para a interface
//! do celular, apagar e acender a tela e a bateria.
//!
//! No computador, o botão de energia desliga (Etapa 12). No celular, o
//! `vitral` pega o botão: cada aperto vira a tecla `ENERGIA` (116, o
//! `KEY_POWER` do Linux) na fila dos eventos, e ele suspende ou acorda.

use upaon_abi::{EventoBruto, evento};

use crate::proc::Pid;
use crate::trava::Trava;

/// O código da tecla do botão de energia nos eventos crus.
pub const TECLA_ENERGIA: u16 = 116;

/// Quem pegou o botão de energia (o dono da tela, no celular).
static DONO_DO_BOTAO: Trava<Option<Pid>> = Trava::new(None);

/// O dono da tela pega o botão de energia.
pub fn pegar_botao(pid: Pid) -> Result<(), isize> {
    if crate::tela::dono() != Some(pid) {
        return Err(upaon_abi::erro::SEM_PERMISSAO);
    }
    *DONO_DO_BOTAO.pegar() = Some(pid);
    Ok(())
}

/// O botão de energia foi apertado. Devolve `true` quando ele foi para a
/// interface (quem pegou o botão ainda é o dono da tela); com `false`, o
/// núcleo desliga, como no computador.
pub fn botao_apertado() -> bool {
    let dono = *DONO_DO_BOTAO.pegar();
    if dono.is_none() || dono != crate::tela::dono() {
        return false;
    }
    for e in [
        EventoBruto {
            tipo: evento::TECLA,
            codigo: TECLA_ENERGIA,
            valor: 1,
        },
        EventoBruto {
            tipo: evento::SINCRONIA,
            codigo: 0,
            valor: 0,
        },
        EventoBruto {
            tipo: evento::TECLA,
            codigo: TECLA_ENERGIA,
            valor: 0,
        },
        EventoBruto {
            tipo: evento::SINCRONIA,
            codigo: 0,
            valor: 0,
        },
    ] {
        crate::eventos::chegou(e);
    }
    true
}

/// Apaga (`false`) ou acende (`true`) a tela, só para o dono dela. No
/// virtio-gpu, as saídas de vídeo desligam; na tela do firmware, que não
/// desliga, quem apaga é o dono, pintando de preto.
pub fn tela(pid: Pid, acesa: bool) -> Result<(), isize> {
    if crate::tela::dono() != Some(pid) {
        return Err(upaon_abi::erro::SEM_PERMISSAO);
    }
    crate::drivers::virtio_gpu::acender(acesa).map_err(|_| upaon_abi::erro::NAO_SUPORTADO)
}

/// A bateria: a carga (0 a 100) e se está carregando. `None` sem bateria
/// (o QEMU e os PCs de mesa; o PMIC do PinePhone entra na parte 3).
pub fn bateria() -> Option<(u8, bool)> {
    None
}
