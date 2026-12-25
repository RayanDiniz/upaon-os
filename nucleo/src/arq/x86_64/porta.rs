//! Portas de entrada e saída (instruções `in` e `out`).

/// Escreve um byte numa porta de E/S.
///
/// # Segurança
/// Escrever na porta errada pode mexer em qualquer dispositivo da máquina.
/// Quem chama garante que a porta é a do dispositivo pretendido.
pub unsafe fn escrever_u8(porta: u16, valor: u8) {
    // SEGURANÇA: repassada a quem chama, conforme a documentação acima.
    unsafe {
        core::arch::asm!("out dx, al", in("dx") porta, in("al") valor, options(nomem, nostack, preserves_flags));
    }
}

/// Lê um byte de uma porta de E/S.
///
/// # Segurança
/// Ler algumas portas muda o estado do dispositivo. Quem chama garante que
/// a porta é a do dispositivo pretendido.
pub unsafe fn ler_u8(porta: u16) -> u8 {
    let valor: u8;
    // SEGURANÇA: repassada a quem chama, conforme a documentação acima.
    unsafe {
        core::arch::asm!("in al, dx", out("al") valor, in("dx") porta, options(nomem, nostack, preserves_flags));
    }
    valor
}

/// Escreve 16 bits numa porta de E/S.
///
/// # Segurança
/// A mesma de [`escrever_u8`].
pub unsafe fn escrever_u16(porta: u16, valor: u16) {
    // SEGURANÇA: repassada a quem chama, conforme a documentação acima.
    unsafe {
        core::arch::asm!("out dx, ax", in("dx") porta, in("ax") valor, options(nomem, nostack, preserves_flags));
    }
}

/// Lê 16 bits de uma porta de E/S.
///
/// # Segurança
/// A mesma de [`ler_u8`].
pub unsafe fn ler_u16(porta: u16) -> u16 {
    let valor: u16;
    // SEGURANÇA: repassada a quem chama, conforme a documentação acima.
    unsafe {
        core::arch::asm!("in ax, dx", out("ax") valor, in("dx") porta, options(nomem, nostack, preserves_flags));
    }
    valor
}

/// Escreve 32 bits numa porta de E/S.
///
/// # Segurança
/// A mesma de [`escrever_u8`].
pub unsafe fn escrever_u32(porta: u16, valor: u32) {
    // SEGURANÇA: repassada a quem chama, conforme a documentação acima.
    unsafe {
        core::arch::asm!("out dx, eax", in("dx") porta, in("eax") valor, options(nomem, nostack, preserves_flags));
    }
}

/// Lê 32 bits de uma porta de E/S.
///
/// # Segurança
/// A mesma de [`ler_u8`].
pub unsafe fn ler_u32(porta: u16) -> u32 {
    let valor: u32;
    // SEGURANÇA: repassada a quem chama, conforme a documentação acima.
    unsafe {
        core::arch::asm!("in eax, dx", out("eax") valor, in("dx") porta, options(nomem, nostack, preserves_flags));
    }
    valor
}
