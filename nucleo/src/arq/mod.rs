//! Código que depende do processador. Cada arquitetura oferece a mesma
//! interface, e o resto do núcleo só usa o que é reexportado aqui:
//!
//! - `NOME`: nome da arquitetura
//! - `iniciar_cedo()`, `descobrir()`, `iniciar_dispositivos()` e
//!   `ligar_interrupcoes()`: os passos do início, nessa ordem
//! - `hardware()`: o que foi lido do aparelho
//! - `mmu`: formato das tabelas de páginas e troca de tabela
//! - `contexto`: troca de processo (`trocar`), contexto inicial de um
//!   processo novo (`preparar_processo`) e a pilha do núcleo dele
//! - `serial::escrever_byte()`: serial de desenvolvimento
//! - `parar()`, `desligar_interrupcoes()`, `reiniciar()`, `desligar()`
//! - `desligar_interrupcoes_salvando()` e `restaurar_interrupcoes()`
//!
//! As exceções e interrupções chamam `crate::chamadas::tratar` (chamada de
//! sistema), `crate::proc::tique` (fim da fatia de tempo) e
//! `crate::proc::encerrar_atual` (erro de um programa).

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
