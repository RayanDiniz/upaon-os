//! A energia do aparelho (Etapa 13): o botão de energia, apagar e acender a
//! tela e a bateria.

use upaon_abi::{chamada, energia};

use crate::{Erro, bruto, resultado};

/// Pega o botão de energia (só o dono da tela): cada aperto chega como a
/// tecla 116 na fila dos eventos, em vez de desligar.
pub fn pegar_botao() -> Result<(), Erro> {
    // SEGURANÇA: só números.
    resultado(unsafe { bruto::chamada2(chamada::ENERGIA, energia::PEGAR_BOTAO, 0) }).map(|_| ())
}

/// Apaga ou acende a tela (só o dono dela).
pub fn tela(acesa: bool) -> Result<(), Erro> {
    // SEGURANÇA: só números.
    resultado(unsafe { bruto::chamada2(chamada::ENERGIA, energia::TELA, acesa as usize) })
        .map(|_| ())
}

/// A bateria: a carga (0 a 100) e se está carregando; `None` sem bateria.
pub fn bateria() -> Option<(u8, bool)> {
    // SEGURANÇA: só números.
    let r = resultado(unsafe { bruto::chamada2(chamada::ENERGIA, energia::BATERIA, 0) }).ok()?;
    Some(((r & 0xff) as u8, r & energia::CARREGANDO != 0))
}
