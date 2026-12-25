//! Acesso ao espaço de configuração PCI pelo ECAM (cada função tem 4 KiB de
//! registros na memória), que a árvore de dispositivos descreve com
//! `pci-host-ecam-generic`.

use core::sync::atomic::{AtomicUsize, Ordering};

/// Endereço virtual do ECAM do barramento 0, ou 0 se não há PCI.
static ECAM: AtomicUsize = AtomicUsize::new(0);

/// Por enquanto só o barramento 0, onde o QEMU `virt` põe os dispositivos.
pub const TAMANHO_MAPEADO: u64 = 1 << 20;

pub fn definir_ecam(virtual_: usize) {
    ECAM.store(virtual_, Ordering::Relaxed);
}

pub fn tem_pci() -> bool {
    ECAM.load(Ordering::Relaxed) != 0
}

fn endereco(barramento: u8, dispositivo: u8, funcao: u8, deslocamento: u16) -> Option<usize> {
    let base = ECAM.load(Ordering::Relaxed);
    (base != 0 && barramento == 0).then(|| {
        base + ((dispositivo as usize & 0x1f) << 15)
            + ((funcao as usize & 0x7) << 12)
            + (deslocamento as usize & 0xffc)
    })
}

pub fn ler32(barramento: u8, dispositivo: u8, funcao: u8, deslocamento: u16) -> u32 {
    match endereco(barramento, dispositivo, funcao, deslocamento) {
        // SEGURANÇA: o ECAM do barramento 0 está mapeado como dispositivo.
        Some(e) => unsafe { core::ptr::read_volatile(e as *const u32) },
        None => u32::MAX,
    }
}

pub fn escrever32(barramento: u8, dispositivo: u8, funcao: u8, deslocamento: u16, valor: u32) {
    if let Some(e) = endereco(barramento, dispositivo, funcao, deslocamento) {
        // SEGURANÇA: a mesma de `ler32`; quem chama sabe o que o registro faz.
        unsafe { core::ptr::write_volatile(e as *mut u32, valor) };
    }
}
