//! Heap do núcleo: o alocador por trás de `Box`, `Vec` e `String`.
//!
//! Fica numa janela própria do espaço virtual. Começa pequeno e cresce
//! sozinho: quando falta espaço, pede páginas físicas e as mapeia no fim
//! do heap. O algoritmo de lista de blocos livres vem da biblioteca
//! `linked_list_allocator`.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::{self, NonNull};

use linked_list_allocator::Heap;

use super::{JANELA_HEAP, TAMANHO_JANELA_HEAP, TAMANHO_PAGINA};
use crate::trava::Trava;

const TAMANHO_INICIAL: u64 = 256 * 1024;
/// O heap cresce pelo menos isso de cada vez.
const CRESCIMENTO_MINIMO: u64 = 1024 * 1024;

struct Alocador {
    heap: Trava<Heap>,
}

#[global_allocator]
static ALOCADOR: Alocador = Alocador {
    heap: Trava::new(Heap::empty()),
};

/// Mapeia as primeiras páginas do heap e começa a usá-lo.
pub fn iniciar() {
    super::mapear_novas(JANELA_HEAP, TAMANHO_INICIAL).expect("sem memória para o heap do núcleo");
    // SEGURANÇA: a região acabou de ser mapeada, só para o heap.
    unsafe {
        ALOCADOR
            .heap
            .pegar()
            .init(JANELA_HEAP as *mut u8, TAMANHO_INICIAL as usize)
    };
}

/// (bytes em uso, tamanho atual do heap).
pub fn uso() -> (usize, usize) {
    let heap = ALOCADOR.heap.pegar();
    (heap.used(), heap.size())
}

fn crescer(heap: &mut Heap, layout: Layout) -> bool {
    let pedido = (layout.size() + layout.align()) as u64;
    let quanto = pedido
        .max(CRESCIMENTO_MINIMO)
        .next_multiple_of(TAMANHO_PAGINA);
    let topo = heap.top() as u64;
    if topo + quanto > JANELA_HEAP + TAMANHO_JANELA_HEAP {
        return false;
    }
    if super::mapear_novas(topo, quanto).is_err() {
        return false;
    }
    // SEGURANÇA: as páginas logo depois do topo acabaram de ser mapeadas.
    unsafe { heap.extend(quanto as usize) };
    true
}

// SEGURANÇA: o heap só é usado com a trava pega, e cada bloco entregue fica
// reservado até voltar por `dealloc`.
unsafe impl GlobalAlloc for Alocador {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let mut heap = self.heap.pegar();
        if let Ok(bloco) = heap.allocate_first_fit(layout) {
            return bloco.as_ptr();
        }
        if crescer(&mut heap, layout)
            && let Ok(bloco) = heap.allocate_first_fit(layout)
        {
            return bloco.as_ptr();
        }
        ptr::null_mut()
    }

    unsafe fn dealloc(&self, bloco: *mut u8, layout: Layout) {
        if let Some(bloco) = NonNull::new(bloco) {
            // SEGURANÇA: o bloco veio de `alloc` com este mesmo layout.
            unsafe { self.heap.pegar().deallocate(bloco, layout) };
        }
    }
}
