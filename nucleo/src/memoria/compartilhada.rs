//! Memória compartilhada com nome (chamada `compartilhar`, Etapa 10): o
//! `vitral` cria a imagem de cada janela, e o app mapeia a mesma memória
//! para desenhar nela. As páginas voltam para a memória livre quando o
//! último processo que a mapeou termina.

use alloc::string::{String, ToString};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

use upaon_abi::erro;

use super::{TAMANHO_PAGINA, fisica};
use crate::trava::Trava;

/// O maior nome aceito.
pub const MAIOR_NOME: usize = 64;
/// O maior pedaço: 64 MiB (uma tela 4K com folga).
const MAIOR_TAMANHO: u64 = 64 << 20;

pub struct Compartilhada {
    pub paginas: Vec<u64>,
    dono: u32,
    convidado: Option<u32>,
}

impl Drop for Compartilhada {
    fn drop(&mut self) {
        for &pagina in &self.paginas {
            fisica::liberar(pagina, 1);
        }
    }
}

static REGISTRO: Trava<Vec<(String, Weak<Compartilhada>)>> = Trava::new(Vec::new());

/// Acha a memória `nome` (se `efetivo` pode usá-la) ou cria uma nova com
/// `tamanho` bytes zerados.
pub fn achar_ou_criar(
    nome: &str,
    tamanho: u64,
    efetivo: u32,
    convidado: Option<u32>,
) -> Result<Arc<Compartilhada>, isize> {
    if nome.is_empty() || nome.len() > MAIOR_NOME {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut registro = REGISTRO.pegar();
    registro.retain(|(_, fraca)| fraca.strong_count() > 0);
    if let Some(existente) = registro
        .iter()
        .find(|(n, _)| n == nome)
        .and_then(|(_, fraca)| fraca.upgrade())
    {
        let pode =
            efetivo == 0 || efetivo == existente.dono || Some(efetivo) == existente.convidado;
        if !pode {
            return Err(erro::SEM_PERMISSAO);
        }
        if tamanho > existente.paginas.len() as u64 * TAMANHO_PAGINA {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        return Ok(existente);
    }
    if tamanho == 0 || tamanho > MAIOR_TAMANHO {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let quantas = tamanho.div_ceil(TAMANHO_PAGINA) as usize;
    let mut paginas = Vec::with_capacity(quantas);
    for _ in 0..quantas {
        match fisica::alocar_zerada(1) {
            Some(pagina) => paginas.push(pagina),
            None => {
                for &p in &paginas {
                    fisica::liberar(p, 1);
                }
                return Err(erro::SEM_MEMORIA);
            }
        }
    }
    let nova = Arc::new(Compartilhada {
        paginas,
        dono: efetivo,
        convidado,
    });
    registro.push((nome.to_string(), Arc::downgrade(&nova)));
    Ok(nova)
}
