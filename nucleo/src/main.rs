//! Núcleo do Upaon.
//!
//! O Limine carrega o núcleo e o initrd (os programas, num `tar`). O núcleo
//! liga a tela, lê o hardware (pela árvore de dispositivos no ARM e pelo
//! ACPI no x86_64), monta o próprio gerenciador de memória (páginas
//! físicas, tabelas de páginas e heap), liga os dispositivos, o agendador e
//! as interrupções e abre o monitor com o prompt `upaon>`, que roda os
//! programas em modo usuário. Um erro grave mostra a tela de erro em vez de
//! travar; um erro de programa encerra só o programa.

#![no_std]
#![no_main]

extern crate alloc;

#[cfg(target_arch = "x86_64")]
mod acpi;
mod arq;
mod arquivos;
mod chamadas;
mod console;
mod drivers;
#[cfg(target_arch = "aarch64")]
mod dt;
mod energia;
mod entrada;
mod eventos;
mod hal;
mod memoria;
mod monitor;
mod proc;
mod rede;
mod sorteio;
mod teclas;
mod tela;
mod tempo;
mod testes;
mod texto;
mod trava;
mod uma_vez;

use core::fmt::Write;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use limine::BaseRevision;
use limine::request::{
    BootloaderInfoRequest, DeviceTreeBlobRequest, ExecutableAddressRequest,
    ExecutableCmdlineRequest, FramebufferRequest, HhdmRequest, MemoryMapRequest, ModuleRequest,
    RequestsEndMarker, RequestsStartMarker, RsdpRequest,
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
static MAPA_MEMORIA: MemoryMapRequest = MemoryMapRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static ARVORE_DISPOSITIVOS: DeviceTreeBlobRequest = DeviceTreeBlobRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine")]
static RSDP: RsdpRequest = RsdpRequest::new();

/// Opções da entrada do menu de boot (`cmdline` no `imagem/limine.conf`).
#[used]
#[unsafe(link_section = ".pedidos_limine")]
static LINHA_DE_COMANDO: ExecutableCmdlineRequest = ExecutableCmdlineRequest::new();

/// O initrd, carregado pelo Limine como módulo (ver `imagem/limine.conf`).
#[used]
#[unsafe(link_section = ".pedidos_limine")]
static MODULOS: ModuleRequest = ModuleRequest::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_inicio")]
static _INICIO_PEDIDOS: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".pedidos_limine_fim")]
static _FIM_PEDIDOS: RequestsEndMarker = RequestsEndMarker::new();

/// A linha de comando que o gerenciador de boot passou (por exemplo,
/// `partida=<id> geracao=3`, ou `monitor`). O `farol` lê em `/info/partida`.
pub fn linha_de_comando() -> &'static str {
    LINHA_DE_COMANDO
        .get_response()
        .and_then(|r| r.cmdline().to_str().ok())
        .unwrap_or("")
}

/// O que o carregador entregou e a arquitetura usa para ler o hardware.
pub struct Inicio {
    pub deslocamento_hhdm: u64,
    pub arvore_dispositivos: Option<*const u8>,
    pub rsdp: Option<*const u8>,
}

