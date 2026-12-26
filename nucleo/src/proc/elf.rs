//! Carregador de programas no formato ELF64.
//!
//! Aceita programas PIE (tipo `DYN`, como o Upaon compila desde a Etapa 9)
//! e de endereço fixo (`EXEC`), da arquitetura do núcleo, com as partes
//! carregáveis inteiras na metade baixa. Um PIE vai para um lugar sorteado
//! a cada execução (ASLR): o núcleo soma um deslocamento a todos os
//! endereços e aplica as relocações `RELATIVE` de `.rela.dyn`. Cada parte
//! vai para páginas novas, copiadas do arquivo, com a permissão que o ELF
//! pede: ler, ler e executar, ou ler e escrever. Nada fica gravável e
//! executável ao mesmo tempo. As relocações são escritas pelo mapa direto
//! antes de o programa rodar, então o que elas mudam pode ficar só para
//! leitura.

use alloc::vec::Vec;

use upaon_abi::memoria::{FIM_USUARIO, INICIO_MAPAS, MENOR_ENDERECO};

use crate::memoria::paginas::Tabela;
use crate::memoria::{self, TAMANHO_PAGINA, Tipo, fisica};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erro {
    NaoEElf,
    OutraArquitetura,
    NaoExecutavel,
    ParteInvalida,
    GravavelEExecutavel,
    PartesSobrepostas,
    SemMemoria,
    RelocacaoInvalida,
}

impl core::fmt::Display for Erro {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Erro::NaoEElf => "não é um programa ELF de 64 bits",
            Erro::OutraArquitetura => "é de outra arquitetura",
            Erro::NaoExecutavel => "não é um executável",
            Erro::ParteInvalida => "tem uma parte fora do arquivo ou da memória do programa",
            Erro::GravavelEExecutavel => "pede uma parte gravável e executável ao mesmo tempo",
            Erro::PartesSobrepostas => "tem partes na mesma página",
            Erro::SemMemoria => "faltou memória",
            Erro::RelocacaoInvalida => "tem uma relocação que o Upaon não sabe aplicar",
        })
    }
}

#[cfg(target_arch = "aarch64")]
const MAQUINA: u16 = 183; // EM_AARCH64
#[cfg(target_arch = "x86_64")]
const MAQUINA: u16 = 62; // EM_X86_64

/// A relocação "base + valor" de cada arquitetura.
#[cfg(target_arch = "aarch64")]
const R_RELATIVE: u32 = 1027; // R_AARCH64_RELATIVE
#[cfg(target_arch = "x86_64")]
const R_RELATIVE: u32 = 8; // R_X86_64_RELATIVE

const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const DT_NULL: u64 = 0;
const DT_RELA: u64 = 7;
const DT_RELASZ: u64 = 8;
const DT_RELAENT: u64 = 9;
const DT_REL: u64 = 17;
const DT_RELR: u64 = 36;

/// Até onde o deslocamento de um PIE vai: 2^24 páginas (64 GiB acima do
/// endereço em que ele foi ligado), longe da memória de `mapear`.
const PAGINAS_DE_DESLOCAMENTO: u64 = 1 << 24;
const PF_X: u32 = 1;
const PF_W: u32 = 2;

fn ler_u16(dados: &[u8], em: usize) -> Option<u16> {
    Some(u16::from_le_bytes(dados.get(em..em + 2)?.try_into().ok()?))
}

fn ler_u32(dados: &[u8], em: usize) -> Option<u32> {
    Some(u32::from_le_bytes(dados.get(em..em + 4)?.try_into().ok()?))
}

fn ler_u64(dados: &[u8], em: usize) -> Option<u64> {
    Some(u64::from_le_bytes(dados.get(em..em + 8)?.try_into().ok()?))
}

/// Uma parte carregável (PT_LOAD).
struct Parte {
    flags: u32,
    deslocamento: u64,
    virtual_: u64,
    tamanho_arquivo: u64,
    tamanho_memoria: u64,
}

/// Cabeçalho do ELF: ponto de entrada e onde fica a tabela de partes.
struct Cabecalho {
    pie: bool,
    entrada: u64,
    inicio_tabela: usize,
    tamanho_entrada: usize,
    quantas: usize,
}

fn ler_cabecalho(dados: &[u8]) -> Result<Cabecalho, Erro> {
    // Identificação: "\x7fELF", 64 bits (2), little-endian (1).
    if dados.len() < 64 || dados[..4] != *b"\x7fELF" || dados[4] != 2 || dados[5] != 1 {
        return Err(Erro::NaoEElf);
    }
    let campo16 = |em| ler_u16(dados, em).ok_or(Erro::NaoEElf);
    if campo16(18)? != MAQUINA {
        return Err(Erro::OutraArquitetura);
    }
    let pie = match campo16(16)? {
        ET_EXEC => false,
        ET_DYN => true,
        _ => return Err(Erro::NaoExecutavel),
    };
    let cabecalho = Cabecalho {
        pie,
        entrada: ler_u64(dados, 24).ok_or(Erro::NaoEElf)?,
        inicio_tabela: ler_u64(dados, 32).ok_or(Erro::NaoEElf)? as usize,
        tamanho_entrada: campo16(54)? as usize,
        quantas: campo16(56)? as usize,
    };
    if cabecalho.tamanho_entrada < 56 {
        return Err(Erro::NaoEElf);
    }
    Ok(cabecalho)
}

