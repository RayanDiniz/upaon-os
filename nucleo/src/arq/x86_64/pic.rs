//! Controlador de interrupções 8259 (PIC) e relógio PIT.
//!
//! O 8259 é o controlador mais simples do PC e basta para um processador
//! só. O APIC, necessário para vários processadores, entra junto com eles
//! (ver a Etapa 3 em docs/06-etapas.md).

use super::porta::{escrever_u8, ler_u8};

const PIC1_COMANDO: u16 = 0x20;
const PIC1_DADOS: u16 = 0x21;
const PIC2_COMANDO: u16 = 0xA0;
const PIC2_DADOS: u16 = 0xA1;
/// Vetor da IRQ 0 depois do remapeamento (0 a 31 são exceções do processador).
pub const VETOR_BASE: u8 = 32;

/// Remapeia as IRQs para os vetores 32 a 47 e deixa ligadas só as do
/// relógio (0), do teclado (1) e da serial COM1 (4).
pub fn iniciar() {
    // SEGURANÇA: sequência de inicialização documentada do 8259 (ICW1 a
    // ICW4), nas portas padrão do PC.
    unsafe {
        escrever_u8(PIC1_COMANDO, 0x11);
        escrever_u8(PIC2_COMANDO, 0x11);
        escrever_u8(PIC1_DADOS, VETOR_BASE);
        escrever_u8(PIC2_DADOS, VETOR_BASE + 8);
        escrever_u8(PIC1_DADOS, 0x04); // o segundo 8259 fica na IRQ 2
        escrever_u8(PIC2_DADOS, 0x02);
        escrever_u8(PIC1_DADOS, 0x01); // modo 8086
        escrever_u8(PIC2_DADOS, 0x01);
        // Máscaras: bit 1 = desligada. Ficam ligadas as IRQs 0, 1 e 4.
        escrever_u8(PIC1_DADOS, !0b0001_0011);
        escrever_u8(PIC2_DADOS, 0xFF);
    }
}

/// Liga mais uma IRQ (a 12 do mouse PS/2, por exemplo). As do segundo
/// 8259 passam pela IRQ 2 do primeiro, que também é ligada.
pub fn ligar(irq: u8) {
    // SEGURANÇA: leitura e escrita das máscaras do 8259 já iniciado.
    unsafe {
        if irq < 8 {
            let mascara = ler_u8(PIC1_DADOS);
            escrever_u8(PIC1_DADOS, mascara & !(1 << irq));
        } else {
            let mascara = ler_u8(PIC2_DADOS);
            escrever_u8(PIC2_DADOS, mascara & !(1 << (irq - 8)));
            let mascara = ler_u8(PIC1_DADOS);
            escrever_u8(PIC1_DADOS, mascara & !(1 << 2));
        }
    }
}

/// Avisa o 8259 que a interrupção foi atendida.
pub fn fim_de_interrupcao(irq: u8) {
    // SEGURANÇA: 0x20 é o comando "fim de interrupção" do 8259.
    unsafe {
        if irq >= 8 {
            escrever_u8(PIC2_COMANDO, 0x20);
        }
        escrever_u8(PIC1_COMANDO, 0x20);
    }
}

/// Programa o PIT (canal 0) para gerar `frequencia` interrupções por segundo.
pub fn iniciar_relogio(frequencia: u32) {
    let divisor = (1_193_182 / frequencia) as u16;
    // SEGURANÇA: 0x43 é o registro de modo do PIT e 0x40 o contador do
    // canal 0; 0x36 = canal 0, byte baixo e alto, onda quadrada.
    unsafe {
        escrever_u8(0x43, 0x36);
        escrever_u8(0x40, (divisor & 0xFF) as u8);
        escrever_u8(0x40, (divisor >> 8) as u8);
        let _ = ler_u8(0x40);
    }
}
