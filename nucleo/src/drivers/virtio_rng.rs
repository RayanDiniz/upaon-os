//! Fonte de entropia virtio (virtio-rng), a do QEMU (`-device
//! virtio-rng-pci`), que lê o sorteio do computador. Alimenta o sorteio do
//! núcleo (`sorteio.rs`).

use super::pci::Funcao;
use super::virtio::{self, Fila, Pedaco, Transporte};
use crate::memoria::{self, fisica};

pub fn reconhece(funcao: &Funcao) -> bool {
    // 0x1005: virtio-rng de transição; 0x1044: só virtio 1.0.
    funcao.fabricante == virtio::FABRICANTE && matches!(funcao.id, 0x1005 | 0x1044)
}

pub struct FonteVirtio {
    fila: Fila,
    pagina: u64,
    _transporte: Transporte,
}

pub fn ligar(funcao: &Funcao) -> Result<FonteVirtio, &'static str> {
    let transporte = Transporte::novo(funcao)?;
    transporte.combinar(0)?;
    let fila = transporte.fila(0, 4)?;
    transporte.pronto();
    let pagina = fisica::alocar_zerada(1).ok_or("sem memória para a fonte de entropia")?;
    Ok(FonteVirtio {
        fila,
        pagina,
        _transporte: transporte,
    })
}

impl FonteVirtio {
    /// Enche `destino` (até uma página) com bytes do dispositivo. Devolve
    /// quantos vieram.
    pub fn ler(&mut self, destino: &mut [u8]) -> usize {
        let quer = destino.len().min(memoria::TAMANHO_PAGINA as usize);
        self.fila.colocar(
            0,
            &Pedaco {
                fisico: self.pagina,
                tamanho: quer as u32,
                escrita: true,
            },
        );
        self.fila.avisar();
        for _ in 0..50_000_000u64 {
            if let Some((_, n)) = self.fila.colher() {
                let n = (n as usize).min(quer);
                let origem = memoria::fisico_para_virtual(self.pagina) as *const u8;
                // SEGURANÇA: a página é desta fonte, está no mapa direto e o
                // dispositivo já terminou de escrever nela.
                unsafe { core::ptr::copy_nonoverlapping(origem, destino.as_mut_ptr(), n) };
                return n;
            }
            core::hint::spin_loop();
        }
        0
    }
}