/// A entrada `i` da tabela de partes, se for do tipo `tipo`.
fn ler_parte(
    dados: &[u8],
    cabecalho: &Cabecalho,
    i: usize,
    tipo: u32,
) -> Result<Option<Parte>, Erro> {
    let em = i
        .checked_mul(cabecalho.tamanho_entrada)
        .and_then(|d| d.checked_add(cabecalho.inicio_tabela))
        .ok_or(Erro::ParteInvalida)?;
    let parte = (|| {
        if ler_u32(dados, em)? != tipo {
            return Some(None);
        }
        Some(Some(Parte {
            flags: ler_u32(dados, em + 4)?,
            deslocamento: ler_u64(dados, em + 8)?,
            virtual_: ler_u64(dados, em + 16)?,
            tamanho_arquivo: ler_u64(dados, em + 32)?,
            tamanho_memoria: ler_u64(dados, em + 40)?,
        }))
    })();
    parte.ok_or(Erro::ParteInvalida)
}

/// Um número sorteado de 0 a `limite - 1`.
pub fn sortear(limite: u64) -> u64 {
    let mut bytes = [0u8; 8];
    crate::sorteio::encher(&mut bytes);
    u64::from_le_bytes(bytes) % limite
}

/// Carrega o programa `dados` na metade baixa de `tabela` e devolve o
/// ponto de entrada. Um PIE vai para um lugar sorteado. Se der erro no
/// meio, o que já foi mapeado fica na tabela, e quem chamou devolve tudo
/// com `Tabela::liberar_processo`.
pub fn carregar(dados: &[u8], tabela: &mut Tabela) -> Result<u64, Erro> {
    let cabecalho = ler_cabecalho(dados)?;
    let deslize = if cabecalho.pie {
        sortear(PAGINAS_DE_DESLOCAMENTO) * TAMANHO_PAGINA
    } else {
        0
    };
    carregar_em(dados, tabela, &cabecalho, deslize)
}

fn carregar_em(
    dados: &[u8],
    tabela: &mut Tabela,
    cabecalho: &Cabecalho,
    deslize: u64,
) -> Result<u64, Erro> {
    let entrada = cabecalho
        .entrada
        .checked_add(deslize)
        .ok_or(Erro::ParteInvalida)?;
    let limite = if cabecalho.pie {
        INICIO_MAPAS
    } else {
        FIM_USUARIO
    };
    let mut partes = Vec::new();
    let mut alguma_executavel = false;
    for i in 0..cabecalho.quantas {
        let Some(mut parte) = ler_parte(dados, cabecalho, i, PT_LOAD)? else {
            continue;
        };
        parte.virtual_ = parte
            .virtual_
            .checked_add(deslize)
            .ok_or(Erro::ParteInvalida)?;
        if parte.tamanho_memoria == 0 {
            continue;
        }
        let fim_arquivo = parte
            .deslocamento
            .checked_add(parte.tamanho_arquivo)
            .ok_or(Erro::ParteInvalida)?;
        let fim_memoria = parte
            .virtual_
            .checked_add(parte.tamanho_memoria)
            .ok_or(Erro::ParteInvalida)?;
        if parte.tamanho_arquivo > parte.tamanho_memoria
            || fim_arquivo > dados.len() as u64
            || parte.virtual_ < MENOR_ENDERECO
            || fim_memoria > limite
            || parte.deslocamento % TAMANHO_PAGINA != parte.virtual_ % TAMANHO_PAGINA
        {
            return Err(Erro::ParteInvalida);
        }
        let tipo = match (parte.flags & PF_W != 0, parte.flags & PF_X != 0) {
            (true, true) => return Err(Erro::GravavelEExecutavel),
            (true, false) => Tipo::UsuarioDados,
            (false, true) => Tipo::UsuarioCodigo,
            (false, false) => Tipo::UsuarioLeitura,
        };
        if tipo == Tipo::UsuarioCodigo && (parte.virtual_..fim_memoria).contains(&entrada) {
            alguma_executavel = true;
        }
        let primeira = parte.virtual_ & !(TAMANHO_PAGINA - 1);
        for pagina in (primeira..fim_memoria).step_by(TAMANHO_PAGINA as usize) {
            let fisico = fisica::alocar_zerada(1).ok_or(Erro::SemMemoria)?;
            // Pedaço do arquivo que cai nesta página.
            let de = pagina.max(parte.virtual_);
            let ate = (pagina + TAMANHO_PAGINA).min(parte.virtual_ + parte.tamanho_arquivo);
            if de < ate {
                let origem = (parte.deslocamento + (de - parte.virtual_)) as usize;
                let destino = memoria::fisico_para_virtual(fisico) + (de - pagina);
                let n = (ate - de) as usize;
                // SEGURANÇA: a página acabou de ser reservada e fica no mapa
                // direto; `origem..origem + n` está dentro de `dados`
                // (conferido acima).
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        dados[origem..origem + n].as_ptr(),
                        destino as *mut u8,
                        n,
                    )
                };
            }
            if let Err(erro) = tabela.mapear_pagina(pagina, fisico, tipo) {
                fisica::liberar(fisico, 1);
                return Err(match erro {
                    memoria::Erro::JaMapeado => Erro::PartesSobrepostas,
                    memoria::Erro::SemMemoria => Erro::SemMemoria,
                });
            }
        }
        partes.push(parte);
    }
    if !alguma_executavel {
        return Err(Erro::ParteInvalida);
    }
    if cabecalho.pie {
        relocar(dados, tabela, cabecalho, &partes, deslize)?;
    }
    Ok(entrada)
}

