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
//!
//! Com vários processadores (Etapa 11), outro processador pode ainda ter
//! guardada a tradução de uma pilha que saiu de cena. Por isso a vaga só
//! volta a ser usada depois que todos jogaram fora as traduções guardadas
//! (`traducoes_limpas`, a cada tique), duas épocas depois de liberada.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use super::{JANELA_PILHAS, TAMANHO_JANELA_PILHAS, TAMANHO_PAGINA, fisica};
use crate::arq::MAX_CPUS;
use crate::trava::Trava;

const TAMANHO_VAGA: u64 = 64 * 1024;
pub const TAMANHO_PILHA: u64 = 32 * 1024;

static PROXIMA_VAGA: AtomicU64 = AtomicU64::new(0);
/// As vagas liberadas e a época em que saíram.
static VAGAS_LIVRES: Trava<Vec<(u64, u64)>> = Trava::new(Vec::new());
/// A época avança quando todos os processadores limparam as traduções
/// desde o último avanço.
static EPOCA: AtomicU64 = AtomicU64::new(0);
static VISTO: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

/// O processador `cpu` jogou fora todas as traduções guardadas.
pub fn traducoes_limpas(cpu: usize) {
    let epoca = EPOCA.load(Ordering::Acquire);
    VISTO[cpu].store(epoca, Ordering::Release);
    let ligados = crate::arq::cpus_ligados().min(MAX_CPUS);
    if (0..ligados).all(|c| VISTO[c].load(Ordering::Acquire) >= epoca) {
        let _ = EPOCA.compare_exchange(epoca, epoca + 1, Ordering::AcqRel, Ordering::Relaxed);
    }
}

/// Uma vaga liberada que já pode voltar a ser usada.
fn vaga_livre() -> Option<u64> {
    let mut vagas = VAGAS_LIVRES.pegar();
    let agora = EPOCA.load(Ordering::Acquire);
    let um_so = crate::arq::cpus_ligados() <= 1;
    let i = vagas
        .iter()
        .position(|&(_, saiu)| um_so || agora >= saiu + 2)?;
    Some(vagas.swap_remove(i).0)
}

/// Uma pilha do núcleo. Devolve as páginas quando sai de cena.
pub struct Pilha {
    vaga: u64,
}

impl Pilha {
    pub fn nova() -> Result<Self, super::Erro> {
        let livre = vaga_livre();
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
        VAGAS_LIVRES
            .pegar()
            .push((self.vaga, EPOCA.load(Ordering::Acquire)));
    }
}
