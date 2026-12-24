//! Núcleo do Upaon.
//!
//! Etapa 0: o Limine carrega o núcleo, que avisa pela serial que iniciou e
//! para o processador. Compila para aarch64 e x86_64. A tela, o teclado e o prompt chegam na
//! Etapa 1.

#![no_std]
#![no_main]

mod arq;
mod console;

use core::panic::PanicInfo;

use limine::BaseRevision;
use limine::request::{
    BootloaderInfoRequest, ExecutableAddressRequest, RequestsEndMarker, RequestsStartMarker,
};

/// Versão do Upaon, vinda do `Cargo.toml` do workspace.
const VERSAO: &str = env!("CARGO_PKG_VERSION");

// Pedidos ao Limine. Ficam numa seção própria para o Limine encontrar.

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static REVISAO_BASE: BaseRevision = BaseRevision::with_revision(6);

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static INFO_CARREGADOR: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static ENDERECO_NUCLEO: ExecutableAddressRequest = ExecutableAddressRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_inicio")]
static _INICIO_PEDIDOS: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_fim")]
static _FIM_PEDIDOS: RequestsEndMarker = RequestsEndMarker::new();

/// Ponto de entrada. O Limine pula para cá já em modo 64 bits.
#[unsafe(no_mangle)]
extern "C" fn inicio() -> ! {
    iniciar_serial();

    if !REVISAO_BASE.is_supported() {
        logln!("Erro: esta versão do Limine não suporta a revisão do protocolo usada pelo núcleo.");
        arq::parar();
    }

    logln!();
    logln!("Upaon {VERSAO} ({})", arq::NOME);
    if let Some(info) = INFO_CARREGADOR.get_response() {
        logln!("Carregado por {} {}", info.name(), info.version());
    }
    logln!("Upaon iniciado");

    arq::parar();
}

#[cfg(target_arch = "x86_64")]
fn iniciar_serial() {
    arq::serial::iniciar();
}

#[cfg(target_arch = "aarch64")]
fn iniciar_serial() {
    match ENDERECO_NUCLEO.get_response() {
        Some(endereco) => {
            let (fisico, virtual_) = (endereco.physical_base(), endereco.virtual_base());
            arq::serial::iniciar(|v| v - virtual_ + fisico);
        }
        // Sem saber onde o núcleo está, não há como mapear a serial.
        None => arq::parar(),
    }
}

#[panic_handler]
fn panico(info: &PanicInfo) -> ! {
    logln!("PANICO no núcleo: {info}");
    arq::parar();
}
