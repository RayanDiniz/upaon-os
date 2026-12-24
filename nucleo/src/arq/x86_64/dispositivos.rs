//! Mapa provisório de registros de dispositivos (MMIO) no x86_64.
//!
//! Na revisão 6 do protocolo, o Limine só mapeia a RAM. Até o gerenciador
//! de memória da Etapa 2, o núcleo põe na metade baixa (entrada 0 da PML4,
//! que o Limine deixa livre) páginas de 2 MiB com endereço virtual igual ao
//! físico e sem cache.

use core::arch::asm;

#[repr(C, align(4096))]
struct Tabela([u64; 512]);

static mut PDPT: Tabela = Tabela([0; 512]);
static mut PD: [Tabela; 4] = [const { Tabela([0; 512]) }; 4];

const PRESENTE: u64 = 1 << 0;
const ESCRITA: u64 = 1 << 1;
const SEM_CACHE: u64 = (1 << 3) | (1 << 4); // PWT e PCD
const PAGINA_GRANDE: u64 = 1 << 7;
const SEM_EXECUCAO: u64 = 1 << 63;
const TAMANHO_BLOCO: u64 = 2 * 1024 * 1024;

/// Mapeia os blocos de 2 MiB que contêm cada endereço de `fisicos` (abaixo
/// de 4 GiB) com endereço virtual igual ao físico.
///
/// # Segurança
/// Chamar uma vez só, no início, antes de qualquer outro uso da metade
/// baixa. `deslocamento_hhdm` é o do Limine.
pub unsafe fn mapear_identidade(
    fisicos: &[u64],
    virtual_para_fisico: impl Fn(u64) -> u64,
    deslocamento_hhdm: u64,
) {
    let pdpt = &raw mut PDPT;
    let pd = &raw mut PD;
    // SEGURANÇA: as tabelas só são escritas aqui. A PML4 atual é a do
    // Limine, acessível pelo mapa direto (HHDM); a entrada 0 (metade baixa)
    // fica livre na revisão 6 do protocolo.
    unsafe {
        for (i, tabela) in (*pd).iter().enumerate() {
            (*pdpt).0[i] = virtual_para_fisico(tabela as *const Tabela as u64) | PRESENTE | ESCRITA;
        }
        for &fisico in fisicos {
            assert!(
                fisico < 1 << 32,
                "o mapa provisório só cobre os primeiros 4 GiB"
            );
            let bloco = fisico & !(TAMANHO_BLOCO - 1);
            let gib = (bloco >> 30) as usize;
            let indice = ((bloco >> 21) & 0x1FF) as usize;
            (*pd)[gib].0[indice] =
                bloco | PRESENTE | ESCRITA | SEM_CACHE | PAGINA_GRANDE | SEM_EXECUCAO;
        }
        let cr3: u64;
        asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
        let pml4 = ((cr3 & 0x000F_FFFF_FFFF_F000) + deslocamento_hhdm) as *mut u64;
        pml4.write_volatile(virtual_para_fisico(pdpt as u64) | PRESENTE | ESCRITA);
        // Recarregar o CR3 limpa a cache de traduções (TLB).
        asm!("mov cr3, {}", in(reg) cr3, options(nostack));
    }
}
