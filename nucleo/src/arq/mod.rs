//! Código que depende do processador. Cada arquitetura oferece a mesma
//! interface, e o resto do núcleo só usa o que é reexportado aqui:
//!
//! - `NOME`: nome da arquitetura
//! - `parar()`: desliga as interrupções e para o processador
//! - `serial::iniciar()` e `serial::escrever_byte()`: serial de desenvolvimento

#[cfg(target_arch = "aarch64")]
mod aarch64;
#[cfg(target_arch = "aarch64")]
pub use aarch64::*;

#[cfg(target_arch = "x86_64")]
mod x86_64;
#[cfg(target_arch = "x86_64")]
pub use x86_64::*;
