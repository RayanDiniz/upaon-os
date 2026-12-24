//! Núcleo do Upaon.
//!
//! Etapa 0: o Limine carrega o núcleo, que avisa pela porta serial que
//! iniciou e para o processador. A tela, o teclado e o prompt chegam na
//! Etapa 1.

#![no_std]
#![no_main]

mod arq;
mod console;

use core::panic::PanicInfo;

use limine::BaseRevision;
use limine::request::{BootloaderInfoRequest, RequestsEndMarker, RequestsStartMarker};

/// Versão do Upaon, vinda do `Cargo.toml` do workspace.
const VERSAO: &str = env!("CARGO_PKG_VERSION");

// Pedidos ao Limine. Ficam numa seção própria para o Limine encontrar.

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static REVISAO_BASE: BaseRevision = BaseRevision::new();

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static INFO_CARREGADOR: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_inicio")]
static _INICIO_PEDIDOS: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_fim")]
static _FIM_PEDIDOS: RequestsEndMarker = RequestsEndMarker::new();

/// Ponto de entrada. O Limine pula para cá já em modo 64 bits.
#[unsafe(no_mangle)]
extern "C" fn inicio() -> ! {
    console::serial::iniciar();

    if !REVISAO_BASE.is_supported() {
        logln!("Erro: esta versão do Limine não suporta a revisão do protocolo usada pelo núcleo.");
        arq::parar();
    }

    logln!();
    logln!("Upaon {VERSAO} (x86_64)");
    if let Some(info) = INFO_CARREGADOR.get_response() {
        logln!("Carregado por {} {}", info.name(), info.version());
    }
    logln!("Upaon iniciado");

    arq::parar();
}

#[panic_handler]
fn panico(info: &PanicInfo) -> ! {
    logln!("PANICO no núcleo: {info}");
    arq::parar();
}
