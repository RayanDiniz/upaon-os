//! Suporte a x86_64.

mod apic;
mod dispositivos;
mod idt;
mod pic;
pub mod porta;
pub mod serial;
mod teclado;

pub const NOME: &str = "x86_64";

static APIC: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Primeiros passos: a serial e o mapa do APIC local.
pub fn iniciar(virtual_para_fisico: impl Fn(u64) -> u64, deslocamento_hhdm: u64) {
    serial::iniciar();
    let apic = apic::endereco_fisico();
    // SEGURANÇA: chamada uma vez, no início do núcleo.
    unsafe { dispositivos::mapear_identidade(&[apic], virtual_para_fisico, deslocamento_hhdm) };
    APIC.store(apic, core::sync::atomic::Ordering::Relaxed);
}

/// Liga a tabela de interrupções, o controlador de interrupções (8259), o
/// relógio (PIT), o teclado PS/2 e a recepção da serial.
pub fn ligar_interrupcoes() {
    idt::carregar();
    pic::iniciar();
    apic::passar_8259(APIC.load(core::sync::atomic::Ordering::Relaxed));
    pic::iniciar_relogio(crate::tempo::TIQUES_POR_SEGUNDO as u32);
    teclado::iniciar();
    serial::ligar_recepcao();
    // SEGURANÇA: a tabela de interrupções e os controladores já estão
    // prontos para receber interrupções.
    unsafe { core::arch::asm!("sti", options(nomem, nostack)) };
}

/// Espera a próxima interrupção.
pub fn esperar_interrupcao() {
    // SEGURANÇA: `hlt` só espera a próxima interrupção.
    unsafe { core::arch::asm!("hlt", options(nomem, nostack)) };
}

/// Desliga as interrupções e deixa o processador parado para sempre.
pub fn parar() -> ! {
    loop {
        // SEGURANÇA: `cli` e `hlt` só param o processador; não leem nem
        // escrevem memória.
        unsafe { core::arch::asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

/// Reinicia pelo controlador de teclado (funciona no QEMU e na maioria dos
/// PCs). O jeito pelo ACPI vem quando o núcleo ler as tabelas ACPI.
pub fn reiniciar() -> ! {
    // SEGURANÇA: 0x64 é a porta de comando do controlador de teclado; 0xFE
    // pede o reinício do processador.
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
        porta::escrever_u8(0x64, 0xFE);
    }
    parar();
}

/// Desliga. Por enquanto só no QEMU `q35`, pela porta de energia ACPI que
/// ele expõe em 0x604. Em PCs reais, o desligamento precisa das tabelas
/// ACPI (etapa futura).
pub fn desligar() -> ! {
    // SEGURANÇA: no QEMU `q35`, 0x604 é o registro de controle de energia
    // do ACPI; o valor 0x2000 pede o desligamento (estado S5).
    unsafe { porta::escrever_u16(0x604, 0x2000) };
    parar();
}
