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

    /// Acesso sem trava, para a tela de erro: o processador já parou o
    /// resto do trabalho e as interrupções estão desligadas.
    ///
    /// # Segurança
    /// Só no pânico, com as interrupções desligadas e um processador só.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn forcar(&self) -> &mut T {
        // SEGURANÇA: garantida por quem chama (ver acima).
        unsafe { &mut *self.valor.get() }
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
