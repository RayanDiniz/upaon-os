//! Leitor das tabelas ACPI.
//!
//! PCs (e alguns servidores ARM) descrevem o hardware em tabelas ACPI que
//! o firmware deixa na memória. Por enquanto o Upaon lê só o necessário:
//!
//! - MADT ("APIC"): processadores, APIC local e I/O APICs;
//! - FADT ("FACP"): registros de energia, desligar e reiniciar;
//! - DSDT: só o objeto `\_S5_`, que diz o valor para desligar.
//!
//! O resto do DSDT é código AML, que precisa de um interpretador próprio
//! (etapa futura). Especificação: <https://uefi.org/specifications>

use core::ptr;

use crate::texto::Rotulo;

/// Quantos I/O APICs o núcleo guarda.
pub const MAX_IOAPICS: usize = 8;

#[derive(Clone, Copy, Default)]
pub struct IoApic {
    pub endereco: u64,
    /// Primeira interrupção global (GSI) que este I/O APIC atende.
    pub base_gsi: u32,
}

/// Como desligar e reiniciar pelo ACPI.
#[derive(Clone, Copy, Default)]
pub struct Energia {
    /// Porta do registro de controle PM1a (e PM1b, se houver).
    pub pm1a_controle: u16,
    pub pm1b_controle: u16,
    /// Valores SLP_TYP do estado S5 (desligado) para PM1a e PM1b.
    pub s5: Option<(u16, u16)>,
    /// Porta e valor do registro de reinício.
    pub reinicio: Option<(u16, u8)>,
    /// Porta e valor para pedir ao firmware que entre no modo ACPI.
    pub smi_comando: u16,
    pub acpi_ligar: u8,
    /// Porta do registro de eventos PM1a e o tamanho do bloco: a primeira
    /// metade é a dos avisos, a segunda a das habilitações (Etapa 12: o
    /// botão de energia).
    pub pm1a_evento: u16,
    pub pm1_evento_tamanho: u8,
    /// O botão de energia é o fixo do ACPI (não um método do AML).
    pub botao_fixo: bool,
}

pub struct Tabelas {
    /// Fabricante (OEM) que aparece nas tabelas.
    pub fabricante: Rotulo,
    pub apic_local: u64,
    pub ioapics: [IoApic; MAX_IOAPICS],
    pub quantos_ioapics: usize,
    pub processadores: usize,
    /// O id do APIC local de cada processador ligado (até
    /// `MAX_PROCESSADORES`), para acordar os outros (Etapa 11).
    pub ids_apic: [u8; MAX_PROCESSADORES],
    pub quantos_ids: usize,
    pub energia: Energia,
}

/// Quantos processadores o Upaon liga, no máximo.
pub const MAX_PROCESSADORES: usize = 16;

/// Pedaço da memória com leitura por posição, sempre conferindo o limite.
#[derive(Clone, Copy)]
struct Bytes {
    inicio: *const u8,
    tamanho: usize,
}

impl Bytes {
    fn u8(&self, i: usize) -> Option<u8> {
        // SEGURANÇA: `i` está dentro do pedaço, que quem criou garante legível.
        (i < self.tamanho).then(|| unsafe { ptr::read_unaligned(self.inicio.add(i)) })
    }
    fn u16(&self, i: usize) -> Option<u16> {
        Some(u16::from_le_bytes([self.u8(i)?, self.u8(i + 1)?]))
    }
    fn u32(&self, i: usize) -> Option<u32> {
        Some(self.u16(i)? as u32 | (self.u16(i + 2)? as u32) << 16)
    }
    fn u64(&self, i: usize) -> Option<u64> {
        Some(self.u32(i)? as u64 | (self.u32(i + 4)? as u64) << 32)
    }
    fn fatia(&self, i: usize, n: usize) -> Option<&[u8]> {
        // SEGURANÇA: o intervalo está dentro do pedaço.
        (i + n <= self.tamanho)
            .then(|| unsafe { core::slice::from_raw_parts(self.inicio.add(i), n) })
    }
    fn soma_ok(&self) -> bool {
        self.fatia(0, self.tamanho)
            .is_some_and(|b| b.iter().fold(0u8, |s, &x| s.wrapping_add(x)) == 0)
    }
}

