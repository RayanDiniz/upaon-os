//! Formato das entradas de tabela de páginas do x86_64 e troca de tabela.

use core::arch::asm;

use crate::memoria::Tipo;

const PRESENTE: u64 = 1 << 0;
const ESCRITA: u64 = 1 << 1;
/// O modo usuário (anel 3) pode acessar. Precisa estar em todos os níveis.
const USUARIO: u64 = 1 << 2;
/// Junto com PCD e o bit PAT, escolhe o tipo de cache na tabela PAT.
const PWT: u64 = 1 << 3;
const PCD: u64 = 1 << 4;
/// Nos níveis 1 e 2: a entrada é uma página grande, não uma tabela.
const GRANDE: u64 = 1 << 7;
/// Global: não sai da cache de traduções quando o CR3 muda.
const GLOBAL: u64 = 1 << 8;
const PAT_4K: u64 = 1 << 7;
const PAT_GRANDE: u64 = 1 << 12;
const SEM_EXECUCAO: u64 = 1 << 63;
const MASCARA_ENDERECO: u64 = 0x000F_FFFF_FFFF_F000;

/// Tabela PAT do Upaon: 0 = normal (WB), 3 = sem cache (UC), 5 = escrita
/// combinada (WC, para a tela). As outras seguem o padrão do processador.
const PAT: u64 = 0x0007_0106_0007_0406;
const MSR_PAT: u32 = 0x277;
const MSR_EFER: u32 = 0xC000_0080;
const EFER_NXE: u64 = 1 << 11;
const CR0_WP: u64 = 1 << 16;
const CR4_PGE: u64 = 1 << 7;
const CR4_LA57: u64 = 1 << 12;

/// No x86_64 a mesma tabela do topo (CR3) tem as duas metades, então cada
/// processo leva uma cópia das entradas do núcleo.
pub const METADE_ALTA_NA_MESMA_RAIZ: bool = true;

pub fn entrada_tabela(fisico: u64, usuario: bool) -> u64 {
    fisico | PRESENTE | ESCRITA | if usuario { USUARIO } else { 0 }
}

/// Se o modo usuário acessa a página, diz se também pode escrever.
pub fn acesso_usuario(entrada: u64) -> Option<bool> {
    (entrada & USUARIO != 0).then_some(entrada & ESCRITA != 0)
}

pub fn valida(entrada: u64) -> bool {
    entrada & PRESENTE != 0
}

/// Nos níveis 0 a 2, diz se a entrada aponta para outra tabela.
pub fn aponta_tabela(entrada: u64, nivel: usize) -> bool {
    nivel == 0 || entrada & GRANDE == 0
}

pub fn endereco(entrada: u64) -> u64 {
    entrada & MASCARA_ENDERECO
}

/// Entrada final: página de 4 KiB no nível 3, de 2 MiB no nível 2.
pub fn entrada_folha(fisico: u64, nivel: usize, tipo: Tipo) -> u64 {
    let grande = nivel < 3;
    let bit_pat = if grande { PAT_GRANDE } else { PAT_4K };
    let permissoes = match tipo {
        Tipo::Codigo => 0,
        Tipo::Leitura => SEM_EXECUCAO,
        Tipo::Dados => ESCRITA | SEM_EXECUCAO,
        Tipo::Dispositivo => ESCRITA | SEM_EXECUCAO | PCD | PWT,
        Tipo::Tela => ESCRITA | SEM_EXECUCAO | PWT | bit_pat,
        // Páginas de programa não são globais: saem da cache de traduções
        // quando o CR3 troca de processo.
        Tipo::UsuarioCodigo => USUARIO,
        Tipo::UsuarioLeitura => USUARIO | SEM_EXECUCAO,
        Tipo::UsuarioDados => USUARIO | ESCRITA | SEM_EXECUCAO,
    };
    let global = if tipo.usuario() { 0 } else { GLOBAL };
    fisico | PRESENTE | global | permissoes | if grande { GRANDE } else { 0 }
}

/// O x86 não precisa de barreira depois de criar entradas novas.
pub fn sincronizar() {}

