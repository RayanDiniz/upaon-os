//! Porta serial COM1 (UART 16550). É a primeira saída do núcleo e a que os
//! testes leem no QEMU.

use core::fmt::{self, Write};

use crate::arq::porta;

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
        porta::escrever_u8(COM1 + 4, 0x03); // DTR e RTS ligados
    }
}

fn escrever_byte(byte: u8) {
    // SEGURANÇA: portas da COM1, configurada em `iniciar`. O bit 5 do
    // registro de estado (COM1 + 5) indica que dá para enviar outro byte.
    unsafe {
        while porta::ler_u8(COM1 + 5) & 0x20 == 0 {
            core::hint::spin_loop();
        }
        porta::escrever_u8(COM1, byte);
    }
}

struct Serial;

impl Write for Serial {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        for byte in texto.bytes() {
            if byte == b'\n' {
                escrever_byte(b'\r');
            }
            escrever_byte(byte);
        }
        Ok(())
    }
}

/// Escreve texto formatado na serial. Use a macro `logln!`.
pub fn escrever_fmt(args: fmt::Arguments) {
    let _ = Serial.write_fmt(args);
}
