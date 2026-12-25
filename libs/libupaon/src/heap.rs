//! O heap dos programas: `Box`, `Vec` e `String`.
//!
//! Começa vazio e cresce pedindo memória ao núcleo com `mapear`, sempre
//! logo depois do fim atual (o núcleo entrega os mapas em sequência). O
//! algoritmo de blocos livres é o da `linked_list_allocator`, o mesmo do
//! heap do núcleo. Um programa tem uma linha de execução só, então não
//! precisa de trava.

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::ptr::{self, NonNull};

use linked_list_allocator::Heap;
use upaon_abi::chamada;

use crate::bruto;

const CRESCIMENTO_MINIMO: usize = 64 * 1024;
const PAGINA: usize = 4096;

struct Alocador {
    heap: UnsafeCell<Heap>,
}

// SEGURANÇA: o programa tem uma linha de execução só.
unsafe impl Sync for Alocador {}

#[global_allocator]
static ALOCADOR: Alocador = Alocador {
    heap: UnsafeCell::new(Heap::empty()),
};

/// Pede `tamanho` bytes novos ao núcleo e devolve onde ficaram.
fn mapear(tamanho: usize) -> Option<usize> {
    // SEGURANÇA: `mapear` só cria páginas novas no processo.
    let endereco = unsafe { bruto::chamada1(chamada::MAPEAR, tamanho) };
    (endereco > 0).then_some(endereco as usize)
}

fn crescer(heap: &mut Heap, layout: Layout) -> bool {
    let quanto = (layout.size() + layout.align())
        .max(CRESCIMENTO_MINIMO)
        .next_multiple_of(PAGINA);
    let Some(novo) = mapear(quanto) else {
        return false;
    };
    if heap.size() == 0 {
        // SEGURANÇA: a região acabou de ser mapeada, só para o heap.
        unsafe { heap.init(novo as *mut u8, quanto) };
    } else if novo == heap.top() as usize {
        // SEGURANÇA: as páginas logo depois do topo acabaram de ser mapeadas.
        unsafe { heap.extend(quanto) };
    } else {
        // O núcleo não entregou logo depois do fim: por enquanto, não cresce.
        return false;
    }
    true
}

// SEGURANÇA: cada bloco entregue fica reservado até voltar por `dealloc`.
unsafe impl GlobalAlloc for Alocador {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SEGURANÇA: uma linha de execução só, e nenhuma chamada abaixo
        // volta a entrar no alocador.
        let heap = unsafe { &mut *self.heap.get() };
        if let Ok(bloco) = heap.allocate_first_fit(layout) {
            return bloco.as_ptr();
        }
        if crescer(heap, layout)
            && let Ok(bloco) = heap.allocate_first_fit(layout)
        {
            return bloco.as_ptr();
        }
        ptr::null_mut()
    }

    unsafe fn dealloc(&self, bloco: *mut u8, layout: Layout) {
        if let Some(bloco) = NonNull::new(bloco) {
            // SEGURANÇA: o bloco veio de `alloc` com este mesmo layout.
            unsafe { (*self.heap.get()).deallocate(bloco, layout) };
        }
    }
}
