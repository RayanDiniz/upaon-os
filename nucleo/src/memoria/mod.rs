//! Gerenciador de memória do núcleo.
//!
//! - `fisica`: quais páginas de 4 KiB da RAM estão livres.
//! - `paginas`: as tabelas de páginas, montadas pelo próprio Upaon.
//! - `heap`: o alocador de `Box`, `Vec` e `String`.
//!
//! Espaço virtual do núcleo, igual nas duas arquiteturas (metade alta):
//!
//! | Região                       | Onde começa             |
//! |------------------------------|-------------------------|
//! | Mapa direto da RAM (HHDM)    | o que o Limine informar |
//! | Heap do núcleo               | `JANELA_HEAP`           |
//! | Área de testes               | `JANELA_TESTES`         |
//! | Registros de hardware (MMIO) | `JANELA_DISPOSITIVOS`   |
//! | Pilhas do núcleo             | `JANELA_PILHAS`         |
//! | Imagem do núcleo             | `0xffff_ffff_8000_0000` |
//!
//! A metade baixa é de cada processo (ver `upaon_abi::memoria`).

pub mod compartilhada;
pub mod fisica;
pub mod heap;
pub mod paginas;
pub mod pilhas;

use core::sync::atomic::{AtomicU64, Ordering};

use limine::memory_map::{Entry, EntryType};

use paginas::Tabela;
pub use paginas::{Erro, Tipo};

use crate::trava::Trava;

pub const TAMANHO_PAGINA: u64 = 4096;
pub const JANELA_HEAP: u64 = 0xffff_c000_0000_0000;
pub const TAMANHO_JANELA_HEAP: u64 = 64 << 30;
pub const JANELA_TESTES: u64 = 0xffff_d000_0000_0000;
pub const JANELA_DISPOSITIVOS: u64 = 0xffff_e000_0000_0000;
const TAMANHO_JANELA_DISPOSITIVOS: u64 = 64 << 30;
pub const JANELA_PILHAS: u64 = 0xffff_f000_0000_0000;
pub const TAMANHO_JANELA_PILHAS: u64 = 64 << 30;

static HHDM: AtomicU64 = AtomicU64::new(0);
/// Metade baixa do processo 0 (o próprio núcleo): no x86_64 é a tabela do
/// núcleo, que não mapeia nada embaixo; no ARM, uma tabela vazia.
static RAIZ_BAIXA_NUCLEO: AtomicU64 = AtomicU64::new(0);
static PROXIMO_DISPOSITIVO: AtomicU64 = AtomicU64::new(JANELA_DISPOSITIVOS);
static TABELA: Trava<Option<Tabela>> = Trava::new(None);

/// Endereço virtual, no mapa direto, de um endereço físico de RAM.
pub fn fisico_para_virtual(fisico: u64) -> u64 {
    fisico + HHDM.load(Ordering::Relaxed)
}

/// Onde o Limine carregou o núcleo.
pub struct Imagem {
    pub virtual_: u64,
    pub fisico: u64,
}

/// Região extra a mapear no mapa direto (por exemplo, a tela, se o mapa
/// de memória não a listar).
pub struct Regiao {
    pub fisico: u64,
    pub tamanho: u64,
    pub tipo: Tipo,
}

unsafe extern "C" {
    static __upaon_inicio: u8;
    static __upaon_texto: u8;
    static __upaon_leitura: u8;
    static __upaon_dados: u8;
    static __upaon_fim: u8;
}

