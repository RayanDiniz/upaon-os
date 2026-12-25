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
/// AP[1]: o modo usuário (EL0) também acessa.
const ACESSO_USUARIO: u64 = 1 << 6;
/// AP[2]: só leitura.
const SO_LEITURA: u64 = 1 << 7;
/// Não global: a tradução vale só para o processo atual.
const NAO_GLOBAL: u64 = 1 << 11;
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

/// No ARM a metade alta (TTBR1) é separada da baixa (TTBR0): os processos
/// só têm tabelas para a metade baixa.
pub const METADE_ALTA_NA_MESMA_RAIZ: bool = false;

/// Entrada que aponta para outra tabela. No ARM quem decide o acesso do
/// modo usuário é só a página final.
pub fn entrada_tabela(fisico: u64, _usuario: bool) -> u64 {
    fisico | TABELA_OU_PAGINA
}

/// Se o modo usuário acessa a página, diz se também pode escrever.
pub fn acesso_usuario(entrada: u64) -> Option<bool> {
    (entrada & ACESSO_USUARIO != 0).then_some(entrada & SO_LEITURA == 0)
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
        // Programas: o núcleo nunca executa daqui (PXN).
        Tipo::UsuarioCodigo => normal | ACESSO_USUARIO | SO_LEITURA | PXN | NAO_GLOBAL,
        Tipo::UsuarioLeitura => normal | ACESSO_USUARIO | SO_LEITURA | UXN | PXN | NAO_GLOBAL,
        Tipo::UsuarioDados => normal | ACESSO_USUARIO | UXN | PXN | NAO_GLOBAL,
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

/// Passa a usar a tabela `raiz` para a metade alta (TTBR1) e `raiz_baixa`
/// para a metade baixa (TTBR0), que depois muda a cada troca de processo.
///
/// # Segurança
/// A tabela precisa mapear tudo o que o núcleo usa agora nos mesmos
/// endereços. Chamar com as interrupções desligadas.
pub unsafe fn ativar(raiz: u64, raiz_baixa: u64) {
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
    // Metade baixa (TTBR0) igual à alta: 48 bits (T0SZ = 16), páginas de
    // 4 KiB (TG0 = 0) e a mesma cache e compartilhamento do TTBR1 (IRGN,
    // ORGN e SH). EPD0 = 0: a metade baixa é consultada. A1 = 0: o número
    // do espaço (ASID) vem do TTBR0.
    let campo = |valor: u64, de: u32, bits: u32| (valor >> de) & ((1 << bits) - 1);
    let tcr = (tcr & !0xFFFF & !(1 << 22))
        | 16
        | campo(tcr, 24, 2) << 8
        | campo(tcr, 26, 2) << 10
        | campo(tcr, 28, 2) << 12;
    // SEGURANÇA: sequência do manual do ARM para trocar a tabela em uso.
    unsafe {
        asm!(
            "dsb ish",
            "msr mair_el1, {mair}",
            "msr ttbr1_el1, {raiz}",
            "msr ttbr0_el1, {baixa}",
            "msr tcr_el1, {tcr}",
            "isb",
            "tlbi vmalle1",
            "dsb ish",
            "isb",
            mair = in(reg) mair,
            raiz = in(reg) raiz,
            baixa = in(reg) raiz_baixa,
            tcr = in(reg) tcr,
            options(nostack),
        )
    };
}

/// Troca a metade baixa (TTBR0) para a tabela do processo `raiz`. As
/// páginas de programa não são globais; por enquanto toda troca limpa a
/// cache de traduções (os números de espaço, ASID, ficam para depois).
///
/// # Segurança
/// `raiz` precisa ser uma tabela de processo (ou a vazia do processo 0).
pub unsafe fn trocar_espaco(raiz: u64) {
    let atual: u64;
    // SEGURANÇA: só lê o TTBR0.
    unsafe { asm!("mrs {}, ttbr0_el1", out(reg) atual, options(nomem, nostack)) };
    if atual & MASCARA_ENDERECO == raiz {
        return;
    }
    // SEGURANÇA: garantida por quem chama; sequência do manual do ARM.
    unsafe {
        asm!(
            "dsb ish",
            "msr ttbr0_el1, {}",
            "isb",
            "tlbi vmalle1",
            "dsb ish",
            "isb",
            in(reg) raiz,
            options(nostack),
        )
    };
}
