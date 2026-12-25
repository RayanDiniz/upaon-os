//! Disco virtio (virtio-blk), o disco do QEMU.

use alloc::sync::Arc;

use super::pci::Funcao;
use super::virtio::{self, Fila, Pedaco, Transporte};
use crate::hal::armazenamento::{Disco, ErroDisco, TAMANHO_SETOR};
use crate::memoria::{self, TAMANHO_PAGINA, fisica};
use crate::trava::Trava;

/// O disco só deixa ler.
const RECURSO_SO_LEITURA: u64 = 1 << 5;
/// O disco aceita o pedido de gravar o que está no cache.
const RECURSO_DESCARREGAR: u64 = 1 << 9;

const PEDIDO_LER: u32 = 0;
const PEDIDO_ESCREVER: u32 = 1;
const PEDIDO_DESCARREGAR: u32 = 4;

/// Páginas do espaço de troca com o disco: até 64 KiB por pedido.
const PAGINAS_DADOS: usize = 16;
const MAXIMO_POR_PEDIDO: usize = PAGINAS_DADOS * TAMANHO_PAGINA as usize;

pub fn reconhece(funcao: &Funcao) -> bool {
    // 0x1001: virtio-blk de transição; 0x1042: só virtio 1.0.
    funcao.fabricante == virtio::FABRICANTE && matches!(funcao.id, 0x1001 | 0x1042)
}

struct Estado {
    fila: Fila,
    /// Página com o cabeçalho do pedido (16 bytes) e, no fim, o resultado.
    cabecalho: u64,
    /// Espaço de troca para os dados (`PAGINAS_DADOS` páginas seguidas).
    dados: u64,
}

pub struct DiscoVirtio {
    setores: u64,
    so_leitura: bool,
    descarregar: bool,
    estado: Trava<Estado>,
    _transporte: Transporte,
}

pub fn ligar(funcao: &Funcao) -> Result<Arc<dyn Disco>, &'static str> {
    let transporte = Transporte::novo(funcao)?;
    let oferecidos = transporte.combinar(RECURSO_SO_LEITURA | RECURSO_DESCARREGAR)?;
    let fila = transporte.fila(0, 8)?;
    transporte.pronto();
    // SEGURANÇA: a configuração do virtio-blk começa com a capacidade em
    // setores de 512 bytes (u64), e a região foi mapeada pelo transporte.
    let setores = unsafe { core::ptr::read_volatile(transporte.config as *const u64) };
    let cabecalho = fisica::alocar_zerada(1).ok_or("sem memória para o disco")?;
    let dados = fisica::alocar_zerada(PAGINAS_DADOS).ok_or("sem memória para o disco")?;
    Ok(Arc::new(DiscoVirtio {
        setores,
        so_leitura: oferecidos & RECURSO_SO_LEITURA != 0,
        descarregar: oferecidos & RECURSO_DESCARREGAR != 0,
        estado: Trava::new(Estado {
            fila,
            cabecalho,
            dados,
        }),
        _transporte: transporte,
    }))
}

impl Estado {
    /// Faz um pedido com até `MAXIMO_POR_PEDIDO` bytes no espaço de troca.
    fn pedido(&mut self, tipo: u32, setor: u64, bytes: usize) -> Result<(), ErroDisco> {
        let cabecalho = memoria::fisico_para_virtual(self.cabecalho) as *mut u8;
        // SEGURANÇA: a página do cabeçalho é deste disco e está no mapa direto.
        unsafe {
            core::ptr::write_volatile(cabecalho as *mut u32, tipo);
            core::ptr::write_volatile(cabecalho.add(4) as *mut u32, 0);
            core::ptr::write_volatile(cabecalho.add(8) as *mut u64, setor);
            core::ptr::write_volatile(cabecalho.add(16), 0xff);
        }
        let mut pedacos = [
            Pedaco {
                fisico: self.cabecalho,
                tamanho: 16,
                escrita: false,
            },
            Pedaco {
                fisico: self.dados,
                tamanho: bytes as u32,
                escrita: tipo == PEDIDO_LER,
            },
            Pedaco {
                fisico: self.cabecalho + 16,
                tamanho: 1,
                escrita: true,
            },
        ];
        let usados: &mut [Pedaco] = if bytes == 0 {
            pedacos.swap(1, 2);
            &mut pedacos[..2]
        } else {
            &mut pedacos
        };
        self.fila
            .enviar(usados)
            .map_err(|_| ErroDisco::SemResposta)?;
        // SEGURANÇA: a mesma de cima.
        match unsafe { core::ptr::read_volatile(cabecalho.add(16)) } {
            0 => Ok(()),
            _ => Err(ErroDisco::Falhou),
        }
    }

    fn troca(&self) -> *mut u8 {
        memoria::fisico_para_virtual(self.dados) as *mut u8
    }
}

impl Disco for DiscoVirtio {
    fn setores(&self) -> u64 {
        self.setores
    }

    fn so_leitura(&self) -> bool {
        self.so_leitura
    }

    fn ler(&self, setor: u64, destino: &mut [u8]) -> Result<(), ErroDisco> {
        conferir(self.setores, setor, destino.len())?;
        let mut estado = self.estado.pegar();
        for (i, pedaco) in destino.chunks_mut(MAXIMO_POR_PEDIDO).enumerate() {
            let inicio = setor + (i * MAXIMO_POR_PEDIDO / TAMANHO_SETOR) as u64;
            estado.pedido(PEDIDO_LER, inicio, pedaco.len())?;
            // SEGURANÇA: o espaço de troca tem `MAXIMO_POR_PEDIDO` bytes.
            unsafe {
                core::ptr::copy_nonoverlapping(estado.troca(), pedaco.as_mut_ptr(), pedaco.len())
            };
        }
        Ok(())
    }

    fn escrever(&self, setor: u64, origem: &[u8]) -> Result<(), ErroDisco> {
        if self.so_leitura {
            return Err(ErroDisco::SoLeitura);
        }
        conferir(self.setores, setor, origem.len())?;
        let mut estado = self.estado.pegar();
        for (i, pedaco) in origem.chunks(MAXIMO_POR_PEDIDO).enumerate() {
            let inicio = setor + (i * MAXIMO_POR_PEDIDO / TAMANHO_SETOR) as u64;
            // SEGURANÇA: a mesma de `ler`.
            unsafe {
                core::ptr::copy_nonoverlapping(pedaco.as_ptr(), estado.troca(), pedaco.len())
            };
            estado.pedido(PEDIDO_ESCREVER, inicio, pedaco.len())?;
        }
        Ok(())
    }

    fn descarregar(&self) -> Result<(), ErroDisco> {
        if !self.descarregar || self.so_leitura {
            return Ok(());
        }
        self.estado.pegar().pedido(PEDIDO_DESCARREGAR, 0, 0)
    }
}

fn conferir(setores: u64, setor: u64, bytes: usize) -> Result<(), ErroDisco> {
    if !bytes.is_multiple_of(TAMANHO_SETOR) {
        return Err(ErroDisco::TamanhoInvalido);
    }
    match setor.checked_add((bytes / TAMANHO_SETOR) as u64) {
        Some(fim) if fim <= setores => Ok(()),
        _ => Err(ErroDisco::ForaDoDisco),
    }
}