/// Monta o gerenciador de páginas físicas, as tabelas de páginas do
/// Upaon e o heap. Depois disso, as tabelas do Limine não são mais usadas.
pub fn iniciar(mapa: &[&Entry], deslocamento_hhdm: u64, imagem: Imagem, extras: &[Regiao]) {
    HHDM.store(deslocamento_hhdm, Ordering::Relaxed);
    fisica::iniciar(mapa);

    let mut tabela = Tabela::nova().expect("sem memória para as tabelas de páginas");

    // Mapa direto da RAM, com as mesmas regiões que o Limine mapeia.
    let mut fim_ram = 0;
    for entrada in mapa {
        let tipo = match entrada.entry_type {
            EntryType::USABLE
            | EntryType::BOOTLOADER_RECLAIMABLE
            | EntryType::EXECUTABLE_AND_MODULES
            | EntryType::ACPI_RECLAIMABLE
            | EntryType::ACPI_NVS => Tipo::Dados,
            EntryType::FRAMEBUFFER => Tipo::Tela,
            _ => continue,
        };
        let inicio = entrada.base & !(TAMANHO_PAGINA - 1);
        let fim = (entrada.base + entrada.length).next_multiple_of(TAMANHO_PAGINA);
        fim_ram = fim_ram.max(fim);
        tabela
            .mapear(deslocamento_hhdm + inicio, inicio, fim - inicio, tipo)
            .expect("não consegui montar o mapa direto da memória");
    }
    for regiao in extras {
        let inicio = regiao.fisico & !(TAMANHO_PAGINA - 1);
        let fim = (regiao.fisico + regiao.tamanho).next_multiple_of(TAMANHO_PAGINA);
        fim_ram = fim_ram.max(fim);
        // Página a página: o que o mapa de memória já cobriu fica como está.
        for pagina in (inicio..fim).step_by(TAMANHO_PAGINA as usize) {
            match tabela.mapear(
                deslocamento_hhdm + pagina,
                pagina,
                TAMANHO_PAGINA,
                regiao.tipo,
            ) {
                Ok(()) | Err(Erro::JaMapeado) => {}
                Err(erro) => panic!("não consegui mapear a região extra: {erro:?}"),
            }
        }
    }
    assert!(
        deslocamento_hhdm + fim_ram <= JANELA_HEAP,
        "a RAM não cabe no mapa direto antes da janela do heap"
    );

    // Imagem do núcleo, com permissões por seção.
    let endereco = |simbolo: *const u8| simbolo as u64;
    let secoes = [
        (
            &raw const __upaon_inicio,
            &raw const __upaon_texto,
            Tipo::Dados,
        ),
        (
            &raw const __upaon_texto,
            &raw const __upaon_leitura,
            Tipo::Codigo,
        ),
        (
            &raw const __upaon_leitura,
            &raw const __upaon_dados,
            Tipo::Leitura,
        ),
        (
            &raw const __upaon_dados,
            &raw const __upaon_fim,
            Tipo::Dados,
        ),
    ];
    for (inicio, fim, tipo) in secoes {
        let (inicio, fim) = (endereco(inicio), endereco(fim));
        let fisico = inicio - imagem.virtual_ + imagem.fisico;
        tabela
            .mapear(inicio, fisico, fim - inicio, tipo)
            .expect("não consegui mapear a imagem do núcleo");
    }

    // A metade baixa do processo 0 fica vazia: no x86_64 é a própria
    // tabela do núcleo, cujas entradas do topo da metade alta já ficam
    // prontas para serem copiadas para os processos.
    let raiz_baixa = if crate::arq::mmu::METADE_ALTA_NA_MESMA_RAIZ {
        tabela
            .preparar_metade_alta()
            .expect("sem memória para as tabelas da metade alta");
        tabela.raiz()
    } else {
        fisica::alocar_zerada(1).expect("sem memória para a tabela vazia")
    };
    RAIZ_BAIXA_NUCLEO.store(raiz_baixa, Ordering::Relaxed);

    // SEGURANÇA: a tabela nova mapeia tudo o que o núcleo usa agora (a
    // imagem, a pilha e as estruturas do Limine, que ficam na RAM do mapa
    // direto, e a tela) nos mesmos endereços virtuais de antes.
    unsafe { crate::arq::mmu::ativar(tabela.raiz(), raiz_baixa) };
    *TABELA.pegar() = Some(tabela);

    heap::iniciar();
}

fn com_tabela<R>(f: impl FnOnce(&mut Tabela) -> R) -> R {
    f(TABELA
        .pegar()
        .as_mut()
        .expect("tabelas de páginas ainda não iniciadas"))
}

/// Espaço de endereços novo para um processo (metade baixa vazia).
pub fn nova_tabela_processo() -> Result<Tabela, Erro> {
    com_tabela(|nucleo| Tabela::nova_processo(nucleo))
}

