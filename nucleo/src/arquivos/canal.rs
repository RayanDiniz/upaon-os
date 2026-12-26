//! Canais (pipes): o que um processo escreve numa ponta, outro lê na outra.
//!
//! O canal guarda até 4 KiB. Quem lê de um canal vazio espera alguém
//! escrever; se ninguém mais tem a ponta de escrita, a leitura devolve 0
//! (fim). Quem escreve num canal cheio espera alguém ler; se ninguém mais
//! tem a ponta de leitura, a escrita dá `CANAL_FECHADO`.
//!
//! Uma escrita de até `INTEIRA` bytes entra inteira ou espera: nunca fica
//! pela metade. Assim vários processos podem escrever mensagens pequenas no
//! mesmo canal sem misturar os pedaços (o `vitral` recebe por um canal só
//! as mensagens do serviço `entrada` e de todos os apps).

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};

use upaon_abi::erro;

use crate::proc::{self, Evento};
use crate::trava::Trava;

const CAPACIDADE: usize = 4096;
/// Até quantos bytes uma escrita entra inteira.
pub const INTEIRA: usize = 512;

static PROXIMO_ID: AtomicU64 = AtomicU64::new(1);

pub struct Canal {
    id: u64,
    estado: Trava<Estado>,
}

struct Estado {
    bytes: VecDeque<u8>,
    leitores: usize,
    escritores: usize,
}

/// O resultado de tentar sem esperar.
pub enum Tentativa {
    Feito(usize),
    Esperar(Evento),
    Erro(isize),
}

/// Cria um canal e devolve as duas pontas.
pub fn criar() -> (PontaLeitura, PontaEscrita) {
    let canal = Arc::new(Canal {
        id: PROXIMO_ID.fetch_add(1, Ordering::Relaxed),
        estado: Trava::new(Estado {
            bytes: VecDeque::new(),
            leitores: 1,
            escritores: 1,
        }),
    });
    (PontaLeitura(canal.clone()), PontaEscrita(canal))
}

pub struct PontaLeitura(Arc<Canal>);
pub struct PontaEscrita(Arc<Canal>);

impl PontaLeitura {
    pub fn tentar_ler(&self, espaco: &mut [u8]) -> Tentativa {
        let mut estado = self.0.estado.pegar();
        if estado.bytes.is_empty() {
            return if estado.escritores == 0 {
                Tentativa::Feito(0)
            } else {
                Tentativa::Esperar(Evento::Canal(self.0.id))
            };
        }
        let n = espaco.len().min(estado.bytes.len());
        for (destino, byte) in espaco.iter_mut().zip(estado.bytes.drain(..n)) {
            *destino = byte;
        }
        drop(estado);
        // Quem esperava espaço para escrever pode continuar.
        proc::acordar(Evento::Canal(self.0.id));
        Tentativa::Feito(n)
    }
}

impl PontaEscrita {
    pub fn tentar_escrever(&self, bytes: &[u8]) -> Tentativa {
        let mut estado = self.0.estado.pegar();
        if estado.leitores == 0 {
            return Tentativa::Erro(erro::CANAL_FECHADO);
        }
        let livre = CAPACIDADE - estado.bytes.len();
        let n = bytes.len().min(livre);
        if n == 0 || (bytes.len() <= INTEIRA && n < bytes.len()) {
            return Tentativa::Esperar(Evento::Canal(self.0.id));
        }
        estado.bytes.extend(&bytes[..n]);
        drop(estado);
        proc::acordar(Evento::Canal(self.0.id));
        Tentativa::Feito(n)
    }
}

impl Drop for PontaLeitura {
    fn drop(&mut self) {
        self.0.estado.pegar().leitores -= 1;
        proc::acordar(Evento::Canal(self.0.id));
    }
}

impl Drop for PontaEscrita {
    fn drop(&mut self) {
        self.0.estado.pegar().escritores -= 1;
        proc::acordar(Evento::Canal(self.0.id));
    }
}
