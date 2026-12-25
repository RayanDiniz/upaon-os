//! Chamadas de sistema sem embrulho, para quem precisa passar valores que
//! as funções seguras não deixam (por exemplo, os testes do núcleo).
//!
//! # Segurança
//! O núcleo confere todo endereço recebido, mas a chamada pode escrever na
//! memória do próprio programa: quem chama garante que os endereços e
//! tamanhos fazem sentido.

#[cfg(target_arch = "aarch64")]
mod arq {
    use core::arch::asm;

    pub unsafe fn chamada(numero: usize, a: usize, b: usize, c: usize) -> isize {
        let resposta: isize;
        // SEGURANÇA: garantida por quem chama (ver o módulo).
        unsafe {
            asm!(
                "svc #0",
                in("x8") numero,
                inlateout("x0") a => resposta,
                in("x1") b,
                in("x2") c,
                options(nostack),
            )
        };
        resposta
    }
}

#[cfg(target_arch = "x86_64")]
mod arq {
    use core::arch::asm;

    pub unsafe fn chamada(numero: usize, a: usize, b: usize, c: usize) -> isize {
        let resposta: isize;
        // SEGURANÇA: garantida por quem chama (ver o módulo). A instrução
        // `syscall` usa o rcx e o r11 para guardar onde voltar.
        unsafe {
            asm!(
                "syscall",
                inlateout("rax") numero => resposta,
                in("rdi") a,
                in("rsi") b,
                in("rdx") c,
                lateout("rcx") _,
                lateout("r11") _,
                options(nostack),
            )
        };
        resposta
    }
}

/// Chamada sem argumentos.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada0(numero: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, 0, 0, 0) }
}

/// Chamada com um argumento.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada1(numero: usize, a: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, a, 0, 0) }
}

/// Chamada com dois argumentos.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada2(numero: usize, a: usize, b: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, a, b, 0) }
}

/// Chamada com três argumentos.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada3(numero: usize, a: usize, b: usize, c: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, a, b, c) }
}