/// Abre uma tabela (cabeçalho de 36 bytes) no endereço físico `fisico`.
fn tabela(
    fisico: u64,
    para_virtual: &impl Fn(u64) -> *const u8,
) -> Option<(&'static [u8; 4], Bytes)> {
    if fisico == 0 {
        return None;
    }
    let inicio = para_virtual(fisico);
    let cabecalho = Bytes {
        inicio,
        tamanho: 36,
    };
    let tamanho = cabecalho.u32(4)? as usize;
    if tamanho < 36 {
        return None;
    }
    let bytes = Bytes { inicio, tamanho };
    if !bytes.soma_ok() {
        return None;
    }
    // SEGURANÇA: os 4 primeiros bytes são a assinatura da tabela.
    let assinatura = unsafe { &*(inicio as *const [u8; 4]) };
    Some((assinatura, bytes))
}

/// Lê as tabelas a partir do RSDP.
///
/// # Segurança
/// `rsdp` aponta para o RSDP do firmware, e `para_virtual` converte
/// endereços físicos das tabelas em ponteiros legíveis.
pub unsafe fn ler(
    rsdp: *const u8,
    para_virtual: impl Fn(u64) -> *const u8,
) -> Result<Tabelas, &'static str> {
    let rsdp_curto = Bytes {
        inicio: rsdp,
        tamanho: 20,
    };
    if rsdp_curto.fatia(0, 8) != Some(b"RSD PTR ") || !rsdp_curto.soma_ok() {
        return Err("o RSDP do ACPI não é válido");
    }
    let revisao = rsdp_curto.u8(15).unwrap_or(0);
    let fabricante = rsdp_curto
        .fatia(9, 6)
        .and_then(|b| core::str::from_utf8(b).ok())
        .unwrap_or("")
        .trim_end();

    // XSDT (endereços de 64 bits) a partir da revisão 2; senão RSDT (32 bits).
    let (raiz, largura) = if revisao >= 2 {
        let rsdp_longo = Bytes {
            inicio: rsdp,
            tamanho: 36,
        };
        (rsdp_longo.u64(24).ok_or("RSDP curto")?, 8)
    } else {
        (rsdp_curto.u32(16).ok_or("RSDP curto")? as u64, 4)
    };
    let (_, raiz) = tabela(raiz, &para_virtual).ok_or("a tabela raiz do ACPI não é válida")?;

    let mut tabelas = Tabelas {
        fabricante: Rotulo::de(fabricante),
        apic_local: 0,
        ioapics: [IoApic::default(); MAX_IOAPICS],
        quantos_ioapics: 0,
        processadores: 0,
        ids_apic: [0; MAX_PROCESSADORES],
        quantos_ids: 0,
        energia: Energia::default(),
    };
    let mut achou_madt = false;
    for posicao in (36..raiz.tamanho).step_by(largura) {
        let endereco = if largura == 8 {
            raiz.u64(posicao)
        } else {
            raiz.u32(posicao).map(u64::from)
        };
        let Some((assinatura, t)) = endereco.and_then(|e| tabela(e, &para_virtual)) else {
            continue;
        };
        match assinatura {
            b"APIC" => {
                ler_madt(t, &mut tabelas);
                achou_madt = true;
            }
            b"FACP" => tabelas.energia = ler_fadt(t, &para_virtual),
            _ => {}
        }
    }
    if !achou_madt {
        return Err("o ACPI não tem a tabela MADT (processadores e APIC)");
    }
    Ok(tabelas)
}

fn ler_madt(t: Bytes, tabelas: &mut Tabelas) {
    tabelas.apic_local = t.u32(36).unwrap_or(0) as u64;
    let mut posicao = 44;
    while let (Some(tipo), Some(tamanho)) = (t.u8(posicao), t.u8(posicao + 1)) {
        if tamanho < 2 {
            break;
        }
        match tipo {
            // APIC local de um processador: bit 0 = ligado, bit 1 = pode ligar.
            0 if t.u32(posicao + 4).unwrap_or(0) & 0b11 != 0 => {
                tabelas.processadores += 1;
                // Só os já ligados (bit 0); os que "podem ligar" ficam de fora.
                if t.u32(posicao + 4).unwrap_or(0) & 1 != 0
                    && tabelas.quantos_ids < MAX_PROCESSADORES
                {
                    tabelas.ids_apic[tabelas.quantos_ids] = t.u8(posicao + 3).unwrap_or(0);
                    tabelas.quantos_ids += 1;
                }
            }
            1 if tabelas.quantos_ioapics < MAX_IOAPICS => {
                tabelas.ioapics[tabelas.quantos_ioapics] = IoApic {
                    endereco: t.u32(posicao + 4).unwrap_or(0) as u64,
                    base_gsi: t.u32(posicao + 8).unwrap_or(0),
                };
                tabelas.quantos_ioapics += 1;
            }
            // Endereço de 64 bits do APIC local, no lugar do de 32.
            5 => tabelas.apic_local = t.u64(posicao + 4).unwrap_or(tabelas.apic_local),
            _ => {}
        }
        posicao += tamanho as usize;
    }
}

