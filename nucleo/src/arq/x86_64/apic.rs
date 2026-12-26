//! APIC local de cada processador.
//!
//! No processador que liga primeiro, o APIC deixa passar as interrupções do
//! 8259 pela LINT0 (modo ExtINT): na revisão 6 do protocolo, o Limine deixa
//! as entradas LINT mascaradas, e sem destravar a LINT0 as interrupções do
//! 8259 nunca chegam.
//!
//! Com vários processadores (Etapa 11), o APIC também manda e recebe as
//! interrupções entre processadores (IPI): a sequência INIT e SIPI que
//! acorda os outros e o tique que o primeiro repassa a cada fatia de tempo.

use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

const ID: usize = 0x020;
/// Prioridade de tarefa: 0 aceita tudo.
const TPR: usize = 0x080;
const EOI: usize = 0x0B0;
/// Registro de "vetor espúrio": o bit 8 liga o APIC.
const SVR: usize = 0x0F0;
const ICR_BAIXO: usize = 0x300;
const ICR_ALTO: usize = 0x310;
const LVT_LINT0: usize = 0x350;
const LVT_LINT1: usize = 0x360;
const MODO_EXTINT: u32 = 0b111 << 8;
const MODO_NMI: u32 = 0b100 << 8;
const MASCARADA: u32 = 1 << 16;
/// ICR: o pedido ainda não foi entregue.
const ENTREGANDO: u32 = 1 << 12;

static BASE: AtomicUsize = AtomicUsize::new(0);

fn ler(registro: usize) -> u32 {
    // SEGURANÇA: o APIC local está mapeado como dispositivo em `BASE`.
    unsafe { ptr::read_volatile((BASE.load(Ordering::Relaxed) + registro) as *const u32) }
}

fn escrever(registro: usize, valor: u32) {
    // SEGURANÇA: a mesma de `ler`.
    unsafe { ptr::write_volatile((BASE.load(Ordering::Relaxed) + registro) as *mut u32, valor) }
}

/// Guarda onde o APIC local está mapeado. Todos os processadores veem o
/// próprio APIC no mesmo endereço.
pub fn definir_base(base: usize) {
    BASE.store(base, Ordering::Relaxed);
}

/// Liga o APIC local e passa as interrupções do 8259 pela LINT0 (só no
/// processador que liga primeiro).
pub fn passar_8259() {
    escrever(SVR, 0x1FF);
    escrever(TPR, 0);
    escrever(LVT_LINT0, MODO_EXTINT);
    escrever(LVT_LINT1, MODO_NMI);
}

/// Liga o APIC local de um dos outros processadores: sem o 8259 (só o
/// primeiro recebe as interrupções dos dispositivos).
pub fn ligar_outro() {
    escrever(SVR, 0x1FF);
    escrever(TPR, 0);
    escrever(LVT_LINT0, MASCARADA);
    escrever(LVT_LINT1, MODO_NMI);
}

/// O id do APIC local deste processador (0 antes de o APIC ser mapeado).
pub fn id() -> u8 {
    if BASE.load(Ordering::Relaxed) == 0 {
        return 0;
    }
    (ler(ID) >> 24) as u8
}

/// Avisa o APIC que a interrupção (uma IPI) foi atendida.
pub fn fim_de_interrupcao() {
    escrever(EOI, 0);
}

fn mandar(destino: u32, comando: u32) {
    escrever(ICR_ALTO, destino << 24);
    escrever(ICR_BAIXO, comando);
    for _ in 0..1_000_000 {
        if ler(ICR_BAIXO) & ENTREGANDO == 0 {
            return;
        }
        core::hint::spin_loop();
    }
}

/// INIT: o processador `id` volta ao estado do começo e espera o SIPI.
pub fn init(id: u8) {
    mandar(id as u32, 0b101 << 8 | 1 << 14);
}

/// SIPI: o processador `id` começa no modo de 16 bits, no endereço
/// `pagina * 4096`.
pub fn sipi(id: u8, pagina: u8) {
    mandar(id as u32, 0b110 << 8 | 1 << 14 | pagina as u32);
}

/// Manda a interrupção `vetor` a todos os outros processadores.
pub fn para_os_outros(vetor: u8) {
    mandar(0, 0b11 << 18 | 1 << 14 | vetor as u32);
}