/// Onde no arquivo está o endereço `virtual_` (já com o deslocamento).
fn no_arquivo(partes: &[Parte], virtual_: u64) -> Option<usize> {
    partes.iter().find_map(|p| {
        (p.virtual_..p.virtual_ + p.tamanho_arquivo)
            .contains(&virtual_)
            .then(|| (p.deslocamento + (virtual_ - p.virtual_)) as usize)
    })
}

/// Aplica as relocações de um PIE: cada `RELATIVE` recebe o deslocamento
/// mais o valor guardado na relocação.
fn relocar(
    dados: &[u8],
    tabela: &mut Tabela,
    cabecalho: &Cabecalho,
    partes: &[Parte],
    deslize: u64,
) -> Result<(), Erro> {
    let mut dinamico = None;
    for i in 0..cabecalho.quantas {
        if let Some(parte) = ler_parte(dados, cabecalho, i, PT_DYNAMIC)? {
            dinamico = Some(parte);
        }
    }
    // Sem parte dinâmica, não há o que relocar.
    let Some(dinamico) = dinamico else {
        return Ok(());
    };
    let (mut rela, mut tamanho, mut entrada_rela) = (None, 0, 24);
    let inicio = dinamico.deslocamento as usize;
    let fim = inicio
        .checked_add(dinamico.tamanho_arquivo as usize)
        .filter(|f| *f <= dados.len())
        .ok_or(Erro::RelocacaoInvalida)?;
    for em in (inicio..fim).step_by(16) {
        let marca = ler_u64(dados, em).ok_or(Erro::RelocacaoInvalida)?;
        let valor = ler_u64(dados, em + 8).ok_or(Erro::RelocacaoInvalida)?;
        match marca {
            DT_NULL => break,
            DT_RELA => rela = Some(valor),
            DT_RELASZ => tamanho = valor as usize,
            DT_RELAENT => entrada_rela = valor as usize,
            DT_REL | DT_RELR => return Err(Erro::RelocacaoInvalida),
            _ => {}
        }
    }
    let Some(rela) = rela else {
        return Ok(());
    };
    if entrada_rela != 24 {
        return Err(Erro::RelocacaoInvalida);
    }
    let comeco = no_arquivo(partes, rela + deslize).ok_or(Erro::RelocacaoInvalida)?;
    for em in (comeco..comeco + tamanho).step_by(24) {
        let alvo = ler_u64(dados, em).ok_or(Erro::RelocacaoInvalida)?;
        let info = ler_u64(dados, em + 8).ok_or(Erro::RelocacaoInvalida)?;
        let somar = ler_u64(dados, em + 16).ok_or(Erro::RelocacaoInvalida)?;
        match info as u32 {
            0 => continue,
            R_RELATIVE => {}
            _ => return Err(Erro::RelocacaoInvalida),
        }
        let alvo = alvo.checked_add(deslize).ok_or(Erro::RelocacaoInvalida)?;
        // As relocações caem alinhadas a 8 bytes, numa página só.
        if alvo % 8 != 0 {
            return Err(Erro::RelocacaoInvalida);
        }
        let (fisico, _) = tabela
            .traduzir_usuario(alvo)
            .ok_or(Erro::RelocacaoInvalida)?;
        let valor = deslize.wrapping_add(somar);
        // SEGURANÇA: a página é deste processo, acabou de ser mapeada por
        // `carregar_em` e o programa ainda não roda; o mapa direto a mostra.
        unsafe { (memoria::fisico_para_virtual(fisico) as *mut u64).write_unaligned(valor) };
    }
    Ok(())
}
