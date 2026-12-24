//! `libupaon`: a base de todo programa do Upaon.
//!
//! Embrulha as chamadas de sistema em funções Rust, oferece `imprimir!` e
//! `imprimirln!` e define o ponto de entrada com a macro `programa!`:
//!
//! ```ignore
//! #![no_std]
//! #![no_main]
//!
//! libupaon::programa!(principal);
//!
//! fn principal() -> i32 {
//!     libupaon::imprimirln!("Olá!");
//!     0
//! }
//! ```
//!
//! O programa é ligado no endereço fixo `abi::memoria::INICIO_PROGRAMA`
//! pelos scripts `programa-<arquitetura>.ld` desta pasta (o `build.rs` de
//! cada programa passa o script ao linker).

#![no_std]
// As funções `unsafe` explicam o que garantir numa seção "# Segurança",
// em português; o clippy só reconhece o título em inglês.
#![allow(clippy::missing_safety_doc)]

pub mod bruto;

use core::fmt::{self, Write};

pub use upaon_abi as abi;
use upaon_abi::{chamada, descritor, erro};

/// Erro devolvido por uma chamada de sistema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erro {
    ChamadaDesconhecida,
    EnderecoInvalido,
    DescritorInvalido,
    Outro(isize),
}

impl Erro {
    fn de_codigo(codigo: isize) -> Self {
        match codigo {
            erro::CHAMADA_DESCONHECIDA => Erro::ChamadaDesconhecida,
            erro::ENDERECO_INVALIDO => Erro::EnderecoInvalido,
            erro::DESCRITOR_INVALIDO => Erro::DescritorInvalido,
            outro => Erro::Outro(outro),
        }
    }
}

fn resultado(codigo: isize) -> Result<usize, Erro> {
    if codigo < 0 {
        Err(Erro::de_codigo(codigo))
    } else {
        Ok(codigo as usize)
    }
}

/// Termina o processo com o código dado (0 = deu certo).
pub fn sair(codigo: i32) -> ! {
    // SEGURANÇA: `sair` não lê nem escreve memória do processo.
    unsafe { bruto::chamada1(chamada::SAIR, codigo as isize as usize) };
    // O núcleo nunca volta de `sair`.
    loop {
        core::hint::spin_loop();
    }
}

/// Escreve bytes num descritor (`abi::descritor::SAIDA` ou `ERROS`).
pub fn escrever(descritor: usize, bytes: &[u8]) -> Result<usize, Erro> {
    // SEGURANÇA: o núcleo só lê `bytes.len()` bytes a partir de `bytes`,
    // que pertencem ao programa.
    resultado(unsafe {
        bruto::chamada3(
            chamada::ESCREVER,
            descritor,
            bytes.as_ptr() as usize,
            bytes.len(),
        )
    })
}

/// Número deste processo.
pub fn meu_pid() -> u32 {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada0(chamada::MEU_PID) as u32 }
}

/// Para o processo por pelo menos `milissegundos`.
pub fn dormir(milissegundos: u64) {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada1(chamada::DORMIR, milissegundos as usize) };
}

/// Milissegundos desde que o aparelho ligou.
pub fn tempo() -> u64 {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada0(chamada::TEMPO) as u64 }
}

/// Passa a vez para o próximo processo.
pub fn ceder() {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada0(chamada::CEDER) };
}

/// Nome e versão do sistema, como "Upaon 0.0.1 (aarch64)".
pub fn info_sistema(espaco: &mut [u8]) -> Result<&str, Erro> {
    // SEGURANÇA: o núcleo só escreve até `espaco.len()` bytes em `espaco`.
    let n = resultado(unsafe {
        bruto::chamada2(
            chamada::INFO_SISTEMA,
            espaco.as_mut_ptr() as usize,
            espaco.len(),
        )
    })?;
    core::str::from_utf8(&espaco[..n]).map_err(|_| Erro::Outro(0))
}

/// Saída padrão, para usar com `write!`.
pub struct Saida;

impl Write for Saida {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        let mut resto = texto.as_bytes();
        while !resto.is_empty() {
            let n = escrever(descritor::SAIDA, resto).map_err(|_| fmt::Error)?;
            if n == 0 {
                return Err(fmt::Error);
            }
            resto = &resto[n..];
        }
        Ok(())
    }
}

#[doc(hidden)]
pub fn _imprimir(args: fmt::Arguments) {
    // Junta o texto antes de mandar, para uma linha sair inteira numa
    // chamada só e não se misturar com a de outro processo.
    let mut juntos = Juntar {
        bytes: [0; 256],
        tamanho: 0,
    };
    let _ = juntos.write_fmt(args);
    let _ = juntos.esvaziar();
}

/// Guarda até 256 bytes antes de chamar o núcleo.
struct Juntar {
    bytes: [u8; 256],
    tamanho: usize,
}

impl Juntar {
    fn esvaziar(&mut self) -> fmt::Result {
        if self.tamanho > 0 {
            // Quebra só em fronteira de letra, para não cortar um "ã" no meio.
            let texto =
                core::str::from_utf8(&self.bytes[..self.tamanho]).map_err(|_| fmt::Error)?;
            Saida.write_str(texto)?;
            self.tamanho = 0;
        }
        Ok(())
    }
}

impl Write for Juntar {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        for letra in texto.chars() {
            let mut utf8 = [0; 4];
            let bytes = letra.encode_utf8(&mut utf8).as_bytes();
            if self.tamanho + bytes.len() > self.bytes.len() {
                self.esvaziar()?;
            }
            self.bytes[self.tamanho..self.tamanho + bytes.len()].copy_from_slice(bytes);
            self.tamanho += bytes.len();
        }
        Ok(())
    }
}

/// Escreve texto na saída padrão, sem pular linha.
#[macro_export]
macro_rules! imprimir {
    ($($arg:tt)*) => {
        $crate::_imprimir(format_args!($($arg)*))
    };
}

/// Escreve uma linha na saída padrão.
#[macro_export]
macro_rules! imprimirln {
    () => {
        $crate::_imprimir(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::_imprimir(format_args!("{}\n", format_args!($($arg)*)))
    };
}

/// Define o ponto de entrada `_start` do programa. A função dada devolve
/// o código de saída (0 = deu certo).
#[macro_export]
macro_rules! programa {
    ($principal:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn _start() -> ! {
            let codigo: i32 = $principal();
            $crate::sair(codigo)
        }
    };
}

/// Erro grave no programa: escreve a mensagem e sai com o código 101.
#[panic_handler]
fn panico(info: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Saida, "pânico no programa: {info}");
    sair(101)
}
