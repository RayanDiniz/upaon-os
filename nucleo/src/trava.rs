//! Trava simples (spinlock) para dados compartilhados no núcleo.
//!
//! Por enquanto o núcleo roda num processador só e as interrupções não
//! pegam travas, então uma trava de giro basta.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

pub struct Trava<T> {
    ocupada: AtomicBool,
    valor: UnsafeCell<T>,
}

// SEGURANÇA: o acesso ao valor só acontece com a trava pega, então um
// `Trava<T>` pode ser compartilhado entre contextos se `T` pode ser enviado.
unsafe impl<T: Send> Sync for Trava<T> {}

impl<T> Trava<T> {
    pub const fn new(valor: T) -> Self {
        Self {
            ocupada: AtomicBool::new(false),
            valor: UnsafeCell::new(valor),
        }
    }

    pub fn pegar(&self) -> Guarda<'_, T> {
        while self
            .ocupada
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        Guarda { trava: self }
    }

    /// Tenta pegar sem esperar. Usada no pânico, que não pode travar.
    pub fn tentar(&self) -> Option<Guarda<'_, T>> {
        self.ocupada
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Guarda { trava: self })
    }
}

pub struct Guarda<'a, T> {
    trava: &'a Trava<T>,
}

impl<T> Deref for Guarda<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SEGURANÇA: a guarda existe só enquanto a trava está pega.
        unsafe { &*self.trava.valor.get() }
    }
}

impl<T> DerefMut for Guarda<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SEGURANÇA: a guarda existe só enquanto a trava está pega, e é única.
        unsafe { &mut *self.trava.valor.get() }
    }
}

impl<T> Drop for Guarda<'_, T> {
    fn drop(&mut self) {
        self.trava.ocupada.store(false, Ordering::Release);
    }
}
