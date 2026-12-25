//! Carregador de programas no formato ELF64.
//!
//! Por enquanto só aceita programas ligados num endereço fixo (tipo
//! `EXEC`, sem realocações), da arquitetura do núcleo, com as partes
//! carregáveis inteiras na metade baixa. Cada parte vai para páginas novas,
//! copiadas do arquivo, com a permissão que o ELF pede: ler, ler e
//! executar, ou ler e escrever. Nada fica gravável e executável ao mesmo
//! tempo.

use upaon_abi::memoria::{FIM_USUARIO, MENOR_ENDERECO};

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
}

impl core::fmt::Display for Erro {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Erro::NaoEElf => "não é um programa ELF de 64 bits",
            Erro::OutraArquitetura => "é de outra arquitetura",
            Erro::NaoExecutavel => "não é um executável de endereço fixo",
            Erro::ParteInvalida => "tem uma parte fora do arquivo ou da memória do programa",
            Erro::GravavelEExecutavel => "pede uma parte gravável e executável ao mesmo tempo",
            Erro::PartesSobrepostas => "tem partes na mesma página",
            Erro::SemMemoria => "faltou memória",
        })
    }
}

#[cfg(target_arch = "aarch64")]
const MAQUINA: u16 = 183; // EM_AARCH64
#[cfg(target_arch = "x86_64")]
const MAQUINA: u16 = 62; // EM_X86_64

const ET_EXEC: u16 = 2;
const PT_LOAD: u32 = 1;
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
    if campo16(16)? != ET_EXEC {
        return Err(Erro::NaoExecutavel);
    }
    let cabecalho = Cabecalho {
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

/// A entrada `i` da tabela de partes, se for carregável (PT_LOAD).
fn ler_parte(dados: &[u8], cabecalho: &Cabecalho, i: usize) -> Result<Option<Parte>, Erro> {
    let em = i
        .checked_mul(cabecalho.tamanho_entrada)
        .and_then(|d| d.checked_add(cabecalho.inicio_tabela))
        .ok_or(Erro::ParteInvalida)?;
    let parte = (|| {
        if ler_u32(dados, em)? != PT_LOAD {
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

/// Carrega o programa `dados` na metade baixa de `tabela` e devolve o
/// ponto de entrada. Se der erro no meio, o que já foi mapeado fica na
/// tabela, e quem chamou devolve tudo com `Tabela::liberar_processo`.
pub fn carregar(dados: &[u8], tabela: &mut Tabela) -> Result<u64, Erro> {
    let cabecalho = ler_cabecalho(dados)?;
    let entrada = cabecalho.entrada;
    let mut alguma_executavel = false;
    for i in 0..cabecalho.quantas {
        let Some(parte) = ler_parte(dados, &cabecalho, i)? else {
            continue;
        };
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
            || fim_memoria > FIM_USUARIO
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
    }
    if !alguma_executavel {
        return Err(Erro::ParteInvalida);
    }
    Ok(entrada)
}
