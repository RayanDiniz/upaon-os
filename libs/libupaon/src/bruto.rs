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

    pub unsafe fn chamada(numero: usize, a: [usize; 5]) -> isize {
        let resposta: isize;
        // SEGURANÇA: garantida por quem chama (ver o módulo).
        unsafe {
            asm!(
                "svc #0",
                in("x8") numero,
                inlateout("x0") a[0] => resposta,
                in("x1") a[1],
                in("x2") a[2],
                in("x3") a[3],
                in("x4") a[4],
                options(nostack),
            )
        };
        resposta
    }
}

#[cfg(target_arch = "x86_64")]
mod arq {
    use core::arch::asm;

    pub unsafe fn chamada(numero: usize, a: [usize; 5]) -> isize {
        let resposta: isize;
        // SEGURANÇA: garantida por quem chama (ver o módulo). A instrução
        // `syscall` usa o rcx e o r11 para guardar onde voltar.
        unsafe {
            asm!(
                "syscall",
                inlateout("rax") numero => resposta,
                in("rdi") a[0],
                in("rsi") a[1],
                in("rdx") a[2],
                in("r10") a[3],
                in("r8") a[4],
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
    unsafe { arq::chamada(numero, [0; 5]) }
}

/// Chamada com um argumento.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada1(numero: usize, a: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, [a, 0, 0, 0, 0]) }
}

/// Chamada com dois argumentos.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada2(numero: usize, a: usize, b: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, [a, b, 0, 0, 0]) }
}

/// Chamada com três argumentos.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada3(numero: usize, a: usize, b: usize, c: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, [a, b, c, 0, 0]) }
}

/// Chamada com quatro argumentos.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada4(numero: usize, a: usize, b: usize, c: usize, d: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, [a, b, c, d, 0]) }
}

/// Chamada com cinco argumentos.
///
/// # Segurança
/// Ver o módulo.
pub unsafe fn chamada5(numero: usize, a: usize, b: usize, c: usize, d: usize, e: usize) -> isize {
    // SEGURANÇA: garantida por quem chama.
    unsafe { arq::chamada(numero, [a, b, c, d, e]) }
}
