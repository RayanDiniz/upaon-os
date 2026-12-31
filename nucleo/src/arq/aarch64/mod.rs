//! Suporte a ARM64 (aarch64).

mod aparelho;
pub mod contexto;
mod gic;
pub mod mmu;
pub mod pci;
pub mod serial;
mod temporizador;
mod vetores;

use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicU32, Ordering};

use aparelho::{Aparelho, MetodoPsci};

use crate::uma_vez::UmaVez;

pub const NOME: &str = "aarch64";

// Ponto de entrada real no ARM. O Limine (revisão 6) entra com PSTATE.SPSel
// = 0, ou seja, usando o SP_EL0. As exceções sempre trocam para o SP_EL1,
// então o núcleo passa a usar o SP_EL1 com a pilha que o Limine deu, antes
// de qualquer código Rust rodar.
global_asm!(
    ".global upaon_entrada_aarch64",
    "upaon_entrada_aarch64:",
    "mov x9, sp",
    "msr spsel, #1",
    "mov sp, x9",
    "b inicio",
);

static APARELHO: UmaVez<Aparelho> = UmaVez::new();
static INTERRUPCAO_SERIAL: AtomicU32 = AtomicU32::new(u32::MAX);
static INTERRUPCAO_TEMPORIZADOR: AtomicU32 = AtomicU32::new(u32::MAX);

fn aparelho() -> &'static Aparelho {
    APARELHO.pegar().expect("hardware ainda não lido")
}

/// Nada a fazer antes da tela: a serial só liga depois de ler a árvore de
/// dispositivos e de mapear os registros dela.
pub fn iniciar_cedo() {}

/// Lê o hardware na árvore de dispositivos que o carregador entregou.
pub fn descobrir(inicio: &crate::Inicio) -> Result<(), &'static str> {
    let ponteiro = inicio
        .arvore_dispositivos
        .ok_or("o carregador não entregou a árvore de dispositivos")?;
    // SEGURANÇA: o Limine deixa a árvore na memória do carregador, que o
    // núcleo não reaproveita.
    let arvore = unsafe { crate::dt::Arvore::de_ponteiro(ponteiro)? };
    APARELHO.definir(aparelho::ler(&arvore)?);
    Ok(())
}

/// Resumo do hardware para o `ver`.
pub fn hardware() -> super::Hardware {
    let ap = aparelho();
    super::Hardware {
        origem: "da árvore de dispositivos",
        maquina: ap.maquina,
        processadores: ap.processadores,
    }
}

/// Mapeia os registros da serial e do GIC e liga a serial.
pub fn iniciar_dispositivos() {
    let ap = aparelho();
    let mapear = |r: aparelho::Regiao| crate::memoria::mapear_dispositivo(r.endereco, r.tamanho);
    serial::iniciar(mapear(ap.serial));
    crate::console::serial_pronta();
    gic::iniciar(mapear(ap.gic_distribuidor), mapear(ap.gic_cpu));
    if let Some(ecam) = ap.pci_ecam {
        let tamanho = ecam.tamanho.min(pci::TAMANHO_MAPEADO);
        pci::definir_ecam(crate::memoria::mapear_dispositivo(ecam.endereco, tamanho));
    }
    INTERRUPCAO_SERIAL.store(ap.interrupcao_serial, Ordering::Relaxed);
    INTERRUPCAO_TEMPORIZADOR.store(ap.interrupcao_temporizador, Ordering::Relaxed);
    if let Some(r) = ap.relogio {
        RELOGIO.store(mapear(r), Ordering::Relaxed);
    }
    if let Some((r, pino)) = ap.botao_de_energia {
        PINO_DE_ENERGIA.store(pino, Ordering::Relaxed);
        PINOS.store(mapear(r), Ordering::Relaxed);
    }
}

/// Os registros do PL061 do botão de energia, depois de mapeados (0 sem
/// ele), o pino e se ele estava ligado na última olhada.
static PINOS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static PINO_DE_ENERGIA: AtomicU32 = AtomicU32::new(0);
static ENERGIA_LIGADO: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// No PL061, o registro de dados com todos os bits da máscara de endereço
/// (bits 9 a 2) ligados lê os 8 pinos de uma vez.
const PL061_DADOS: usize = 0x3fc;

