//! Carrega o núcleo (um ELF PIE) num endereço sorteado (KASLR): copia as
//! partes para páginas físicas seguidas e aplica as relocações `RELATIVE`.

use alloc::string::String;
use alloc::vec::Vec;

use crate::arena::{self, MEMORIA_NUCLEO, PAGINA};
use crate::paginas::DOIS_MIB;

#[cfg(target_arch = "aarch64")]
const MAQUINA: u16 = 183;
#[cfg(target_arch = "x86_64")]
const MAQUINA: u16 = 62;
#[cfg(target_arch = "aarch64")]
const R_RELATIVE: u32 = 1027;
#[cfg(target_arch = "x86_64")]
const R_RELATIVE: u32 = 8;

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;

/// Até onde o núcleo pode ser deslocado: 1 GiB acima do endereço em que
/// foi ligado (o x86_64 exige o núcleo nos 2 GiB do topo).
const MAIOR_DESLOCAMENTO: u64 = 1 << 30;

pub struct Nucleo {
    /// Onde a imagem ficou na memória física.
    pub fisico: u64,
    /// Onde a imagem fica no espaço do núcleo (já com o deslocamento).
    pub virtual_: u64,
    pub tamanho: u64,
    pub entrada: u64,
}

fn u16_em(d: &[u8], em: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(em..em + 2)?.try_into().ok()?))
}
fn u32_em(d: &[u8], em: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(em..em + 4)?.try_into().ok()?))
}
fn u64_em(d: &[u8], em: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(em..em + 8)?.try_into().ok()?))
}

struct Parte {
    tipo: u32,
    deslocamento: u64,
    virtual_: u64,
    no_arquivo: u64,
    na_memoria: u64,
}

fn partes(d: &[u8]) -> Option<Vec<Parte>> {
    let inicio = u64_em(d, 32)? as usize;
    let tamanho = u16_em(d, 54)? as usize;
    let quantas = u16_em(d, 56)? as usize;
    (0..quantas)
        .map(|i| {
            let em = inicio + i * tamanho;
            Some(Parte {
                tipo: u32_em(d, em)?,
                deslocamento: u64_em(d, em + 8)?,
                virtual_: u64_em(d, em + 16)?,
                no_arquivo: u64_em(d, em + 32)?,
                na_memoria: u64_em(d, em + 40)?,
            })
        })
        .collect()
}

/// Carrega o núcleo com o deslocamento `sorteio % MAIOR_DESLOCAMENTO`
/// (arredondado para 2 MiB).
pub fn carregar(d: &[u8], sorteio: u64, passo: &dyn Fn(&str)) -> Result<Nucleo, String> {
    let erro = |o: &str| String::from(o);
    if d.len() < 64 || d[..4] != *b"\x7fELF" || d[4] != 2 || d[5] != 1 {
        return Err(erro("o núcleo não é um ELF de 64 bits"));
    }
    if u16_em(d, 18) != Some(MAQUINA) {
        return Err(erro("o núcleo é de outra arquitetura"));
    }
    let pie = u16_em(d, 16) == Some(3);
    let partes = partes(d).ok_or_else(|| erro("o núcleo tem a tabela de partes estragada"))?;
    let carregaveis: Vec<&Parte> = partes.iter().filter(|p| p.tipo == PT_LOAD).collect();
    let base = carregaveis
        .iter()
        .map(|p| p.virtual_)
        .min()
        .ok_or_else(|| erro("o núcleo não tem partes"))?
        & !(PAGINA - 1);
    let fim = carregaveis
        .iter()
        .map(|p| p.virtual_ + p.na_memoria)
        .max()
        .unwrap_or(base);
    let tamanho = (fim - base).next_multiple_of(PAGINA);
    let deslize = if pie {
        (sorteio % (MAIOR_DESLOCAMENTO / DOIS_MIB)) * DOIS_MIB
    } else {
        0
    };
    // Páginas seguidas, alinhadas a 2 MiB (sobra um pouco no começo).
    let folga = DOIS_MIB / PAGINA;
    passo(&alloc::format!(
        "reservando {} KiB para o núcleo",
        (tamanho / PAGINA + folga) * 4
    ));
    let reservado = arena::reservar_paginas((tamanho / PAGINA + folga) as usize, MEMORIA_NUCLEO)
        .map_err(|e| alloc::format!("sem memória para o núcleo: {e:?}"))?;
    let fisico = reservado.next_multiple_of(DOIS_MIB);
    passo(&alloc::format!(
        "páginas em {reservado:#x}; copiando as partes"
    ));
    for p in &carregaveis {
        let origem = d
            .get(p.deslocamento as usize..(p.deslocamento + p.no_arquivo) as usize)
            .ok_or_else(|| erro("uma parte do núcleo passa do fim do arquivo"))?;
        let destino = fisico + (p.virtual_ - base);
        // SEGURANÇA: as páginas foram reservadas para a imagem inteira, já
        // zeradas (o que sobra de `na_memoria` é o .bss).
        unsafe {
            core::ptr::copy_nonoverlapping(origem.as_ptr(), destino as *mut u8, origem.len())
        };
    }
    if pie {
        passo("aplicando as relocações");
        relocar(d, &partes, base, fisico, tamanho, deslize)?;
    }
    let entrada = u64_em(d, 24).unwrap_or(0) + deslize;
    Ok(Nucleo {
        fisico,
        virtual_: base + deslize,
        tamanho,
        entrada,
    })
}