/// Ponto de entrada. O Limine pula para cá já em modo 64 bits.
#[unsafe(no_mangle)]
extern "C" fn inicio() -> ! {
    arq::iniciar_cedo();

    if !REVISAO_BASE.is_supported() {
        logln!("Erro: esta versão do Limine não suporta a revisão do protocolo usada pelo núcleo.");
        arq::parar();
    }
    let (Some(endereco), Some(hhdm), Some(mapa)) = (
        ENDERECO_NUCLEO.get_response(),
        HHDM.get_response(),
        MAPA_MEMORIA.get_response(),
    ) else {
        logln!("Erro: o Limine não respondeu os pedidos básicos do núcleo.");
        arq::parar();
    };
    let deslocamento_hhdm = hhdm.offset();
    // Endereços que o Limine dá como físicos ou já no mapa direto.
    let no_mapa_direto = |endereco: u64| {
        if endereco < deslocamento_hhdm {
            endereco + deslocamento_hhdm
        } else {
            endereco
        }
    };

    let tela = iniciar_tela();

    logln!("Upaon {VERSAO} ({})", arq::NOME);
    if let Some(carregador) = carregador() {
        logln!("Carregado por {carregador}");
    }

    let info = Inicio {
        deslocamento_hhdm,
        arvore_dispositivos: ARVORE_DISPOSITIVOS
            .get_response()
            .map(|r| no_mapa_direto(r.dtb_ptr() as u64) as *const u8),
        rsdp: RSDP
            .get_response()
            .map(|r| no_mapa_direto(r.address() as u64) as *const u8),
    };
    if let Err(erro) = arq::descobrir(&info) {
        panic!("não consegui ler o hardware: {erro}");
    }
    let hardware = arq::hardware();
    logln!(
        "Hardware lido {}: {}, {} processador(es)",
        hardware.origem,
        hardware.maquina,
        hardware.processadores
    );

    memoria::iniciar(
        mapa.entries(),
        deslocamento_hhdm,
        memoria::Imagem {
            virtual_: endereco.virtual_base(),
            fisico: endereco.physical_base(),
        },
        tela.as_slice(),
    );
    // As resoluções da tela do firmware, que o gerenciador de boot manda
    // na linha de comando (`modos=1280x800,1920x1080`): a troca vale no
    // próximo boot (Etapa 12e). Só depois da memória, que a lista usa.
    if let Some(quadro) = QUADRO.get_response().and_then(|q| q.framebuffers().next()) {
        let mut modos = alloc::vec![(quadro.width() as u32, quadro.height() as u32)];
        if let Some(lista) = linha_de_comando()
            .split_whitespace()
            .find_map(|p| p.strip_prefix("modos="))
        {
            modos.extend(lista.split(',').filter_map(|m| {
                let (l, a) = m.split_once('x')?;
                Some((l.parse().ok()?, a.parse().ok()?))
            }));
        }
        tela::definir_modos(modos, false);
    }
    // KASLR: o Limine sorteia onde o núcleo fica a cada boot.
    logln!(
        "Núcleo em {:#x} (endereço sorteado a cada boot)",
        endereco.virtual_base()
    );
    let resumo = memoria::resumo();
    logln!(
        "Memória: {} MiB, {} MiB livres; tabelas de páginas do Upaon em uso",
        resumo.total >> 20,
        resumo.livre >> 20
    );

    match MODULOS.get_response().and_then(|r| r.modules().first()) {
        Some(modulo) => {
            let inicio = no_mapa_direto(modulo.addr() as u64) as *const u8;
            // SEGURANÇA: o Limine deixa o módulo na memória "executável e
            // módulos", que o mapa direto cobre e ninguém reaproveita.
            let dados = unsafe { core::slice::from_raw_parts(inicio, modulo.size() as usize) };
            proc::initrd::iniciar(dados);
            logln!(
                "Initrd: {} arquivo(s), {} KiB",
                proc::initrd::arquivos().count(),
                dados.len() >> 10
            );
        }
        None => logln!("Aviso: o carregador não entregou o initrd; não há programas."),
    }
    // A imagem de instalação traz um segundo módulo, com o que o
    // instalador grava no disco (Etapa 11).
    if let Some(modulo) = MODULOS.get_response().and_then(|r| r.modules().get(1))
        && modulo.path().to_bytes().ends_with(b"instalacao.tar")
    {
        let inicio = no_mapa_direto(modulo.addr() as u64) as *const u8;
        // SEGURANÇA: como o initrd, na memória de módulos.
        let dados = unsafe { core::slice::from_raw_parts(inicio, modulo.size() as usize) };
        arquivos::infofs::INSTALACAO.definir(dados);
        logln!("Instalação: {} KiB em /info/instalacao", dados.len() >> 10);
    }

    arquivos::iniciar();

    arq::iniciar_dispositivos();
    tempo::ler_relogio();
    match tempo::agora() {
        0 => logln!("Aviso: o aparelho não tem relógio; a data fica desconhecida."),
        s => {
            let (a, m, d, h, mi, se) = tempo::data(s);
            logln!("Relógio: {a:04}-{m:02}-{d:02} {h:02}:{mi:02}:{se:02} UTC");
        }
    }
    drivers::iniciar();
    if !sorteio::iniciar() {
        logln!(
            "Aviso: sem fonte de entropia (virtio-rng); o sorteio não serve para chaves nem para o TLS."
        );
    }
    proc::iniciar();
    arq::ligar_interrupcoes();
    logln!("Proteções do núcleo: {}", arq::ligar_protecoes().join(", "));
    // `processadores=1` (no menu de boot, "com um processador só"): para
    // máquinas virtuais em que acordar os outros derruba a máquina.
    let um_so = linha_de_comando()
        .split_whitespace()
        .any(|o| o == "processadores=1");
    let processadores = if um_so {
        logln!("Processadores: só o primeiro, como pedido no menu de boot");
        1
    } else {
        arq::ligar_outros_processadores()
    };
    if processadores > 1 {
        logln!("Processadores: {processadores} ligados");
    }
    logln!("Upaon iniciado");

    let pediu_monitor = linha_de_comando()
        .split_whitespace()
        .any(|o| o == "monitor");
    if pediu_monitor {
        logln!("Monitor do núcleo, como pedido no menu de boot.");
        monitor::rodar();
    }
    match proc::criar("farol") {
        Ok(_) => {
            // O farol (processo 1) cuida do resto. O núcleo vira o ocioso.
            proc::nucleo_ocioso();
            loop {
                // Etapa 12: o botão de energia desliga como o comando
                // `desligar` (descarrega os discos e desliga pelo ACPI). No
                // celular (Etapa 13), vai para a interface, que suspende.
                if drivers::botao_de_energia_apertado() {
                    if energia::botao_apertado() {
                        logln!("Botão de energia: para a interface.");
                    } else {
                        logln!("Botão de energia: desligando.");
                        if let Err(erro) = proc::criar("desligar") {
                            logln!("Não consegui rodar o desligar ({erro}).");
                        }
                    }
                }
                // Etapa 12c: os aparelhos USB ligados e tirados.
                drivers::trabalhar_usb();
                if !proc::ceder() {
                    arq::esperar_interrupcao();
                }
            }
        }
        Err(erro) => {
            logln!("Não consegui rodar o farol ({erro}); abrindo o monitor do núcleo.");
            monitor::rodar();
        }
    }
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

/// Liga a tela e devolve a região física dela, para o gerenciador de
/// memória manter o mapa.
fn iniciar_tela() -> Option<memoria::Regiao> {
    let quadro = QUADRO.get_response()?.framebuffers().next()?;
    let deslocamento_hhdm = HHDM.get_response()?.offset();
    tela::iniciar(tela::Quadro {
        endereco: quadro.addr(),
        fisico: quadro.addr() as u64 - deslocamento_hhdm,
        largura: quadro.width() as usize,
        altura: quadro.height() as usize,
        passo: quadro.pitch() as usize,
        bits_por_ponto: quadro.bpp() as usize,
        deslocamento_r: quadro.red_mask_shift(),
        deslocamento_g: quadro.green_mask_shift(),
        deslocamento_b: quadro.blue_mask_shift(),
    });
    Some(memoria::Regiao {
        fisico: quadro.addr() as u64 - deslocamento_hhdm,
        tamanho: quadro.pitch() * quadro.height(),
        tipo: memoria::Tipo::Tela,
    })
}

/// Erro grave: registra na serial, mostra a tela de erro e para.
#[panic_handler]
fn panico(info: &PanicInfo) -> ! {
    static EM_PANICO: AtomicBool = AtomicBool::new(false);
    arq::desligar_interrupcoes();
    if EM_PANICO.swap(true, Ordering::Relaxed) {
        // Erro dentro do tratamento de erro: só para.
        console::escrever_panico(format_args!("\nPANICO de novo, durante a tela de erro.\n"));
        arq::parar();
    }
    console::escrever_panico(format_args!("\nPANICO no núcleo: {info}\n"));

    let mut mensagem = texto::TextoFixo::<512>::new();
    let _ = write!(mensagem, "{}", info.message());
    let mut local = texto::TextoFixo::<160>::new();
    if let Some(l) = info.location() {
        let _ = write!(local, "{}, linha {}", l.file(), l.line());
    }
    let mut rodape = texto::TextoFixo::<256>::new();
    let segundos = tempo::tiques() / tempo::TIQUES_POR_SEGUNDO;
    let _ = write!(
        rodape,
        "Upaon {VERSAO} ({}), ligado há {segundos}s.\nO registro completo foi para a serial. \
         Desligue e ligue o aparelho de novo.",
        arq::NOME
    );
    tela::tela_de_erro(mensagem.como_str(), local.como_str(), rodape.como_str());
    console::escrever_panico(format_args!("Tela de erro mostrada. O núcleo parou.\n"));
    arq::parar();
}
