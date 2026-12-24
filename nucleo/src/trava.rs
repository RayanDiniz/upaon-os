//! Trava simples (spinlock) para dados compartilhados no núcleo.
//!
//! Por enquanto o núcleo roda num processador só. Desde a Etapa 3 o relógio
//! pode tirar a vez de quem está rodando, então a trava desliga as
//! interrupções enquanto está pega: quem pega uma trava termina o que
//! começou antes de outro processo rodar, e nunca fica esperando por uma
//! trava que o processo parado segura.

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
        let interrupcoes = crate::arq::desligar_interrupcoes_salvando();
        while self
            .ocupada
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        Guarda {
            trava: self,
            interrupcoes,
        }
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
    /// Se as interrupções estavam ligadas antes de pegar a trava.
    interrupcoes: bool,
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
        crate::arq::restaurar_interrupcoes(self.interrupcoes);
    }
}
