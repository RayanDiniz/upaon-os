//! UART PL011, a serial do QEMU `virt` e do Raspberry Pi.
//!
//! Na Etapa 0 o endereço é o fixo do QEMU `virt`. Na Etapa 1 ele passa a
//! vir da árvore de dispositivos.

use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

/// Endereço físico da PL011 no QEMU `virt`.
const PL011_FISICO: usize = 0x0900_0000;
/// Registro de dados.
const DR: usize = 0x00;
/// Registro de estado; o bit 5 indica fila de envio cheia.
const FR: usize = 0x18;
const FR_TXFF: u32 = 1 << 5;

/// Endereço virtual da PL011, ou 0 enquanto não foi configurada.
static BASE: AtomicUsize = AtomicUsize::new(0);

/// Mapeia os registros da PL011 e guarda o endereço. A PL011 do QEMU já vem
/// ligada pelo firmware, então não precisa de mais configuração.
///
/// `virtual_para_fisico` converte endereços do núcleo em físicos.
pub fn iniciar(virtual_para_fisico: impl Fn(u64) -> u64) {
    // SEGURANÇA: chamada uma vez, no início do núcleo, como exige
    // `mapear_identidade`.
    unsafe { super::dispositivos::mapear_identidade(PL011_FISICO as u64, virtual_para_fisico) };
    BASE.store(PL011_FISICO, Ordering::Relaxed);
}

/// Envia um byte, esperando a fila de envio ter espaço.
pub fn escrever_byte(byte: u8) {
    let base = BASE.load(Ordering::Relaxed);
    if base == 0 {
        return;
    }
    // SEGURANÇA: `base` aponta para os registros da PL011, mapeados em
    // `iniciar`. Registros de hardware são lidos e escritos com acesso volátil.
    unsafe {
        while ptr::read_volatile((base + FR) as *const u32) & FR_TXFF != 0 {
            core::hint::spin_loop();
        }
        ptr::write_volatile((base + DR) as *mut u32, byte as u32);
    }
}
