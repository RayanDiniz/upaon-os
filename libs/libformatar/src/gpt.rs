//! A tabela de partições GPT: o MBR de proteção (setor 0), o cabeçalho
//! (setor 1) e as 128 entradas (setores 2 a 33), mais a cópia das
//! entradas e do cabeçalho no fim do disco.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::{Destino, SETOR, crc32, u32_em, u64_em};

/// Partição de sistema EFI (a de boot, em FAT).
pub const TIPO_EFI: [u8; 16] = guid("C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
/// Dados de um sistema de arquivos (o mesmo tipo que o Linux usa para o
/// `ext2`).
pub const TIPO_DADOS: [u8; 16] = guid("0FC63DAF-8483-4772-8E79-3D69D8477DE4");

const ENTRADAS: usize = 128;
const TAMANHO_ENTRADA: usize = 128;
/// Setores das entradas (128 × 128 bytes).
const SETORES_ENTRADAS: u64 = (ENTRADAS * TAMANHO_ENTRADA / SETOR) as u64;
/// As partições começam alinhadas a 1 MiB.
pub const ALINHAMENTO: u64 = 2048;

/// Um GUID escrito como texto, na ordem de bytes da GPT (os três primeiros
/// campos ao contrário).
pub const fn guid(texto: &str) -> [u8; 16] {
    let t = texto.as_bytes();
    let mut digitos = [0u8; 32];
    let mut n = 0;
    let mut i = 0;
    while i < t.len() {
        let c = t[i];
        let valor = match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        };
        if let Some(v) = valor {
            digitos[n] = v;
            n += 1;
        }
        i += 1;
    }
    let mut bytes = [0u8; 16];
    let mut k = 0;
    while k < 16 {
        bytes[k] = digitos[2 * k] << 4 | digitos[2 * k + 1];
        k += 1;
    }
    // Campos de 4, 2 e 2 bytes em little-endian.
    [
        bytes[3], bytes[2], bytes[1], bytes[0], bytes[5], bytes[4], bytes[7], bytes[6], bytes[8],
        bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
    ]
}

/// Um GUID novo (versão 4) a partir de 16 bytes sorteados.
pub fn guid_sorteado(mut bytes: [u8; 16]) -> [u8; 16] {
    bytes[7] = (bytes[7] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    bytes
}

pub struct Particao<'a> {
    pub tipo: [u8; 16],
    pub guid: [u8; 16],
    pub nome: &'a str,
    /// Primeiro setor.
    pub inicio: u64,
    pub setores: u64,
}

/// O primeiro e o último setor que as partições podem usar.
pub fn area_util(total: u64) -> (u64, u64) {
    (2 + SETORES_ENTRADAS, total - 2 - SETORES_ENTRADAS)
}