fn relocar(
    d: &[u8],
    partes: &[Parte],
    base: u64,
    fisico: u64,
    tamanho: u64,
    deslize: u64,
) -> Result<(), String> {
    let Some(dinamico) = partes.iter().find(|p| p.tipo == PT_DYNAMIC) else {
        return Ok(());
    };
    let no_arquivo = |virtual_: u64| {
        partes.iter().find_map(|p| {
            (p.tipo == PT_LOAD && (p.virtual_..p.virtual_ + p.no_arquivo).contains(&virtual_))
                .then(|| (p.deslocamento + virtual_ - p.virtual_) as usize)
        })
    };
    let (mut rela, mut tamanho_rela) = (None, 0usize);
    let inicio = dinamico.deslocamento as usize;
    for em in (inicio..inicio + dinamico.no_arquivo as usize).step_by(16) {
        match (u64_em(d, em), u64_em(d, em + 8)) {
            (Some(0), _) | (None, _) => break,
            (Some(7), Some(v)) => rela = Some(v),
            (Some(8), Some(v)) => tamanho_rela = v as usize,
            (Some(36), _) => return Err("o núcleo usa relocações RELR, que o Upaon não lê".into()),
            _ => {}
        }
    }
    let Some(rela) = rela else {
        return Ok(());
    };
    let comeco = no_arquivo(rela).ok_or("as relocações do núcleo estão fora do arquivo")?;
    for em in (comeco..comeco + tamanho_rela).step_by(24) {
        let alvo = u64_em(d, em).ok_or("relocação cortada")?;
        let info = u64_em(d, em + 8).ok_or("relocação cortada")?;
        let somar = u64_em(d, em + 16).ok_or("relocação cortada")?;
        match info as u32 {
            0 => continue,
            R_RELATIVE => {}
            outro => return Err(alloc::format!("o núcleo tem uma relocação do tipo {outro}")),
        }
        if alvo < base || alvo + 8 > base + tamanho {
            return Err("uma relocação do núcleo cai fora da imagem".into());
        }
        // SEGURANÇA: o alvo está dentro da imagem copiada acima. A conta é
        // `fisico + (alvo - base)`: somar o endereço virtual do núcleo (perto
        // do topo) ao físico estoura quando o físico passa de 2 GiB, como no
        // VirtualBox com 4 GiB de memória.
        unsafe {
            ((fisico + (alvo - base)) as *mut u64).write_unaligned(somar.wrapping_add(deslize))
        };
    }
    Ok(())
}
