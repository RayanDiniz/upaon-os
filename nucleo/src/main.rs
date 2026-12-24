//! Núcleo do Upaon.
//!
//! Etapa 1: o Limine carrega o núcleo, que liga a serial e a tela, desenha
//! a abertura da ZinidTech, liga as interrupções e o relógio e abre o
//! monitor com o prompt `upaon>`. Compila para aarch64 e x86_64.

#![no_std]
#![no_main]

mod arq;
mod console;
mod entrada;
mod memoria;
mod monitor;
mod tela;
mod tempo;
mod trava;

use core::panic::PanicInfo;

use limine::BaseRevision;
use limine::request::{
    BootloaderInfoRequest, ExecutableAddressRequest, FramebufferRequest, HhdmRequest,
    MemoryMapRequest, RequestsEndMarker, RequestsStartMarker,
};

/// Versão do Upaon, vinda do `Cargo.toml` do workspace.
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");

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
#[unsafe(link_section = ".pedidos_limine")]
static HHDM: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static QUADRO: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine")]
pub static MAPA_MEMORIA: MemoryMapRequest = MemoryMapRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_inicio")]
static _INICIO_PEDIDOS: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_fim")]
static _FIM_PEDIDOS: RequestsEndMarker = RequestsEndMarker::new();

/// Ponto de entrada. O Limine pula para cá já em modo 64 bits.
#[unsafe(no_mangle)]
extern "C" fn inicio() -> ! {
    let Some(endereco) = ENDERECO_NUCLEO.get_response() else {
        arq::parar();
    };
    let Some(hhdm) = HHDM.get_response() else {
        arq::parar();
    };
    let (fisico, virtual_) = (endereco.physical_base(), endereco.virtual_base());
    arq::iniciar(move |v| v - virtual_ + fisico, hhdm.offset());

    if !REVISAO_BASE.is_supported() {
        logln!("Erro: esta versão do Limine não suporta a revisão do protocolo usada pelo núcleo.");
        arq::parar();
    }

    iniciar_tela();

    logln!("Upaon {VERSAO} ({})", arq::NOME);
    if let Some(carregador) = carregador() {
        logln!("Carregado por {carregador}");
    }

    arq::ligar_interrupcoes();
    logln!("Upaon iniciado");

    monitor::rodar();
}

/// Nome e versão do carregador de boot.
pub fn carregador() -> Option<CarregadorInfo> {
    INFO_CARREGADOR.get_response().map(|info| CarregadorInfo {
        nome: info.name(),
        versao: info.version(),
    })
}

pub struct CarregadorInfo {
    nome: &'static str,
    versao: &'static str,
}

impl core::fmt::Display for CarregadorInfo {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} {}", self.nome, self.versao)
    }
}

fn iniciar_tela() {
    let Some(resposta) = QUADRO.get_response() else {
        return;
    };
    let Some(quadro) = resposta.framebuffers().next() else {
        return;
    };
    tela::iniciar(tela::Quadro {
        endereco: quadro.addr(),
        largura: quadro.width() as usize,
        altura: quadro.height() as usize,
        passo: quadro.pitch() as usize,
        bits_por_ponto: quadro.bpp() as usize,
        deslocamento_r: quadro.red_mask_shift(),
        deslocamento_g: quadro.green_mask_shift(),
        deslocamento_b: quadro.blue_mask_shift(),
    });
}

#[panic_handler]
fn panico(info: &PanicInfo) -> ! {
    console::escrever_panico(format_args!("\nPANICO no núcleo: {info}\n"));
    arq::parar();
}
