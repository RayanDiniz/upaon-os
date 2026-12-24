//! Código que depende do processador. O resto do núcleo só usa o que é
//! reexportado aqui.

#[cfg(target_arch = "x86_64")]
mod x86_64;

#[cfg(target_arch = "x86_64")]
pub use x86_64::*;