/// Tira uma página da cache de traduções.
pub fn invalidar(virtual_: u64) {
    // SEGURANÇA: `invlpg` só descarta uma tradução da cache.
    unsafe { asm!("invlpg [{}]", in(reg) virtual_, options(nostack)) };
}

/// Lê um registro específico do modelo (MSR).
pub fn ler_msr(msr: u32) -> u64 {
    let (baixo, alto): (u32, u32);
    // SEGURANÇA: só lê um MSR que todo processador x86_64 tem.
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") baixo, out("edx") alto, options(nomem, nostack))
    };
    (alto as u64) << 32 | baixo as u64
}

/// Escreve um registro específico do modelo (MSR).
///
/// # Segurança
/// O MSR e o valor precisam fazer sentido; muitos MSRs mudam o modo do
/// processador.
pub unsafe fn escrever_msr(msr: u32, valor: u64) {
    // SEGURANÇA: garantida por quem chama.
    unsafe {
        asm!("wrmsr", in("ecx") msr, in("eax") valor as u32, in("edx") (valor >> 32) as u32, options(nostack))
    };
}

/// Passa a usar a tabela de páginas `raiz`. A `raiz_baixa` só existe no
/// ARM; aqui a mesma tabela tem as duas metades.
///
/// # Segurança
/// A tabela precisa mapear tudo o que o núcleo usa agora nos mesmos
/// endereços. Chamar com as interrupções desligadas.
pub unsafe fn ativar(raiz: u64, _raiz_baixa: u64) {
    let (cr0, cr4): (u64, u64);
    // SEGURANÇA: só lê registros de controle.
    unsafe {
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
    }
    assert!(
        cr4 & CR4_LA57 == 0,
        "o carregador ligou tabelas de 5 níveis; o Upaon usa 4"
    );
    // SEGURANÇA: a sequência segue o manual da Intel: liga o bit de "não
    // executar" e a proteção de escrita do núcleo, troca a tabela PAT
    // limpando as caches, carrega a raiz nova e desliga e liga o PGE para
    // jogar fora também as traduções globais do Limine.
    unsafe {
        escrever_msr(MSR_EFER, ler_msr(MSR_EFER) | EFER_NXE);
        asm!("mov cr0, {}", in(reg) cr0 | CR0_WP, options(nostack));
        asm!("wbinvd", options(nostack));
        escrever_msr(MSR_PAT, PAT);
        asm!("mov cr3, {}", in(reg) raiz, options(nostack));
        asm!("mov cr4, {}", in(reg) cr4 & !CR4_PGE, options(nostack));
        asm!("mov cr4, {}", in(reg) cr4 | CR4_PGE, options(nostack));
    }
}

/// Nos outros processadores (Etapa 11): a mesma tabela PAT do primeiro. O
/// trampolim já ligou o bit de não executar, a proteção de escrita e as
/// páginas globais.
pub fn preparar_outro_processador() {
    // SEGURANÇA: o mesmo valor que `ativar` pôs no primeiro processador.
    unsafe { escrever_msr(MSR_PAT, PAT) };
}

/// Joga fora todas as traduções guardadas, até as globais (as do núcleo):
/// desliga e liga o PGE.
pub fn limpar_traducoes() {
    let cr4: u64;
    // SEGURANÇA: só lê e reescreve o CR4, desligando e religando o PGE.
    unsafe {
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        asm!("mov cr4, {}", in(reg) cr4 & !CR4_PGE, options(nostack));
        asm!("mov cr4, {}", in(reg) cr4, options(nostack));
    }
}

/// Troca o espaço de endereços: `raiz` é a tabela do processo (ou a do
/// núcleo, para o processo 0). As páginas do núcleo são globais e ficam na
/// cache de traduções; as do processo anterior saem.
///
/// # Segurança
/// A tabela precisa ter a metade alta do núcleo (ver
/// `Tabela::nova_processo`).
pub unsafe fn trocar_espaco(raiz: u64) {
    let atual: u64;
    // SEGURANÇA: só lê o CR3.
    unsafe { asm!("mov {}, cr3", out(reg) atual, options(nomem, nostack)) };
    if atual & MASCARA_ENDERECO != raiz {
        // SEGURANÇA: garantida por quem chama.
        unsafe { asm!("mov cr3, {}", in(reg) raiz, options(nostack)) };
    }
}