/// Troca a metade baixa para a do processo (`None` = processo 0, o
/// núcleo).
///
/// # Segurança
/// A tabela precisa continuar existindo enquanto estiver em uso.
pub unsafe fn ativar_espaco(processo: Option<&Tabela>) {
    let raiz = processo.map_or(RAIZ_BAIXA_NUCLEO.load(Ordering::Relaxed), Tabela::raiz);
    // SEGURANÇA: a raiz é a de um processo, feita por `nova_tabela_processo`,
    // ou a do processo 0.
    unsafe { crate::arq::mmu::trocar_espaco(raiz) };
}

/// A tabela de páginas do processo 0 (no x86_64, com as duas metades): a
/// que os outros processadores usam ao acordar.
#[cfg_attr(target_arch = "aarch64", allow(dead_code))] // só os vários processadores do x86_64
pub fn raiz_do_nucleo() -> u64 {
    RAIZ_BAIXA_NUCLEO.load(Ordering::Relaxed)
}

/// Mapeia `tamanho` bytes de páginas físicas novas (não precisam ser
/// seguidas) a partir de `virtual_`.
pub fn mapear_novas(virtual_: u64, tamanho: u64) -> Result<(), Erro> {
    for deslocamento in (0..tamanho).step_by(TAMANHO_PAGINA as usize) {
        let fisico = fisica::alocar(1).ok_or(Erro::SemMemoria)?;
        if let Err(erro) = mapear(virtual_ + deslocamento, fisico, TAMANHO_PAGINA, Tipo::Dados) {
            fisica::liberar(fisico, 1);
            return Err(erro);
        }
    }
    Ok(())
}

/// Mapeia uma região física já conhecida em `virtual_`.
pub fn mapear(virtual_: u64, fisico: u64, tamanho: u64, tipo: Tipo) -> Result<(), Erro> {
    com_tabela(|t| t.mapear(virtual_, fisico, tamanho, tipo))
}

/// Desfaz o mapa de uma página de 4 KiB; devolve o endereço físico dela.
pub fn desmapear(virtual_: u64) -> Option<u64> {
    com_tabela(|t| t.desmapear(virtual_))
}

/// Endereço físico por trás de um endereço virtual.
pub fn traduzir(virtual_: u64) -> Option<u64> {
    com_tabela(|t| t.traduzir(virtual_))
}

/// Mapeia registros de hardware (MMIO) na janela de dispositivos e
/// devolve o endereço virtual que corresponde a `fisico`.
pub fn mapear_dispositivo(fisico: u64, tamanho: u64) -> usize {
    let inicio = fisico & !(TAMANHO_PAGINA - 1);
    let fim = (fisico + tamanho.max(1)).next_multiple_of(TAMANHO_PAGINA);
    let virtual_ = PROXIMO_DISPOSITIVO.fetch_add(fim - inicio, Ordering::Relaxed);
    assert!(
        virtual_ + (fim - inicio) <= JANELA_DISPOSITIVOS + TAMANHO_JANELA_DISPOSITIVOS,
        "a janela de dispositivos encheu"
    );
    // Página a página, para nunca usar páginas grandes em registros de hardware.
    for deslocamento in (0..fim - inicio).step_by(TAMANHO_PAGINA as usize) {
        mapear(
            virtual_ + deslocamento,
            inicio + deslocamento,
            TAMANHO_PAGINA,
            Tipo::Dispositivo,
        )
        .expect("não consegui mapear registros de hardware");
    }
    (virtual_ + (fisico - inicio)) as usize
}

/// Números para o comando `mem`.
pub struct Resumo {
    pub total: u64,
    pub livre: u64,
    pub heap_usado: u64,
    pub heap_tamanho: u64,
}

pub fn resumo() -> Resumo {
    let (utilizaveis, livres) = fisica::contagem();
    let (heap_usado, heap_tamanho) = heap::uso();
    Resumo {
        total: utilizaveis as u64 * TAMANHO_PAGINA,
        livre: livres as u64 * TAMANHO_PAGINA,
        heap_usado: heap_usado as u64,
        heap_tamanho: heap_tamanho as u64,
    }
}
