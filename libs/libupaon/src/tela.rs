//! A tela, os eventos crus de entrada e a memória compartilhada (Etapa 10).
//! Quem usa as três primeiras é o `vitral` e o serviço `entrada`; os apps
//! usam a `libtela`, que conversa com o `vitral`.

pub use upaon_abi::SaidaTela;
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

/// As resoluções que a tela aceita e se a troca vale na hora (sem
/// reiniciar). Etapa 12e.
pub fn modos() -> Result<(alloc::vec::Vec<(u32, u32)>, bool), Erro> {
    let mut lista = [0u32; 2 * 64];
    // SEGURANÇA: `lista` é deste processo e cabe 64 pares.
    let resposta = resultado(unsafe {
        bruto::chamada2(chamada::MODOS_TELA, lista.as_mut_ptr() as usize, 64)
    })?;
    let na_hora = resposta & upaon_abi::MODOS_NA_HORA != 0;
    let quantos = (resposta & !upaon_abi::MODOS_NA_HORA).min(64);
    let modos = (0..quantos)
        .map(|i| (lista[2 * i], lista[2 * i + 1]))
        .collect();
    Ok((modos, na_hora))
}

/// Troca a resolução na hora. Depois, pegue a tela de novo com [`abrir`].
pub fn mudar(largura: u32, altura: u32) -> Result<(), Erro> {
    // SEGURANÇA: só números.
    resultado(unsafe { bruto::chamada2(chamada::MUDAR_TELA, largura as usize, altura as usize) })
        .map(|_| ())
}

/// As saídas de vídeo (os monitores), na ordem: onde cada uma fica na tela,
/// o tamanho em uso (0 quando desligada), o que o monitor prefere e se há
/// monitor nela. Etapa 12e.
pub fn saidas() -> Result<alloc::vec::Vec<upaon_abi::SaidaTela>, Erro> {
    let mut lista = [upaon_abi::SaidaTela::default(); 8];
    // SEGURANÇA: `lista` é deste processo e cabe 8 saídas.
    let quantas = resultado(unsafe {
        bruto::chamada2(
            chamada::SAIDAS_TELA,
            lista.as_mut_ptr() as usize,
            lista.len(),
        )
    })?;
    Ok(lista[..quantas.min(lista.len())].to_vec())
}

/// Liga, desliga e muda o tamanho dos monitores: um tamanho por saída, na
/// ordem (`None` desliga; a primeira fica ligada). Depois, pegue a tela de
/// novo com [`abrir`]. Etapa 12e.
pub fn arrumar(tamanhos: &[Option<(u32, u32)>]) -> Result<(), Erro> {
    let pares: alloc::vec::Vec<u32> = tamanhos
        .iter()
        .flat_map(|t| {
            let (l, a) = t.unwrap_or((0, 0));
            [l, a]
        })
        .collect();
    // SEGURANÇA: `pares` é deste processo e tem dois `u32` por saída.
    resultado(unsafe {
        bruto::chamada2(
            chamada::ARRUMAR_TELA,
            pares.as_ptr() as usize,
            tamanhos.len(),
        )
    })
    .map(|_| ())
}
