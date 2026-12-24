//! Saída de texto do núcleo.

pub mod serial;

/// Escreve uma linha no registro do núcleo (por enquanto, a porta serial).
#[macro_export]
macro_rules! logln {
    () => {
        $crate::console::serial::escrever_fmt(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::console::serial::escrever_fmt(format_args!("{}\n", format_args!($($arg)*)))
    };
}
