//! Código que depende do processador. Cada arquitetura oferece a mesma
//! interface, e o resto do núcleo só usa o que é reexportado aqui:
//!
//! - `NOME`: nome da arquitetura
//! - `iniciar_cedo()`, `descobrir()`, `iniciar_dispositivos()` e
//!   `ligar_interrupcoes()`: os passos do início, nessa ordem
//! - `hardware()`: o que foi lido do aparelho
//! - `mmu`: formato das tabelas de páginas e troca de tabela
//! - `serial::escrever_byte()`: serial de desenvolvimento
//! - `parar()`, `desligar_interrupcoes()`, `reiniciar()`, `desligar()`

#[cfg(target_arch = "aarch64")]
mod aarch64;
#[cfg(target_arch = "aarch64")]
pub use aarch64::*;

#[cfg(target_arch = "x86_64")]
mod x86_64;
#[cfg(target_arch = "x86_64")]
pub use x86_64::*;

/// Resumo do hardware lido no início.
pub struct Hardware {
    /// De onde veio: "da árvore de dispositivos" ou "do ACPI".
    pub origem: &'static str,
    /// Modelo da máquina (árvore de dispositivos) ou fabricante (ACPI).
    pub maquina: crate::texto::Rotulo,
    pub processadores: usize,
}
