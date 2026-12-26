//! Teclado, mouse e toque virtio (virtio-input) do QEMU (Etapa 10):
//! `virtio-keyboard-pci` e `virtio-tablet-pci`. O tablet manda a posição
//! absoluta do ponteiro, como uma tela de toque.
//!
//! O driver deixa vários espaços de 8 bytes na fila de eventos, e a cada
//! tique do relógio confere o que voltou (`sondar`). As posições absolutas
//! são levadas para de 0 a `MAXIMO_ABSOLUTO`, com a faixa que o próprio
//! dispositivo informa. Especificação: seção 5.8 de
//! <https://docs.oasis-open.org/virtio/virtio/v1.2/virtio-v1.2.html>

use alloc::vec::Vec;

use upaon_abi::{EventoBruto, evento};

use super::pci::Funcao;
use super::virtio::{self, Fila, Pedaco, Transporte};
use crate::memoria::{self, fisica};
use crate::trava::Trava;

pub fn reconhece(funcao: &Funcao) -> bool {
    // 0x1052: virtio-input (só virtio 1.0).
    funcao.fabricante == virtio::FABRICANTE && funcao.id == 0x1052
}

const ESPACOS: u16 = 64;
const TAMANHO_EVENTO: usize = 8;

// Configuração do dispositivo.
const SELECAO: usize = 0;
const SUBSELECAO: usize = 1;
const TAMANHO: usize = 2;
const DADOS: usize = 8;
const CFG_NOME: u8 = 0x01;
const CFG_INFO_ABSOLUTO: u8 = 0x12;

struct Dispositivo {
    fila: Fila,
    /// Os espaços dos eventos, um atrás do outro numa página.
    pagina: u64,
    /// Mínimo e máximo de cada eixo absoluto (X e Y).
    /// A faixa dos eixos X, Y, X do dedo e Y do dedo.
    faixas: [(i32, i32); 4],
    _transporte: Transporte,
}

static DISPOSITIVOS: Trava<Vec<Dispositivo>> = Trava::new(Vec::new());

fn ler_config(transporte: &Transporte, selecao: u8, subselecao: u8) -> Vec<u8> {
    let base = transporte.config;
    // SEGURANÇA: a configuração do dispositivo foi mapeada pelo transporte.
    unsafe {
        core::ptr::write_volatile((base + SELECAO) as *mut u8, selecao);
        core::ptr::write_volatile((base + SUBSELECAO) as *mut u8, subselecao);
        let tamanho = core::ptr::read_volatile((base + TAMANHO) as *const u8) as usize;
        (0..tamanho.min(128))
            .map(|i| core::ptr::read_volatile((base + DADOS + i) as *const u8))
            .collect()
    }
}

/// Os eixos de posição, levados para de 0 a `MAXIMO_ABSOLUTO`.
const EIXOS: [u16; 4] = [
    evento::EIXO_X,
    evento::EIXO_Y,
    evento::DEDO_X,
    evento::DEDO_Y,
];

/// Liga o dispositivo. Devolve o nome que ele informa.
pub fn ligar(funcao: &Funcao) -> Result<alloc::string::String, &'static str> {
    let transporte = Transporte::novo(funcao)?;
    transporte.combinar(0)?;
    let mut fila = transporte.fila(0, ESPACOS)?;
    let nome = alloc::string::String::from_utf8_lossy(&ler_config(&transporte, CFG_NOME, 0))
        .trim_end_matches(['\0', ' '])
        .into();
    let mut faixas = [(0, evento::MAXIMO_ABSOLUTO); 4];
    for (eixo, faixa) in EIXOS.iter().zip(faixas.iter_mut()) {
        let info = ler_config(&transporte, CFG_INFO_ABSOLUTO, *eixo as u8);
        if info.len() >= 8 {
            let minimo = i32::from_le_bytes(info[0..4].try_into().unwrap());
            let maximo = i32::from_le_bytes(info[4..8].try_into().unwrap());
            if maximo > minimo {
                *faixa = (minimo, maximo);
            }
        }
    }
    let pagina = fisica::alocar_zerada(1).ok_or("sem memória para o dispositivo de entrada")?;
    for i in 0..fila.tamanho().min(ESPACOS) {
        fila.colocar(i, &espaco(pagina, i));
    }
    fila.avisar();
    transporte.pronto();
    DISPOSITIVOS.pegar().push(Dispositivo {
        fila,
        pagina,
        faixas,
        _transporte: transporte,
    });
    Ok(nome)
}

fn espaco(pagina: u64, indice: u16) -> Pedaco {
    Pedaco {
        fisico: pagina + (indice as usize * TAMANHO_EVENTO) as u64,
        tamanho: TAMANHO_EVENTO as u32,
        escrita: true,
    }
}

/// A cada tique: tira os eventos que chegaram e devolve os espaços à fila.
pub fn sondar() {
    let mut chegados: [EventoBruto; 32] = [EventoBruto::default(); 32];
    let mut n = 0;
    {
        let mut dispositivos = DISPOSITIVOS.pegar();
        for d in dispositivos.iter_mut() {
            let mut devolveu = false;
            while n < chegados.len() {
                let Some((indice, _)) = d.fila.colher() else {
                    break;
                };
                let origem = memoria::fisico_para_virtual(d.pagina) as *const u8;
                let mut bytes = [0u8; TAMANHO_EVENTO];
                // SEGURANÇA: o espaço é deste driver, e o dispositivo já
                // terminou de escrever nele.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        origem.add(indice as usize * TAMANHO_EVENTO),
                        bytes.as_mut_ptr(),
                        TAMANHO_EVENTO,
                    )
                };
                let mut e = EventoBruto {
                    tipo: u16::from_le_bytes([bytes[0], bytes[1]]),
                    codigo: u16::from_le_bytes([bytes[2], bytes[3]]),
                    valor: i32::from_le_bytes(bytes[4..8].try_into().unwrap()),
                };
                let eixo = EIXOS.iter().position(|&c| c == e.codigo);
                if e.tipo == evento::ABSOLUTO
                    && let Some(eixo) = eixo
                {
                    let (minimo, maximo) = d.faixas[eixo];
                    let v = (e.valor.clamp(minimo, maximo) - minimo) as i64;
                    e.valor =
                        (v * evento::MAXIMO_ABSOLUTO as i64 / (maximo - minimo) as i64) as i32;
                }
                chegados[n] = e;
                n += 1;
                d.fila.colocar(indice, &espaco(d.pagina, indice));
                devolveu = true;
            }
            if devolveu {
                d.fila.avisar();
            }
        }
    }
    // Fora da trava dos dispositivos: entregar pode acordar processos.
    for &e in &chegados[..n] {
        crate::eventos::chegou(e);
    }
}
