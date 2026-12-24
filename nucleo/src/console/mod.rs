//! Saída de texto do núcleo.

use core::fmt::{self, Write};

use crate::arq::serial;

struct Serial;

impl Write for Serial {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        for byte in texto.bytes() {
            if byte == b'\n' {
                serial::escrever_byte(b'\r');
            }
            serial::escrever_byte(byte);
        }
        Ok(())
    }
}

/// Escreve texto formatado no registro do núcleo. Use a macro `logln!`.
pub fn escrever_fmt(args: fmt::Arguments) {
    let _ = Serial.write_fmt(args);
}

/// Escreve uma linha no registro do núcleo (por enquanto, a porta serial).
#[macro_export]
macro_rules! logln {
    () => {
        $crate::console::escrever_fmt(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::console::escrever_fmt(format_args!("{}\n", format_args!($($arg)*)))
    };
}