/// Os registros do PL031, depois de mapeados (0 sem relógio).
static RELOGIO: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Os segundos desde 1/1/1970 (UTC) no relógio do aparelho, o PL031.
pub fn relogio() -> Option<u64> {
    let base = RELOGIO.load(Ordering::Relaxed);
    if base == 0 {
        return None;
    }
    // SEGURANÇA: o registro 0 do PL031 (RTCDR) só é lido; a região foi
    // mapeada como dispositivo em `iniciar_dispositivos`.
    let segundos = unsafe { core::ptr::read_volatile(base as *const u32) };
    Some(segundos as u64)
}

/// SCTLR_EL1.UMA: os programas podem mexer nas máscaras de interrupção.
const SCTLR_UMA: u64 = 1 << 9;

/// Liga a tabela de exceções, o GIC, o temporizador e a recepção da serial.
pub fn ligar_interrupcoes() {
    vetores::carregar();
    // Um programa não pode desligar as interrupções (e com isso o
    // agendador): sem UMA, `msr daifset` no EL0 vira exceção.
    // SEGURANÇA: só tira a permissão do EL0 nas máscaras; o resto do
    // SCTLR_EL1 fica como o Limine deixou.
    unsafe {
        asm!(
            "mrs {tmp}, sctlr_el1",
            "bic {tmp}, {tmp}, {uma}",
            "msr sctlr_el1, {tmp}",
            "isb",
            tmp = out(reg) _,
            uma = in(reg) SCTLR_UMA,
            options(nomem, nostack),
        )
    };
    gic::ligar(INTERRUPCAO_TEMPORIZADOR.load(Ordering::Relaxed));
    gic::ligar(INTERRUPCAO_SERIAL.load(Ordering::Relaxed));
    temporizador::iniciar(crate::tempo::TIQUES_POR_SEGUNDO);
    serial::ligar_recepcao();
    // SEGURANÇA: tabela de exceções e GIC prontos; libera as IRQs (bit I do DAIF).
    unsafe { asm!("msr daifclr, #2", options(nomem, nostack)) };
}

/// Chamado pela tabela de exceções a cada IRQ.
pub(super) fn tratar_irq() {
    let mut relogio = false;
    while let Some(intid) = gic::reconhecer() {
        if intid == INTERRUPCAO_TEMPORIZADOR.load(Ordering::Relaxed) {
            crate::tempo::tique();
            temporizador::rearmar();
            relogio = true;
        } else if intid == INTERRUPCAO_SERIAL.load(Ordering::Relaxed) {
            serial::ao_receber();
        }
        gic::fim(intid);
    }
    if relogio {
        // Fim da fatia de tempo: talvez seja a vez de outro processo.
        crate::proc::tique();
    }
}

/// SCTLR_EL1.SPAN: com ele em 0, toda exceção vinda de um programa liga o
/// PAN sozinha.
const SCTLR_SPAN: u64 = 1 << 23;

/// Liga as proteções do processador que o Upaon usa (seção 5.2 de
/// `docs/05-seguranca.md`) e devolve os nomes das que ficaram ligadas.
///
/// - W^X: as páginas de escrita não executam (UXN e PXN, em `mmu`), e o
///   núcleo nunca executa página de programa (PXN).
/// - PAN (ARMv8.1): o núcleo não lê nem escreve página de programa. O
///   Upaon copia os dados dos programas pelo mapa direto da memória
///   física, nunca pelo endereço do programa.
pub fn ligar_protecoes() -> alloc::vec::Vec<&'static str> {
    let mut ligadas = alloc::vec!["W^X (UXN/PXN)"];
    let mmfr1: u64;
    // SEGURANÇA: só lê um registro de identificação.
    unsafe { asm!("mrs {}, id_aa64mmfr1_el1", out(reg) mmfr1, options(nomem, nostack)) };
    if (mmfr1 >> 20) & 0xf != 0 {
        // SEGURANÇA: o núcleo não acessa páginas de programa pelo endereço
        // do programa, então o PAN não muda nada no que ele já faz. A
        // instrução é `msr pan, #1`, escrita em código de máquina porque o
        // alvo padrão do Rust não conta com o ARMv8.1.
        unsafe {
            asm!(
                "mrs {tmp}, sctlr_el1",
                "bic {tmp}, {tmp}, {span}",
                "msr sctlr_el1, {tmp}",
                "isb",
                ".inst 0xd500419f",
                tmp = out(reg) _,
                span = in(reg) SCTLR_SPAN,
                options(nomem, nostack),
            )
        };
        ligadas.push("PAN");
    }
    ligadas
}