/// Grava a tabela num disco de `total` setores.
pub fn gravar(
    destino: &mut dyn Destino,
    total: u64,
    disco: [u8; 16],
    particoes: &[Particao],
) -> Result<(), String> {
    let (primeiro, ultimo) = area_util(total);
    if total < 2 * (2 + SETORES_ENTRADAS) + 1 || particoes.len() > ENTRADAS {
        return Err(String::from(
            "disco pequeno demais para a tabela de partições",
        ));
    }
    let mut entradas = vec![0u8; ENTRADAS * TAMANHO_ENTRADA];
    for (p, e) in particoes.iter().zip(entradas.chunks_mut(TAMANHO_ENTRADA)) {
        if p.setores == 0 || p.inicio < primeiro || p.inicio + p.setores - 1 > ultimo {
            return Err(alloc::format!("a partição {} não cabe no disco", p.nome));
        }
        e[..16].copy_from_slice(&p.tipo);
        e[16..32].copy_from_slice(&p.guid);
        u64_em(e, 32, p.inicio);
        u64_em(e, 40, p.inicio + p.setores - 1);
        for (i, c) in p.nome.encode_utf16().take(36).enumerate() {
            e[56 + 2 * i..58 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
    }
    let crc_entradas = crc32(&entradas);
    let cabecalho = |este: u64, outro: u64, lba_entradas: u64| {
        let mut c = vec![0u8; SETOR];
        c[..8].copy_from_slice(b"EFI PART");
        u32_em(&mut c, 8, 0x0001_0000);
        u32_em(&mut c, 12, 92);
        u64_em(&mut c, 24, este);
        u64_em(&mut c, 32, outro);
        u64_em(&mut c, 40, primeiro);
        u64_em(&mut c, 48, ultimo);
        c[56..72].copy_from_slice(&disco);
        u64_em(&mut c, 72, lba_entradas);
        u32_em(&mut c, 80, ENTRADAS as u32);
        u32_em(&mut c, 84, TAMANHO_ENTRADA as u32);
        u32_em(&mut c, 88, crc_entradas);
        let crc = crc32(&c[..92]);
        u32_em(&mut c, 16, crc);
        c
    };

    // MBR de proteção: uma partição do tipo 0xEE cobrindo o disco.
    let mut inicio: Vec<u8> = vec![0u8; SETOR];
    inicio[446 + 1..446 + 4].copy_from_slice(&[0x00, 0x02, 0x00]);
    inicio[446 + 4] = 0xEE;
    inicio[446 + 5..446 + 8].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
    u32_em(&mut inicio, 446 + 8, 1);
    u32_em(&mut inicio, 446 + 12, (total - 1).min(0xFFFF_FFFF) as u32);
    inicio[510] = 0x55;
    inicio[511] = 0xAA;
    inicio.extend_from_slice(&cabecalho(1, total - 1, 2));
    inicio.extend_from_slice(&entradas);
    destino.escrever(0, &inicio)?;

    let mut fim = entradas;
    fim.extend_from_slice(&cabecalho(total - 1, 1, total - 1 - SETORES_ENTRADAS));
    destino.escrever((total - 1 - SETORES_ENTRADAS) * SETOR as u64, &fim)
}

/// Como o instalador divide o disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plano {
    /// (primeiro setor, setores) de cada partição.
    pub boot: (u64, u64),
    pub pacotes: (u64, u64),
    pub dados: (u64, u64),
}

pub const MIB_BOOT: u64 = 256;
pub const MIB_PACOTES: u64 = 128;
/// Menor disco aceito.
pub const MIB_MINIMO: u64 = 1024;

/// A partição de boot (256 MiB), a do repositório de pacotes (128 MiB) e a
/// de dados com o resto, nessa ordem, alinhadas a 1 MiB.
pub fn planejar(total: u64) -> Result<Plano, String> {
    if total < MIB_MINIMO * 2048 {
        return Err(alloc::format!(
            "o disco tem {} MiB; o Upaon precisa de pelo menos {MIB_MINIMO} MiB",
            total / 2048
        ));
    }
    let (_, ultimo) = area_util(total);
    let boot = (ALINHAMENTO, MIB_BOOT * 2048);
    let pacotes = (boot.0 + boot.1, MIB_PACOTES * 2048);
    let inicio_dados = pacotes.0 + pacotes.1;
    let fim_dados = (ultimo + 1) / ALINHAMENTO * ALINHAMENTO;
    Ok(Plano {
        boot,
        pacotes,
        dados: (inicio_dados, fim_dados - inicio_dados),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn guid_na_ordem_da_gpt() {
        assert_eq!(
            TIPO_EFI,
            [
                0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E,
                0xC9, 0x3B
            ]
        );
    }

    #[test]
    fn tabela_confere() {
        let total = 4 * 1024 * 2048u64;
        let plano = planejar(total).unwrap();
        let mut disco = vec![0u8; total as usize * SETOR];
        let particoes = [
            Particao {
                tipo: TIPO_EFI,
                guid: guid_sorteado([1; 16]),
                nome: "Upaon EFI",
                inicio: plano.boot.0,
                setores: plano.boot.1,
            },
            Particao {
                tipo: TIPO_DADOS,
                guid: guid_sorteado([2; 16]),
                nome: "upaon-dados",
                inicio: plano.dados.0,
                setores: plano.dados.1,
            },
        ];
        gravar(&mut disco, total, guid_sorteado([3; 16]), &particoes).unwrap();
        // Os dois cabeçalhos com a soma certa.
        for lba in [1, total - 1] {
            let c = &disco[lba as usize * SETOR..][..SETOR];
            assert_eq!(&c[..8], b"EFI PART");
            let mut sem = c[..92].to_vec();
            sem[16..20].fill(0);
            assert_eq!(
                crc32(&sem),
                u32::from_le_bytes(c[16..20].try_into().unwrap())
            );
        }
        assert_eq!(&disco[510..512], &[0x55, 0xAA]);
        assert_eq!(plano.dados.0 % ALINHAMENTO, 0);
        assert!(plano.dados.0 + plano.dados.1 <= area_util(total).1 + 1);
        assert!(planejar(512 * 2048).is_err());
    }
}
