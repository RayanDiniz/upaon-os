//! A tela, os eventos crus de entrada e a memória compartilhada (Etapa 10).
//! Quem usa as três primeiras é o `vitral` e o serviço `entrada`; os apps
//! usam a `libtela`, que conversa com o `vitral`.

use upaon_abi::{EventoBruto, InfoTela, chamada};

use crate::{Erro, bruto, resultado};

/// Pega a tela inteira para o processo (só a raiz, um por vez).
pub fn abrir() -> Result<InfoTela, Erro> {
    let mut info = InfoTela::default();
    // SEGURANÇA: `info` é um `InfoTela` deste processo, que o núcleo preenche.
    resultado(unsafe {
        bruto::chamada1(chamada::ABRIR_TELA, &mut info as *mut InfoTela as usize)
    })?;
    Ok(info)
}

/// Manda para a tela o que foi desenhado no retângulo.
pub fn trocar_quadro(x: u32, y: u32, largura: u32, altura: u32) -> Result<(), Erro> {
    // SEGURANÇA: só números.
    resultado(unsafe {
        bruto::chamada4(
            chamada::TROCAR_QUADRO,
            x as usize,
            y as usize,
            largura as usize,
            altura as usize,
        )
    })
    .map(|_| ())
}

/// Lê eventos crus, esperando até `espera_ms`. Devolve quantos vieram.
pub fn ler_eventos(destino: &mut [EventoBruto], espera_ms: u64) -> Result<usize, Erro> {
    // SEGURANÇA: `destino` é deste processo e cabe `destino.len()` eventos.
    resultado(unsafe {
        bruto::chamada3(
            chamada::LER_EVENTOS,
            destino.as_mut_ptr() as usize,
            destino.len(),
            espera_ms as usize,
        )
    })
}

/// Cria (ou mapeia, se já existe) a memória compartilhada `nome`. Devolve
/// o endereço; a memória fica com o processo até ele terminar.
pub fn compartilhar(nome: &str, tamanho: usize, convidado: Option<u32>) -> Result<*mut u8, Erro> {
    // SEGURANÇA: `nome` é deste processo; o resto são números.
    resultado(unsafe {
        bruto::chamada4(
            chamada::COMPARTILHAR,
            nome.as_ptr() as usize,
            nome.len(),
            tamanho,
            convidado.map_or(usize::MAX, |u| u as usize),
        )
    })
    .map(|endereco| endereco as *mut u8)
}

/// Tira do processo um mapa de [`compartilhar`] (o endereço que ele deu).
pub fn desmapear(endereco: *mut u8) -> Result<(), Erro> {
    // SEGURANÇA: quem chama não usa mais a memória desse endereço.
    resultado(unsafe { bruto::chamada1(chamada::DESMAPEAR, endereco as usize) }).map(|_| ())
}
