//! Tabela de segmentos (GDT) e TSS do Upaon.
//!
//! No modo 64 bits os segmentos quase não fazem nada, mas o processador
//! ainda exige: um segmento de código e um de dados para o núcleo (anel 0)
//! e para os programas (anel 3), e uma TSS, que diz qual pilha do núcleo
//! usar quando uma interrupção chega com um programa rodando.
//!
//! A ordem dos segmentos é a que a instrução `syscall` espera (registro
//! STAR): código do núcleo, dados do núcleo, dados do usuário, código do
//! usuário.

use core::arch::asm;

pub const CODIGO_NUCLEO: u16 = 0x08;
pub const DADOS_NUCLEO: u16 = 0x10;
/// Seletores dos programas, já com o nível de privilégio 3 nos bits baixos.
pub const DADOS_USUARIO: u16 = 0x18 | 3;
pub const CODIGO_USUARIO: u16 = 0x20 | 3;
const TSS: u16 = 0x28;

/// Índice da pilha extra (IST) da falha dupla.
pub const IST_FALHA_DUPLA: u8 = 1;
const TAMANHO_PILHA_FALHA_DUPLA: usize = 16 * 1024;

#[repr(C, packed(4))]
struct Tss {
    reservado0: u32,
    /// Pilhas do núcleo por anel; só a do anel 0 é usada.
    rsp: [u64; 3],
    reservado1: u64,
    ist: [u64; 7],
    reservado2: u64,
    reservado3: u16,
    mapa_portas: u16,
}

static mut TSS_UPAON: Tss = Tss {
    reservado0: 0,
    rsp: [0; 3],
    reservado1: 0,
    ist: [0; 7],
    reservado2: 0,
    reservado3: 0,
    // Sem mapa de portas: os programas não acessam portas de E/S.
    mapa_portas: core::mem::size_of::<Tss>() as u16,
};

#[repr(C, align(16))]
struct PilhaFalhaDupla([u8; TAMANHO_PILHA_FALHA_DUPLA]);
static mut PILHA_FALHA_DUPLA: PilhaFalhaDupla = PilhaFalhaDupla([0; TAMANHO_PILHA_FALHA_DUPLA]);

/// Nulo, código e dados do núcleo, dados e código do usuário, e a TSS (que
/// ocupa duas entradas).
static mut GDT: [u64; 7] = [
    0,
    0x00AF_9A00_0000_FFFF, // código 64 bits, anel 0
    0x00CF_9200_0000_FFFF, // dados, anel 0
    0x00CF_F200_0000_FFFF, // dados, anel 3
    0x00AF_FA00_0000_FFFF, // código 64 bits, anel 3
    0,
    0,
];

#[repr(C, packed)]
struct Ponteiro {
    limite: u16,
    base: u64,
}

/// Carrega a GDT e a TSS do Upaon no lugar das do Limine e recarrega os
/// registros de segmento.
pub fn carregar() {
    let tss = &raw mut TSS_UPAON;
    let gdt = &raw mut GDT;
    // SEGURANÇA: só este código escreve na TSS e na GDT, antes das
    // interrupções serem ligadas; depois disso só a pilha do anel 0 muda.
    unsafe {
        let topo_falha_dupla =
            (&raw mut PILHA_FALHA_DUPLA) as u64 + TAMANHO_PILHA_FALHA_DUPLA as u64;
        (*tss).ist[IST_FALHA_DUPLA as usize - 1] = topo_falha_dupla;

        let base = tss as u64;
        let limite = (core::mem::size_of::<Tss>() - 1) as u64;
        (*gdt)[5] = (limite & 0xFFFF)
            | (base & 0xFF_FFFF) << 16
            | 0x89 << 40 // presente, TSS de 64 bits livre
            | ((limite >> 16) & 0xF) << 48
            | ((base >> 24) & 0xFF) << 56;
        (*gdt)[6] = base >> 32;

        let ponteiro = Ponteiro {
            limite: (core::mem::size_of::<[u64; 7]>() - 1) as u16,
            base: gdt as u64,
        };
        asm!(
            "lgdt [{ponteiro}]",
            // Recarrega o CS com um retorno distante.
            "push {codigo}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            "retfq",
            "2:",
            "mov ds, {dados:x}",
            "mov es, {dados:x}",
            "mov ss, {dados:x}",
            "mov fs, {nulo:x}",
            "mov gs, {nulo:x}",
            "ltr {tss:x}",
            ponteiro = in(reg) &ponteiro,
            codigo = in(reg) CODIGO_NUCLEO as u64,
            dados = in(reg) DADOS_NUCLEO as u64,
            nulo = in(reg) 0u64,
            tss = in(reg) TSS as u64,
            tmp = out(reg) _,
        );
    }
}

/// Pilha do núcleo que o processador usa quando uma interrupção chega com
/// um programa rodando.
pub fn definir_pilha_nucleo(topo: u64) {
    let tss = &raw mut TSS_UPAON;
    // SEGURANÇA: um processador só, chamado com as interrupções desligadas;
    // a TSS fica numa variável estática.
    unsafe { (&raw mut (*tss).rsp[0]).write_unaligned(topo) };
}