/// Um contador que anda sem parar (o contador virtual do temporizador),
/// para misturar no sorteio de `chamadas::aleatorio`.
pub fn contador_ciclos() -> u64 {
    let valor: u64;
    // SEGURANÇA: só lê o contador.
    unsafe { asm!("mrs {}, cntvct_el0", out(reg) valor, options(nomem, nostack)) };
    valor
}

/// Espera a próxima interrupção.
/// O botão de energia: no ARM, ainda não (vem com o PinePhone, Etapa 13).
/// Diz se o botão de energia foi apertado desde a última vez (Etapa 13):
/// o pino do PL061 subiu (o QEMU `virt` liga o pino por 100 ms a cada
/// aperto; o núcleo olha a cada tique).
pub fn botao_de_energia() -> bool {
    let base = PINOS.load(Ordering::Relaxed);
    if base == 0 {
        return false;
    }
    // SEGURANÇA: o registro de dados do PL061 só é lido; a região foi
    // mapeada como dispositivo em `iniciar_dispositivos`.
    let dados = unsafe { core::ptr::read_volatile((base + PL061_DADOS) as *const u32) };
    let ligado = dados & (1 << PINO_DE_ENERGIA.load(Ordering::Relaxed)) != 0;
    let antes = ENERGIA_LIGADO.swap(ligado, Ordering::Relaxed);
    ligado && !antes
}

pub fn esperar_interrupcao() {
    // SEGURANÇA: `wfi` só espera um evento; não lê nem escreve memória.
    unsafe { asm!("wfi", options(nomem, nostack)) };
}

/// Mascara todas as interrupções.
pub fn desligar_interrupcoes() {
    // SEGURANÇA: só mascara interrupções (DAIF); não toca memória.
    unsafe { asm!("msr daifset, #0xf", options(nomem, nostack)) };
}

/// No ARM o Upaon ainda usa um processador só: os outros núcleos chegam
/// com o primeiro aparelho ARM de verdade (o PinePhone, Etapa 13).
pub const MAX_CPUS: usize = 1;

pub fn cpu_atual() -> usize {
    0
}

pub fn cpus_ligados() -> usize {
    1
}

pub fn ligar_outros_processadores() -> usize {
    1
}

/// Com um processador só, não há traduções guardadas em outro lugar.
pub fn limpar_traducoes() {}

/// Mascara as IRQs e diz se elas estavam ligadas.
pub fn desligar_interrupcoes_salvando() -> bool {
    let daif: u64;
    // SEGURANÇA: lê as máscaras e liga a da IRQ (bit I do DAIF).
    unsafe { asm!("mrs {}, daif", "msr daifset, #2", out(reg) daif, options(nomem, nostack)) };
    daif & (1 << 7) == 0
}

/// Volta as IRQs ao estado guardado por `desligar_interrupcoes_salvando`.
pub fn restaurar_interrupcoes(ligadas: bool) {
    if ligadas {
        // SEGURANÇA: só tira a máscara da IRQ.
        unsafe { asm!("msr daifclr, #2", options(nomem, nostack)) };
    }
}

/// Mascara todas as interrupções e deixa o processador parado para sempre.
pub fn parar() -> ! {
    desligar_interrupcoes();
    loop {
        esperar_interrupcao();
    }
}

/// Chamada ao firmware pelo PSCI (interface padrão do ARM para energia),
/// pelo método que a árvore de dispositivos indicou.
fn psci(funcao: u32) {
    match APARELHO.pegar().and_then(|ap| ap.psci) {
        // SEGURANÇA: chamadas de firmware PSCI; as funções usadas aqui não voltam.
        Some(MetodoPsci::Hvc) => unsafe {
            asm!("hvc #0", inout("x0") funcao as u64 => _, options(nomem, nostack))
        },
        Some(MetodoPsci::Smc) => unsafe {
            asm!("smc #0", inout("x0") funcao as u64 => _, options(nomem, nostack))
        },
        None => crate::logln!("Este aparelho não informou como desligar (PSCI)."),
    }
}

/// Reinicia pelo PSCI (SYSTEM_RESET).
pub fn reiniciar() -> ! {
    psci(0x8400_0009);
    parar();
}

/// Desliga pelo PSCI (SYSTEM_OFF).
pub fn desligar() -> ! {
    psci(0x8400_0008);
    parar();
}
