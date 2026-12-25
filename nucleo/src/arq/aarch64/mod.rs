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

/// Espera a próxima interrupção.
pub fn esperar_interrupcao() {
    // SEGURANÇA: `wfi` só espera um evento; não lê nem escreve memória.
    unsafe { asm!("wfi", options(nomem, nostack)) };
}

/// Mascara todas as interrupções.
pub fn desligar_interrupcoes() {
    // SEGURANÇA: só mascara interrupções (DAIF); não toca memória.
    unsafe { asm!("msr daifset, #0xf", options(nomem, nostack)) };
}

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
