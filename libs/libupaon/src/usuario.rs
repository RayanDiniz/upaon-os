//! Quem é o processo: usuário, grupos, e a troca de usuário do `login` e
//! do `elevar`.

use upaon_abi::{Identidade, chamada, usuario::MAXIMO_GRUPOS};

use crate::{Erro, bruto, resultado};

/// O usuário, o usuário efetivo e os grupos do processo.
pub fn quem_sou() -> Identidade {
    let mut identidade = Identidade::default();
    // SEGURANÇA: o núcleo escreve uma `Identidade` no endereço.
    unsafe {
        bruto::chamada1(
            chamada::QUEM_SOU,
            &mut identidade as *mut Identidade as usize,
        )
    };
    identidade
}

/// O processo passa a ser do usuário `uid`, com o grupo `gid` e os grupos
/// extras. Só para a raiz; quem troca não volta a ser raiz.
pub fn trocar(uid: u32, gid: u32, grupos: &[u32]) -> Result<(), Erro> {
    let grupos = &grupos[..grupos.len().min(MAXIMO_GRUPOS)];
    // SEGURANÇA: o núcleo só lê a lista de grupos.
    resultado(unsafe {
        bruto::chamada4(
            chamada::TROCAR_USUARIO,
            uid as usize,
            gid as usize,
            grupos.as_ptr() as usize,
            grupos.len(),
        )
    })
    .map(|_| ())
}

/// Enche `espaco` com bytes sorteados (até 256 de cada vez). Bastam para
/// o sal de uma senha, ainda não para chaves.
pub fn aleatorio(espaco: &mut [u8]) {
    for pedaco in espaco.chunks_mut(256) {
        // SEGURANÇA: o núcleo escreve no máximo `pedaco.len()` bytes.
        unsafe {
            bruto::chamada2(
                chamada::ALEATORIO,
                pedaco.as_mut_ptr() as usize,
                pedaco.len(),
            )
        };
    }
}
