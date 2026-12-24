//! Valor definido uma vez só, no início do núcleo, e lido depois por todo
//! o resto (por exemplo, o que foi lido do hardware).

use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU8, Ordering};

const VAZIO: u8 = 0;
const GRAVANDO: u8 = 1;
const PRONTO: u8 = 2;

pub struct UmaVez<T> {
    estado: AtomicU8,
    valor: UnsafeCell<MaybeUninit<T>>,
}

// SEGURANÇA: o valor só é escrito uma vez, antes de ser marcado como
// pronto, e depois só é lido.
unsafe impl<T: Send + Sync> Sync for UmaVez<T> {}

impl<T> UmaVez<T> {
    pub const fn new() -> Self {
        Self {
            estado: AtomicU8::new(VAZIO),
            valor: UnsafeCell::new(MaybeUninit::uninit()),
        }
    }

    /// Guarda o valor. Uma segunda chamada é um erro do núcleo.
    pub fn definir(&self, valor: T) {
        if self
            .estado
            .compare_exchange(VAZIO, GRAVANDO, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            panic!("valor de uma vez só definido duas vezes");
        }
        // SEGURANÇA: só quem trocou VAZIO por GRAVANDO chega aqui.
        unsafe { (*self.valor.get()).write(valor) };
        self.estado.store(PRONTO, Ordering::Release);
    }

    pub fn pegar(&self) -> Option<&T> {
        if self.estado.load(Ordering::Acquire) == PRONTO {
            // SEGURANÇA: o valor foi escrito antes de o estado virar PRONTO
            // e nunca mais muda.
            Some(unsafe { (*self.valor.get()).assume_init_ref() })
        } else {
            None
        }
    }
}
