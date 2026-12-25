//! Saída de texto do núcleo: vai para a serial e para a tela.
//!
//! No ARM a serial só liga depois de ler a árvore de dispositivos. Até lá,
//! o texto fica guardado e vai para a serial quando ela ficar pronta.

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arq::serial;
use crate::tela;
use crate::trava::Trava;

static SERIAL_PRONTA: AtomicBool = AtomicBool::new(false);

/// Uma escrita formatada inteira por vez: a linha de um processo não se
/// mistura com a de outro.
static ESCRITA: Trava<()> = Trava::new(());

/// Texto escrito antes de a serial ficar pronta.
struct Guardado {
    bytes: [u8; 4096],
    tamanho: usize,
}

static GUARDADO: Trava<Guardado> = Trava::new(Guardado {
    bytes: [0; 4096],
    tamanho: 0,
});

fn serial_texto(texto: &str) {
    for byte in texto.bytes() {
        if byte == b'\n' {
            serial::escrever_byte(b'\r');
        }
        serial::escrever_byte(byte);
    }
}

struct Console;

impl Write for Console {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        if SERIAL_PRONTA.load(Ordering::Relaxed) {
            serial_texto(texto);
        } else {
            let mut guardado = GUARDADO.pegar();
            let inicio = guardado.tamanho;
            let n = texto.len().min(guardado.bytes.len() - inicio);
            guardado.bytes[inicio..inicio + n].copy_from_slice(&texto.as_bytes()[..n]);
            guardado.tamanho += n;
        }
        tela::escrever(texto);
        Ok(())
    }
}

/// A arquitetura avisa que a serial já funciona; o texto guardado vai junto.
pub fn serial_pronta() {
    let guardado = GUARDADO.pegar();
    let texto = &guardado.bytes[..guardado.tamanho];
    // O corte pode ter caído no meio de uma letra; o que sobra é válido.
    let valido = match core::str::from_utf8(texto) {
        Ok(t) => t,
        Err(e) => core::str::from_utf8(&texto[..e.valid_up_to()]).unwrap_or(""),
    };
    serial_texto(valido);
    SERIAL_PRONTA.store(true, Ordering::Relaxed);
}

/// Escreve texto formatado. Use as macros `imprimir!` e `logln!`.
pub fn escrever_fmt(args: fmt::Arguments) {
    let _vez = ESCRITA.pegar();
    let _ = Console.write_fmt(args);
}

/// Escreve só na serial, sem esperar trava. Só para o pânico, que depois
/// desenha a tela de erro.
pub fn escrever_panico(args: fmt::Arguments) {
    struct Panico;
    impl Write for Panico {
        fn write_str(&mut self, texto: &str) -> fmt::Result {
            serial_texto(texto);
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
