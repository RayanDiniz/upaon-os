//! Mapa provisório dos registros de dispositivos (MMIO).
//!
//! Na revisão 6 do protocolo, o Limine só mapeia a RAM, não os registros de
//! hardware. Até o gerenciador de memória da Etapa 2, o núcleo usa a metade
//! baixa do espaço de endereços (TTBR0), que o Limine deixa livre, para
//! mapear a região de dispositivos do QEMU `virt` com endereço virtual igual
//! ao físico.

use core::arch::asm;

/// Tabela de páginas do ARM: 512 entradas de 64 bits, alinhada em 4 KiB.
#[repr(C, align(4096))]
struct Tabela([u64; 512]);

static mut NIVEL0: Tabela = Tabela([0; 512]);
static mut NIVEL1: Tabela = Tabela([0; 512]);
static mut NIVEL2: Tabela = Tabela([0; 512]);

/// Entrada que aponta para a tabela do nível seguinte.
const TABELA: u64 = 0b11;
/// Entrada de bloco (2 MiB no nível 2).
const BLOCO: u64 = 0b01;
/// Índice do atributo de memória no MAIR_EL1. O Limine usa o 0 e o 1 e
/// garante que os outros estão livres.
const INDICE_DISPOSITIVO: u64 = 2;
const ATRIBUTO: u64 = INDICE_DISPOSITIVO << 2;
/// Bit de acesso; sem ele, o primeiro acesso gera uma exceção.
const ACESSADO: u64 = 1 << 10;
/// Nunca executar, nem no núcleo nem em programas.
const SEM_EXECUCAO: u64 = (1 << 53) | (1 << 54);
/// Device-nGnRnE: sem cache, sem juntar nem reordenar acessos.
const MAIR_DISPOSITIVO: u64 = 0x00;

const TAMANHO_BLOCO: u64 = 2 * 1024 * 1024;

/// Mapeia os blocos de 2 MiB que contêm cada endereço de `fisicos` como
/// memória de dispositivo, com endereço virtual igual ao físico.
///
/// `virtual_para_fisico` converte um endereço do núcleo em físico (a partir
/// do que o Limine informa sobre onde carregou o núcleo).
///
/// # Segurança
/// Chamar uma vez só, no início, antes de qualquer outro uso da metade baixa.
pub unsafe fn mapear_identidade(fisicos: &[u64], virtual_para_fisico: impl Fn(u64) -> u64) {
    let n0 = &raw mut NIVEL0;
    let n1 = &raw mut NIVEL1;
    let n2 = &raw mut NIVEL2;

    // SEGURANÇA: as tabelas só são usadas aqui, uma vez, antes de qualquer
    // outra coisa usar a metade baixa. Os endereços físicos vêm do Limine, e
    // a sequência de barreiras é a exigida pelo manual do ARM para trocar
    // tabelas de páginas.
    unsafe {
        for &fisico in fisicos {
            let bloco = fisico & !(TAMANHO_BLOCO - 1);
            assert!(
                bloco < 1 << 30,
                "o mapa provisório só cobre o primeiro 1 GiB"
            );
            let indice2 = (bloco / TAMANHO_BLOCO) as usize;
            (*n2).0[indice2] = bloco | BLOCO | ATRIBUTO | ACESSADO | SEM_EXECUCAO;
        }
        (*n1).0[0] = virtual_para_fisico(n2 as u64) | TABELA;
        (*n0).0[0] = virtual_para_fisico(n1 as u64) | TABELA;

        let mut mair: u64;
        asm!("mrs {}, mair_el1", out(reg) mair, options(nomem, nostack));
        mair = (mair & !(0xff << (8 * INDICE_DISPOSITIVO)))
            | (MAIR_DISPOSITIVO << (8 * INDICE_DISPOSITIVO));

        asm!(
            "dsb ishst",
            "msr mair_el1, {mair}",
            "msr ttbr0_el1, {ttbr0}",
            "isb",
            "tlbi vmalle1",
            "dsb ish",
            "isb",
            mair = in(reg) mair,
            ttbr0 = in(reg) virtual_para_fisico(n0 as u64),
            options(nostack),
        );
    }
}
