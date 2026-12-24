//! Formato das entradas de tabela de páginas do ARM64 (páginas de 4 KiB) e
//! troca de tabela.

use core::arch::asm;

use crate::memoria::Tipo;

const VALIDA: u64 = 1 << 0;
/// Nos níveis 0 a 2: aponta para uma tabela. No nível 3: página de 4 KiB.
const TABELA_OU_PAGINA: u64 = 0b11;
/// Bloco (página grande) nos níveis 1 e 2.
const BLOCO: u64 = 0b01;
/// Bit de acesso; sem ele, o primeiro acesso gera uma exceção.
const ACESSADO: u64 = 1 << 10;
const COMPARTILHADO_INTERNO: u64 = 0b11 << 8;
/// AP[2]: só leitura.
const SO_LEITURA: u64 = 1 << 7;
/// O núcleo não executa daqui.
const PXN: u64 = 1 << 53;
/// Programas não executam daqui.
const UXN: u64 = 1 << 54;
const MASCARA_ENDERECO: u64 = 0x0000_FFFF_FFFF_F000;

/// Índices no MAIR_EL1. O 0 é a memória normal do Limine; o 2 e o 3 são
/// do Upaon.
const ATRIBUTO_NORMAL: u64 = 0;
const ATRIBUTO_DISPOSITIVO: u64 = 2;
const ATRIBUTO_SEM_CACHE: u64 = 3;
/// Device-nGnRnE: sem cache, sem juntar nem reordenar acessos.
const MAIR_DISPOSITIVO: u64 = 0x00;
/// Memória normal sem cache, para a tela.
const MAIR_SEM_CACHE: u64 = 0x44;

const fn atributo(indice: u64) -> u64 {
    indice << 2
}

pub fn entrada_tabela(fisico: u64) -> u64 {
    fisico | TABELA_OU_PAGINA
}

pub fn valida(entrada: u64) -> bool {
    entrada & VALIDA != 0
}

/// Nos níveis 0 a 2, diz se a entrada aponta para outra tabela.
pub fn aponta_tabela(entrada: u64, nivel: usize) -> bool {
    nivel == 0 || entrada & 0b10 != 0
}

pub fn endereco(entrada: u64) -> u64 {
    entrada & MASCARA_ENDERECO
}

/// Entrada final: página de 4 KiB no nível 3, bloco de 2 MiB no nível 2.
pub fn entrada_folha(fisico: u64, nivel: usize, tipo: Tipo) -> u64 {
    let forma = if nivel == 3 { TABELA_OU_PAGINA } else { BLOCO };
    let normal = atributo(ATRIBUTO_NORMAL) | COMPARTILHADO_INTERNO;
    let resto = match tipo {
        Tipo::Codigo => normal | SO_LEITURA | UXN,
        Tipo::Leitura => normal | SO_LEITURA | UXN | PXN,
        Tipo::Dados => normal | UXN | PXN,
        Tipo::Dispositivo => atributo(ATRIBUTO_DISPOSITIVO) | UXN | PXN,
        Tipo::Tela => atributo(ATRIBUTO_SEM_CACHE) | COMPARTILHADO_INTERNO | UXN | PXN,
    };
    fisico | forma | ACESSADO | resto
}

/// Garante que entradas novas já valem para os próximos acessos.
pub fn sincronizar() {
    // SEGURANÇA: só barreiras.
    unsafe { asm!("dsb ishst", "isb", options(nostack)) };
}

/// Tira uma página da cache de traduções.
pub fn invalidar(virtual_: u64) {
    // SEGURANÇA: só descarta uma tradução; a sequência é a do manual do ARM.
    unsafe {
        asm!(
            "dsb ishst",
            "tlbi vaae1is, {}",
            "dsb ish",
            "isb",
            in(reg) (virtual_ >> 12) & 0x0FFF_FFFF_FFFF,
            options(nostack),
        )
    };
}

/// Passa a usar a tabela `raiz` para a metade alta (TTBR1) e desliga a
/// metade baixa (TTBR0) até existirem programas.
///
/// # Segurança
/// A tabela precisa mapear tudo o que o núcleo usa agora nos mesmos
/// endereços. Chamar com as interrupções desligadas.
pub unsafe fn ativar(raiz: u64) {
    let (mut mair, tcr): (u64, u64);
    // SEGURANÇA: só lê registros de configuração da MMU.
    unsafe {
        asm!("mrs {}, mair_el1", out(reg) mair, options(nomem, nostack));
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack));
    }
    let granulo = (tcr >> 30) & 0b11;
    let t1sz = (tcr >> 16) & 0x3F;
    assert!(
        granulo == 0b10 && t1sz == 16,
        "a MMU veio configurada de um jeito que o Upaon ainda não usa (TCR {tcr:#x})"
    );
    for (indice, valor) in [
        (ATRIBUTO_DISPOSITIVO, MAIR_DISPOSITIVO),
        (ATRIBUTO_SEM_CACHE, MAIR_SEM_CACHE),
    ] {
        mair = (mair & !(0xFF << (8 * indice))) | (valor << (8 * indice));
    }
    // EPD0: a metade baixa não é consultada (qualquer acesso lá falha).
    let tcr = tcr | 1 << 7;
    // SEGURANÇA: sequência do manual do ARM para trocar a tabela em uso.
    unsafe {
        asm!(
            "dsb ish",
            "msr mair_el1, {mair}",
            "msr ttbr1_el1, {raiz}",
            "msr tcr_el1, {tcr}",
            "isb",
            "tlbi vmalle1",
            "dsb ish",
            "isb",
            mair = in(reg) mair,
            raiz = in(reg) raiz,
            tcr = in(reg) tcr,
            options(nostack),
        )
    };
}
