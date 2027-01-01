//! Processos: criar, esperar e encerrar.

use alloc::vec::Vec;

use upaon_abi::chamada;

use crate::{Erro, bruto, resultado};

/// O mesmo descritor deste processo (em `criar`).
pub const HERDAR: i64 = -1;

/// Roda o programa `caminho` num processo novo, com os `argumentos` (o
/// primeiro é o nome do programa). `descritores` diz quais descritores
/// deste processo viram a entrada, a saída e os erros do novo (`HERDAR` =
/// os mesmos). Devolve o pid.
pub fn criar(caminho: &str, argumentos: &[&str], descritores: [i64; 3]) -> Result<u32, Erro> {
    let mut juntos = Vec::new();
    for argumento in argumentos {
        juntos.extend_from_slice(argumento.as_bytes());
        juntos.push(0);
    }
    // SEGURANÇA: o núcleo só lê o caminho, os argumentos e os descritores.
    resultado(unsafe {
        bruto::chamada5(
            chamada::CRIAR_PROCESSO,
            caminho.as_ptr() as usize,
            caminho.len(),
            juntos.as_ptr() as usize,
            juntos.len(),
            descritores.as_ptr() as usize,
        )
    })
    .map(|pid| pid as u32)
}

/// Como `criar`, mas o processo novo roda com o usuário `uid`, o grupo
/// `gid` e os grupos extras. Só para a raiz. Num app de fora (um programa
/// com a marca `APP`), `acessos` diz o que ele pode usar (os bits de
/// `abi::acesso`); os outros programas herdam os acessos de quem cria.
pub fn criar_como(
    caminho: &str,
    argumentos: &[&str],
    descritores: [i64; 3],
    uid: u32,
    gid: u32,
    grupos: &[u32],
    acessos: u32,
) -> Result<u32, Erro> {
    let mut juntos = Vec::new();
    for argumento in argumentos {
        juntos.extend_from_slice(argumento.as_bytes());
        juntos.push(0);
    }
    let mut pedido = upaon_abi::PedidoCriar {
        descritores,
        uid,
        gid,
        acessos,
        ..Default::default()
    };
    let quantos = grupos.len().min(pedido.grupos.len());
    pedido.grupos[..quantos].copy_from_slice(&grupos[..quantos]);
    pedido.quantos_grupos = quantos as u32;
    // SEGURANÇA: o núcleo só lê o caminho, os argumentos e o pedido.
    resultado(unsafe {
        bruto::chamada5(
            chamada::CRIAR_COMO,
            caminho.as_ptr() as usize,
            caminho.len(),
            juntos.as_ptr() as usize,
            juntos.len(),
            &pedido as *const upaon_abi::PedidoCriar as usize,
        )
    })
    .map(|pid| pid as u32)
}

/// Troca os acessos (os bits de `abi::acesso`) de um filho deste processo
/// e dos processos que ele criou. Só a raiz, e nunca mais do que ela tem.
pub fn dar_acessos(pid: u32, acessos: u32) -> Result<(), Erro> {
    // SEGURANÇA: só números.
    resultado(unsafe { bruto::chamada2(chamada::DAR_ACESSOS, pid as usize, acessos as usize) })
        .map(|_| ())
}

/// Espera um filho terminar (`pid` 0 = qualquer um). Devolve o pid e o
/// código de saída. Com `sem_bloquear`, devolve `None` se nenhum terminou.
pub fn esperar(pid: u32, sem_bloquear: bool) -> Result<Option<(u32, i64)>, Erro> {
    let mut codigo = 0i64;
    // SEGURANÇA: o núcleo escreve só no `codigo`.
    let terminado = resultado(unsafe {
        bruto::chamada3(
            chamada::ESPERAR,
            pid as usize,
            &mut codigo as *mut i64 as usize,
            sem_bloquear as usize,
        )
    })?;
    Ok((terminado != 0).then_some((terminado as u32, codigo)))
}

/// Encerra o processo `pid`.
pub fn matar(pid: u32) -> Result<(), Erro> {
    // SEGURANÇA: chamada sem ponteiros.
    resultado(unsafe { bruto::chamada1(chamada::MATAR, pid as usize) }).map(|_| ())
}
