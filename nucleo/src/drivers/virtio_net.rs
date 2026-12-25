//! Placa de rede virtio (virtio-net), a placa do QEMU.
//!
//! A fila 0 recebe e a fila 1 manda. Cada quadro vai num pedaço de 2 KiB,
//! com o cabeçalho do virtio-net (12 bytes) na frente. O driver deixa todos
//! os pedaços de receber na fila desde o começo; a cada tique do relógio, a
//! pilha de rede pergunta o que chegou (`receber`) e o pedaço volta para a
//! fila logo depois de copiado.

use alloc::boxed::Box;

use super::pci::Funcao;
use super::virtio::{self, Fila, Pedaco, Transporte};
use crate::hal::rede::{MAIOR_QUADRO, Placa};
use crate::memoria::{self, TAMANHO_PAGINA, fisica};

/// O dispositivo diz o MAC na configuração.
const RECURSO_MAC: u64 = 1 << 5;

/// O cabeçalho que vem antes de cada quadro (virtio 1.0).
const TAMANHO_CABECALHO: usize = 12;
const TAMANHO_PEDACO: usize = 2048;
/// Pedaços em cada fila.
const PEDACOS: u16 = 32;
const PAGINAS_POR_FILA: usize = PEDACOS as usize * TAMANHO_PEDACO / TAMANHO_PAGINA as usize;

pub fn reconhece(funcao: &Funcao) -> bool {
    // 0x1000: virtio-net de transição; 0x1041: só virtio 1.0.
    funcao.fabricante == virtio::FABRICANTE && matches!(funcao.id, 0x1000 | 0x1041)
}

pub struct PlacaVirtio {
    mac: [u8; 6],
    recebe: Fila,
    manda: Fila,
    /// Memória física dos pedaços de cada fila.
    pedacos_recebe: u64,
    pedacos_manda: u64,
    /// Pedaços de mandar que o dispositivo ainda não devolveu.
    mandando: u16,
    proximo_manda: u16,
    _transporte: Transporte,
}

pub fn ligar(funcao: &Funcao) -> Result<Box<dyn Placa>, &'static str> {
    let transporte = Transporte::novo(funcao)?;
    let oferecidos = transporte.combinar(RECURSO_MAC)?;
    let recebe = transporte.fila(0, PEDACOS)?;
    let manda = transporte.fila(1, PEDACOS)?;
    if recebe.tamanho() < PEDACOS || manda.tamanho() < PEDACOS {
        return Err("as filas da placa são pequenas demais");
    }
    let mut mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
    if oferecidos & RECURSO_MAC != 0 {
        for (i, byte) in mac.iter_mut().enumerate() {
            // SEGURANÇA: a configuração do virtio-net começa com o MAC, e a
            // região foi mapeada pelo transporte.
            *byte = unsafe { core::ptr::read_volatile((transporte.config + i) as *const u8) };
        }
    }
    let pedacos_recebe =
        fisica::alocar_zerada(PAGINAS_POR_FILA).ok_or("sem memória para a placa de rede")?;
    let pedacos_manda =
        fisica::alocar_zerada(PAGINAS_POR_FILA).ok_or("sem memória para a placa de rede")?;
    let mut placa = PlacaVirtio {
        mac,
        recebe,
        manda,
        pedacos_recebe,
        pedacos_manda,
        mandando: 0,
        proximo_manda: 0,
        _transporte: transporte,
    };
    for i in 0..PEDACOS {
        placa.devolver_para_receber(i);
    }
    placa._transporte.pronto();
    placa.recebe.avisar();
    Ok(Box::new(placa))
}

impl PlacaVirtio {
    fn devolver_para_receber(&mut self, i: u16) {
        self.recebe.colocar(
            i,
            &Pedaco {
                fisico: self.pedacos_recebe + i as u64 * TAMANHO_PEDACO as u64,
                tamanho: TAMANHO_PEDACO as u32,
                escrita: true,
            },
        );
    }

    /// Conta os pedaços de mandar que o dispositivo já devolveu.
    fn colher_enviados(&mut self) {
        while self.manda.colher().is_some() {
            self.mandando = self.mandando.saturating_sub(1);
        }
    }
}

fn pedaco(fisico: u64) -> *mut u8 {
    memoria::fisico_para_virtual(fisico) as *mut u8
}

impl Placa for PlacaVirtio {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }

    fn receber(&mut self, destino: &mut [u8; MAIOR_QUADRO]) -> Option<usize> {
        let (i, escritos) = self.recebe.colher()?;
        let i = i % PEDACOS;
        let n = (escritos as usize)
            .saturating_sub(TAMANHO_CABECALHO)
            .min(MAIOR_QUADRO);
        let origem = pedaco(self.pedacos_recebe + i as u64 * TAMANHO_PEDACO as u64);
        // SEGURANÇA: o pedaço é desta placa, está no mapa direto e o
        // dispositivo já o devolveu; `n` cabe nele e em `destino`.
        unsafe {
            core::ptr::copy_nonoverlapping(origem.add(TAMANHO_CABECALHO), destino.as_mut_ptr(), n);
        }
        self.devolver_para_receber(i);
        self.recebe.avisar();
        Some(n)
    }

    fn pode_enviar(&mut self) -> bool {
        self.colher_enviados();
        self.mandando < PEDACOS
    }

    fn enviar(&mut self, quadro: &[u8]) -> bool {
        if !self.pode_enviar() || quadro.len() > MAIOR_QUADRO {
            return false;
        }
        // O dispositivo devolve os pedaços na ordem em que foram mandados,
        // então o próximo da volta está livre.
        let i = self.proximo_manda % PEDACOS;
        let fisico = self.pedacos_manda + i as u64 * TAMANHO_PEDACO as u64;
        let destino = pedaco(fisico);
        // SEGURANÇA: o pedaço é desta placa e o dispositivo não está com ele.
        unsafe {
            core::ptr::write_bytes(destino, 0, TAMANHO_CABECALHO);
            core::ptr::copy_nonoverlapping(
                quadro.as_ptr(),
                destino.add(TAMANHO_CABECALHO),
                quadro.len(),
            );
        }
        self.manda.colocar(
            i,
            &Pedaco {
                fisico,
                tamanho: (TAMANHO_CABECALHO + quadro.len()) as u32,
                escrita: false,
            },
        );
        self.manda.avisar();
        self.proximo_manda = self.proximo_manda.wrapping_add(1);
        self.mandando += 1;
        true
    }
}
