//! Porta serial COM1 (UART 16550) do PC.

use super::porta;

const COM1: u16 = 0x3F8;

/// Configura a COM1 em 115200 bauds, 8 bits, sem paridade, 1 bit de parada.
pub fn iniciar() {
    // SEGURANÇA: 0x3F8 a 0x3FF são as portas padrão da COM1 em todo PC, e
    // esta é a sequência de configuração documentada do UART 16550.
    unsafe {
        porta::escrever_u8(COM1 + 1, 0x00); // desliga as interrupções da serial
        porta::escrever_u8(COM1 + 3, 0x80); // libera o divisor de velocidade
        porta::escrever_u8(COM1, 0x01); // divisor 1 = 115200 bauds
        porta::escrever_u8(COM1 + 1, 0x00);
        porta::escrever_u8(COM1 + 3, 0x03); // 8 bits, sem paridade, 1 bit de parada
        porta::escrever_u8(COM1 + 2, 0xC7); // liga e limpa as filas
        porta::escrever_u8(COM1 + 4, 0x0B); // DTR, RTS e OUT2 (libera a interrupção)
    }
}

/// Envia um byte, esperando a porta ficar livre.
pub fn escrever_byte(byte: u8) {
    // SEGURANÇA: portas da COM1, configurada em `iniciar`. O bit 5 do
    // registro de estado (COM1 + 5) indica que dá para enviar outro byte.
    unsafe {
        while porta::ler_u8(COM1 + 5) & 0x20 == 0 {
            core::hint::spin_loop();
        }
        porta::escrever_u8(COM1, byte);
    }
}

/// Liga a interrupção de "byte recebido" (IRQ 4).
pub fn ligar_recepcao() {
    // SEGURANÇA: registro de interrupções da COM1; o bit 0 liga a
    // interrupção de dado recebido.
    unsafe { porta::escrever_u8(COM1 + 1, 0x01) };
}

/// Lê todos os bytes que chegaram e põe na fila de entrada. Chamada pela
/// interrupção da serial.
pub fn ao_receber() {
    // SEGURANÇA: o bit 0 do registro de estado (COM1 + 5) indica que há
    // byte para ler no registro de dados (COM1).
    unsafe {
        while porta::ler_u8(COM1 + 5) & 0x01 != 0 {
            crate::entrada::colocar(porta::ler_u8(COM1));
        }
    }
}
