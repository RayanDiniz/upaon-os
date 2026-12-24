//! Saída de texto do núcleo: vai para a serial e para a tela.

use core::fmt::{self, Write};

use crate::arq::serial;
use crate::tela;

struct Console;

impl Write for Console {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        for byte in texto.bytes() {
            if byte == b'\n' {
                serial::escrever_byte(b'\r');
            }
            serial::escrever_byte(byte);
        }
        tela::escrever(texto);
        Ok(())
    }
}

/// Escreve texto formatado. Use as macros `imprimir!` e `logln!`.
pub fn escrever_fmt(args: fmt::Arguments) {
    let _ = Console.write_fmt(args);
}

/// Escreve na serial e, se der, na tela, sem esperar trava. Só para o pânico.
pub fn escrever_panico(args: fmt::Arguments) {
    struct Panico;
    impl Write for Panico {
        fn write_str(&mut self, texto: &str) -> fmt::Result {
            for byte in texto.bytes() {
                if byte == b'\n' {
                    serial::escrever_byte(b'\r');
                }
                serial::escrever_byte(byte);
            }
            tela::escrever_no_panico(texto);
            Ok(())
        }
    }
    let _ = Panico.write_fmt(args);
}

/// Escreve texto sem pular linha.
#[macro_export]
macro_rules! imprimir {
    ($($arg:tt)*) => {
        $crate::console::escrever_fmt(format_args!($($arg)*))
    };
}

/// Escreve uma linha.
#[macro_export]
macro_rules! logln {
    () => {
        $crate::console::escrever_fmt(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::console::escrever_fmt(format_args!("{}\n", format_args!($($arg)*)))
    };
}