/// Endereço de E/S de um registro genérico (GAS) do FADT, se for porta.
fn porta_gas(t: &Bytes, posicao: usize) -> Option<u16> {
    let espaco = t.u8(posicao)?;
    let endereco = t.u64(posicao + 4)?;
    (espaco == 1 && endereco != 0 && endereco <= 0xFFFF).then_some(endereco as u16)
}

fn ler_fadt(t: Bytes, para_virtual: &impl Fn(u64) -> *const u8) -> Energia {
    const REINICIO_SUPORTADO: u32 = 1 << 10;
    const BOTAO_POR_METODO: u32 = 1 << 4;
    let porta = |i| {
        t.u32(i)
            .filter(|&p| p != 0 && p <= 0xFFFF)
            .map(|p| p as u16)
    };
    let pm1a = porta(64).or_else(|| porta_gas(&t, 172)).unwrap_or(0);
    let pm1b = porta(68).or_else(|| porta_gas(&t, 184)).unwrap_or(0);
    let bandeiras = t.u32(112).unwrap_or(0);
    let reinicio = if bandeiras & REINICIO_SUPORTADO != 0 {
        porta_gas(&t, 116).zip(t.u8(128))
    } else {
        None
    };
    let dsdt = t
        .u64(140)
        .filter(|&e| e != 0)
        .or_else(|| t.u32(40).map(u64::from))
        .unwrap_or(0);
    let s5 = tabela(dsdt, para_virtual)
        .filter(|(assinatura, _)| *assinatura == b"DSDT")
        .and_then(|(_, dsdt)| achar_s5(&dsdt));
    Energia {
        pm1a_controle: pm1a,
        pm1b_controle: pm1b,
        s5,
        reinicio,
        smi_comando: porta(48).unwrap_or(0),
        acpi_ligar: t.u8(52).unwrap_or(0),
        pm1a_evento: porta(56).or_else(|| porta_gas(&t, 148)).unwrap_or(0),
        pm1_evento_tamanho: t.u8(88).unwrap_or(0),
        botao_fixo: bandeiras & BOTAO_POR_METODO == 0,
    }
}

/// Procura `Name(\_S5_, Package() { tipo_a, tipo_b, ... })` no DSDT e
/// devolve os dois primeiros valores. É um atalho conhecido para não
/// precisar interpretar o AML inteiro.
fn achar_s5(dsdt: &Bytes) -> Option<(u16, u16)> {
    const NOME: u8 = 0x08;
    const PACOTE: u8 = 0x12;
    const BYTE: u8 = 0x0A;
    let corpo = dsdt.fatia(36, dsdt.tamanho - 36)?;
    let posicao = corpo.windows(4).position(|j| j == b"_S5_")?;
    let antes = |n: usize| posicao.checked_sub(n).and_then(|i| corpo.get(i).copied());
    let e_nome = antes(1) == Some(NOME) || (antes(1) == Some(b'\\') && antes(2) == Some(NOME));
    if !e_nome {
        return None;
    }
    let mut i = posicao + 4;
    if *corpo.get(i)? != PACOTE {
        return None;
    }
    i += 1;
    // Tamanho do pacote: os bits 7-6 do primeiro byte dizem quantos bytes vêm a mais.
    i += ((*corpo.get(i)? >> 6) as usize) + 1;
    i += 1; // número de elementos
    let mut valor = || -> Option<u16> {
        if *corpo.get(i)? == BYTE {
            i += 1;
        }
        let v = *corpo.get(i)? as u16;
        i += 1;
        Some(v)
    };
    let a = valor()?;
    let b = valor()?;
    Some((a, b))
}
