//! Pilhas do núcleo para os processos.
//!
//! Cada processo tem a própria pilha dentro do núcleo: é nela que o núcleo
//! roda quando o processo faz uma chamada de sistema ou é interrompido, e
//! nela fica guardado o estado do processo enquanto ele está parado.
//!
//! As pilhas ficam na janela `JANELA_PILHAS`, uma por vaga de 64 KiB: a
//! metade de cima é a pilha e a de baixo fica sem mapa. Se a pilha
//! transbordar, o acesso cai na parte sem mapa e vira a tela de erro, em
//! vez de estragar a pilha vizinha.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use super::{JANELA_PILHAS, TAMANHO_JANELA_PILHAS, TAMANHO_PAGINA, fisica};
use crate::trava::Trava;

const TAMANHO_VAGA: u64 = 64 * 1024;
pub const TAMANHO_PILHA: u64 = 32 * 1024;

static PROXIMA_VAGA: AtomicU64 = AtomicU64::new(0);
static VAGAS_LIVRES: Trava<Vec<u64>> = Trava::new(Vec::new());

/// Uma pilha do núcleo. Devolve as páginas quando sai de cena.
pub struct Pilha {
    vaga: u64,
}

impl Pilha {
    pub fn nova() -> Result<Self, super::Erro> {
        let livre = VAGAS_LIVRES.pegar().pop();
        let vaga = match livre {
            Some(vaga) => vaga,
            None => {
                let vaga = PROXIMA_VAGA.fetch_add(1, Ordering::Relaxed);
                if (vaga + 1) * TAMANHO_VAGA > TAMANHO_JANELA_PILHAS {
                    return Err(super::Erro::SemMemoria);
                }
                vaga
            }
        };
        let pilha = Pilha { vaga };
        let base = pilha.base();
        for deslocamento in (0..TAMANHO_PILHA).step_by(TAMANHO_PAGINA as usize) {
            let mapeou = fisica::alocar(1)
                .ok_or(super::Erro::SemMemoria)
                .and_then(|fisico| {
                    super::mapear(
                        base + deslocamento,
                        fisico,
                        TAMANHO_PAGINA,
                        super::Tipo::Dados,
                    )
                    .inspect_err(|_| fisica::liberar(fisico, 1))
                });
            // Se falhar no meio, o `drop` da pilha desfaz o que já foi mapeado.
            mapeou?;
        }
        Ok(pilha)
    }

    /// Primeiro endereço da pilha (a parte mapeada).
    fn base(&self) -> u64 {
        JANELA_PILHAS + self.vaga * TAMANHO_VAGA + (TAMANHO_VAGA - TAMANHO_PILHA)
    }

    /// Topo da pilha: ela cresce para baixo a partir daqui.
    pub fn topo(&self) -> u64 {
        self.base() + TAMANHO_PILHA
    }
}

impl Drop for Pilha {
    fn drop(&mut self) {
        let base = self.base();
        for deslocamento in (0..TAMANHO_PILHA).step_by(TAMANHO_PAGINA as usize) {
            if let Some(fisico) = super::desmapear(base + deslocamento) {
                fisica::liberar(fisico, 1);
            }
        }
        VAGAS_LIVRES.pegar().push(self.vaga);
    }
}
