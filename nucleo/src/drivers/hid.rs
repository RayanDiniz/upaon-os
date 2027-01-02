//! Teclados, mouses e telas de toque USB (HID), Etapa 11.
//!
//! O xHCI entrega os relatórios dos dispositivos; aqui eles viram os
//! eventos do `evdev` que o resto do sistema já entende:
//!
//! - **teclado no protocolo de boot**: 8 bytes (modificadores, reservado e
//!   até 6 teclas apertadas); comparando com o relatório anterior, sai cada
//!   tecla apertada e solta;
//! - **mouse no protocolo de boot**: botões e quanto andou em x e y, como o
//!   PS/2;
//! - **tela de toque e tablet** (o tablet USB do QEMU e do VirtualBox, e os
//!   monitores touchscreen): o descritor de relatório diz onde ficam x, y e
//!   o botão ou o toque em cada relatório, e o valor vira `ABSOLUTO`, de 0 a
//!   `evento::MAXIMO_ABSOLUTO`;
//! - **caneta** (Etapa 14): a mesa digitalizadora que o QEMU imita
//!   (`usb-wacom-tablet`, a PenPartner da Wacom), no modo dela: a posição,
//!   a pressão da ponta e o botão do lado. A caneta do PineTab 2 vem com os
//!   drivers dele.

use alloc::vec::Vec;

use upaon_abi::{EventoBruto, evento};

fn chegou(tipo: u16, codigo: u16, valor: i32) {
    crate::eventos::chegou(EventoBruto {
        tipo,
        codigo,
        valor,
    });
}

/// Do código de uso do HID (página de teclado) para o código do `evdev`,
/// do 0 ao 0x63 (a mesma tabela do Linux).
const TECLAS: [u8; 100] = [
    0, 0, 0, 0, 30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, // 0x00
    50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44, 2, 3, // 0x10
    4, 5, 6, 7, 8, 9, 10, 11, 28, 1, 14, 15, 57, 12, 13, 26, // 0x20
    27, 43, 43, 39, 40, 41, 51, 52, 53, 58, 59, 60, 61, 62, 63, 64, // 0x30
    65, 66, 67, 68, 87, 88, 99, 70, 119, 110, 102, 104, 111, 107, 109, 106, // 0x40
    105, 108, 103, 69, 98, 55, 74, 78, 96, 79, 80, 81, 75, 76, 77, 71, // 0x50
    72, 73, 82, 83, // 0x60
];

/// Os modificadores, bit a bit: Ctrl, Shift, Alt e a tecla do sistema da
/// esquerda, e os mesmos da direita.
const MODIFICADORES: [u16; 8] = [29, 42, 56, 125, 97, 54, 100, 126];

/// O que o driver sabe de cada dispositivo HID.
pub enum Tipo {
    Teclado {
        anterior: [u8; 8],
    },
    Mouse {
        botao: bool,
    },
    Toque {
        formato: Formato,
        apertado: bool,
    },
    Caneta {
        apertado: bool,
        lateral: bool,
        /// O último relatório: a mesa repete o mesmo a cada leitura.
        ultimo: [u8; 7],
    },
}

impl Tipo {
    pub fn teclado() -> Self {
        Tipo::Teclado { anterior: [0; 8] }
    }

    pub fn mouse() -> Self {
        Tipo::Mouse { botao: false }
    }

    pub fn caneta() -> Self {
        Tipo::Caneta {
            apertado: false,
            lateral: false,
            ultimo: [0; 7],
        }
    }

    pub fn toque(formato: Formato) -> Self {
        Tipo::Toque {
            formato,
            apertado: false,
        }
    }

    pub fn nome(&self) -> &'static str {
        match self {
            Tipo::Teclado { .. } => "teclado USB",
            Tipo::Mouse { .. } => "mouse USB",
            Tipo::Toque { .. } => "tela de toque ou tablet USB",
            Tipo::Caneta { .. } => "caneta USB (mesa digitalizadora)",
        }
    }

    /// Um relatório chegou do dispositivo.
    pub fn relatorio(&mut self, dados: &[u8]) {
        match self {
            Tipo::Teclado { anterior } => teclado(anterior, dados),
            Tipo::Mouse { botao } => mouse(botao, dados),
            Tipo::Toque { formato, apertado } => toque(formato, apertado, dados),
            Tipo::Caneta {
                apertado,
                lateral,
                ultimo,
            } => {
                if dados.len() >= 7 && dados[..7] != ultimo[..] {
                    ultimo.copy_from_slice(&dados[..7]);
                    caneta(apertado, lateral, dados);
                }
            }
        }
    }
}

fn teclado(anterior: &mut [u8; 8], dados: &[u8]) {
    if dados.len() < 8 {
        return;
    }
    let mut atual = [0u8; 8];
    atual.copy_from_slice(&dados[..8]);
    // Todas as teclas em 1: o teclado avisa que há teclas demais apertadas.
    if atual[2..].iter().all(|&t| t == 1) {
        return;
    }
    let mut mudou = false;
    for (bit, &codigo) in MODIFICADORES.iter().enumerate() {
        let (antes, agora) = (anterior[0] >> bit & 1, atual[0] >> bit & 1);
        if antes != agora {
            chegou(evento::TECLA, codigo, agora as i32);
            mudou = true;
        }
    }
    let codigo = |uso: u8| TECLAS.get(uso as usize).copied().filter(|&c| c != 0);
    for &uso in &anterior[2..] {
        if uso > 1
            && !atual[2..].contains(&uso)
            && let Some(c) = codigo(uso)
        {
            chegou(evento::TECLA, c as u16, 0);
            mudou = true;
        }
    }
    for &uso in &atual[2..] {
        if uso > 1
            && !anterior[2..].contains(&uso)
            && let Some(c) = codigo(uso)
        {
            chegou(evento::TECLA, c as u16, 1);
            mudou = true;
        }
    }
    *anterior = atual;
    if mudou {
        chegou(evento::SINCRONIA, 0, 0);
    }
}

fn mouse(botao: &mut bool, dados: &[u8]) {
    if dados.len() < 3 {
        return;
    }
    let (dx, dy) = (dados[1] as i8 as i32, dados[2] as i8 as i32);
    if dx != 0 {
        chegou(evento::RELATIVO, evento::EIXO_X, dx);
    }
    if dy != 0 {
        chegou(evento::RELATIVO, evento::EIXO_Y, dy);
    }
    let apertado = dados[0] & 1 != 0;
    if apertado != *botao {
        *botao = apertado;
        chegou(evento::TECLA, evento::BOTAO_ESQUERDO, apertado as i32);
    }
    chegou(evento::SINCRONIA, 0, 0);
}

/// A área da PenPartner, em pontos da mesa.
const LARGURA_DA_MESA: i32 = 5040;
const ALTURA_DA_MESA: i32 = 3780;

/// Um relatório da mesa digitalizadora no modo da Wacom (7 bytes): o modo
/// (2), o x e o y (16 bits cada, nos pontos da mesa), os botões (0x40 é o
/// do lado da caneta) e a pressão com sinal (-127 é a ponta fora da tela).
/// Cada relatório começa com `FERRAMENTA_CANETA`, para o `entrada` saber
/// que os eventos até a sincronia são da caneta (e não da tela de toque).
fn caneta(apertado: &mut bool, lateral: &mut bool, dados: &[u8]) {
    if dados.len() < 7 || dados[0] != 2 {
        return;
    }
    let escala = |v: u16, maximo: i32| (v as i32).min(maximo) * evento::MAXIMO_ABSOLUTO / maximo;
    let x = escala(u16::from_le_bytes([dados[1], dados[2]]), LARGURA_DA_MESA);
    let y = escala(u16::from_le_bytes([dados[3], dados[4]]), ALTURA_DA_MESA);
    let pressao = (dados[6] as i8 as i32 + 127).clamp(0, 254);
    chegou(evento::TECLA, evento::FERRAMENTA_CANETA, 1);
    chegou(evento::ABSOLUTO, evento::EIXO_X, x);
    chegou(evento::ABSOLUTO, evento::EIXO_Y, y);
    chegou(
        evento::ABSOLUTO,
        evento::PRESSAO,
        pressao * evento::MAXIMO_PRESSAO / 254,
    );
    let botao = dados[5] & 0x40 != 0;
    if botao != *lateral {
        *lateral = botao;
        chegou(evento::TECLA, evento::BOTAO_CANETA, botao as i32);
    }
    let agora = pressao > 10;
    if agora != *apertado {
        *apertado = agora;
        chegou(evento::TECLA, evento::BOTAO_TOQUE, agora as i32);
    }
    chegou(evento::SINCRONIA, 0, 0);
}

/// Onde ficam, num relatório, o x, o y e o botão de uma tela de toque ou
/// de um tablet.
#[derive(Clone, Copy, Debug, Default)]
pub struct Formato {
    /// O número do relatório (o primeiro byte), quando o dispositivo usa.
    pub id: Option<u8>,
    pub x: Campo,
    pub y: Campo,
    /// O botão esquerdo ou o toque na tela (só o bit).
    pub botao: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Campo {
    /// Posição e tamanho em bits, contando depois do número do relatório.
    pub bit: u32,
    pub tamanho: u32,
    pub minimo: i32,
    pub maximo: i32,
}

fn ler_bits(dados: &[u8], bit: u32, tamanho: u32) -> Option<u32> {
    let mut valor = 0u32;
    for i in 0..tamanho.min(32) {
        let b = bit + i;
        let byte = *dados.get((b / 8) as usize)?;
        valor |= ((byte >> (b % 8)) as u32 & 1) << i;
    }
    Some(valor)
}

fn toque(formato: &Formato, apertado: &mut bool, dados: &[u8]) {
    let dados = match formato.id {
        Some(id) => match dados.split_first() {
            Some((&primeiro, resto)) if primeiro == id => resto,
            _ => return,
        },
        None => dados,
    };
    let normalizar = |campo: &Campo| -> Option<i32> {
        let bruto = ler_bits(dados, campo.bit, campo.tamanho)? as i64;
        let faixa = (campo.maximo as i64 - campo.minimo as i64).max(1);
        let valor = (bruto - campo.minimo as i64).clamp(0, faixa);
        Some((valor * evento::MAXIMO_ABSOLUTO as i64 / faixa) as i32)
    };
    let (Some(x), Some(y)) = (normalizar(&formato.x), normalizar(&formato.y)) else {
        return;
    };
    chegou(evento::ABSOLUTO, evento::EIXO_X, x);
    chegou(evento::ABSOLUTO, evento::EIXO_Y, y);
    if let Some(bit) = formato.botao {
        let agora = ler_bits(dados, bit, 1) == Some(1);
        if agora != *apertado {
            *apertado = agora;
            chegou(evento::TECLA, evento::BOTAO_TOQUE, agora as i32);
        }
    }
    chegou(evento::SINCRONIA, 0, 0);
}

/// Lê o descritor de relatório de uma tela de toque ou tablet e acha o x, o
/// y (posições absolutas) e o botão ou o toque. Devolve `None` se não for
/// um dispositivo de posição absoluta.
pub fn ler_descritor(descritor: &[u8]) -> Option<Formato> {
    // Estado global e local do descritor (seção 6.2.2 da especificação HID).
    let mut pagina = 0u32;
    let (mut minimo, mut maximo) = (0i32, 0i32);
    let (mut tamanho, mut quantos) = (0u32, 0u32);
    let mut id: Option<u8> = None;
    let mut usos: Vec<u32> = Vec::new();
    let (mut uso_min, mut uso_max) = (None::<u32>, None::<u32>);
    let mut bit = 0u32;
    let mut formato = Formato::default();
    let (mut tem_x, mut tem_y) = (false, false);

    let mut i = 0;
    while i < descritor.len() {
        let prefixo = descritor[i];
        let n = match prefixo & 3 {
            3 => 4,
            t => t as usize,
        };
        let Some(bytes) = descritor.get(i + 1..i + 1 + n) else {
            break;
        };
        i += 1 + n;
        let mut sem_sinal = 0u32;
        for (k, &b) in bytes.iter().enumerate() {
            sem_sinal |= (b as u32) << (8 * k);
        }
        let com_sinal = match n {
            1 => bytes[0] as i8 as i32,
            2 => i16::from_le_bytes([bytes[0], bytes[1]]) as i32,
            4 => sem_sinal as i32,
            _ => 0,
        };
        match prefixo & 0xFC {
            0x04 => pagina = sem_sinal,
            0x14 => minimo = com_sinal,
            0x24 => maximo = com_sinal,
            0x74 => tamanho = sem_sinal,
            0x94 => quantos = sem_sinal,
            0x84 => {
                // Outro número de relatório: o Upaon olha só o primeiro com
                // x e y.
                if tem_x && tem_y {
                    break;
                }
                id = Some(sem_sinal as u8);
                bit = 0;
            }
            0x08 => usos.push(if n == 4 {
                sem_sinal
            } else {
                pagina << 16 | sem_sinal
            }),
            0x18 => {
                uso_min = Some(if n == 4 {
                    sem_sinal
                } else {
                    pagina << 16 | sem_sinal
                })
            }
            0x28 => {
                uso_max = Some(if n == 4 {
                    sem_sinal
                } else {
                    pagina << 16 | sem_sinal
                })
            }
            0x80 => {
                // Entrada: `quantos` campos de `tamanho` bits.
                let constante = sem_sinal & 1 != 0;
                let relativo = sem_sinal & 4 != 0;
                for k in 0..quantos {
                    let uso = if let Some(u) = usos.get(k as usize).copied() {
                        Some(u)
                    } else if let (Some(a), Some(b)) = (uso_min, uso_max) {
                        (a + k <= b).then_some(a + k)
                    } else {
                        usos.last().copied()
                    };
                    let campo = Campo {
                        bit: bit + k * tamanho,
                        tamanho,
                        minimo,
                        maximo,
                    };
                    match uso {
                        _ if constante => {}
                        // Página 1 (desktop), x e y absolutos.
                        Some(0x0001_0030) if !relativo && !tem_x => {
                            formato.x = campo;
                            formato.id = id;
                            tem_x = true;
                        }
                        Some(0x0001_0031) if !relativo && !tem_y => {
                            formato.y = campo;
                            tem_y = true;
                        }
                        // Botão 1 (página 9) ou o toque na tela (página
                        // 0x0D, uso 0x42).
                        Some(0x0009_0001) | Some(0x000D_0042) if formato.botao.is_none() => {
                            formato.botao = Some(campo.bit)
                        }
                        _ => {}
                    }
                }
                bit += quantos * tamanho;
                usos.clear();
                uso_min = None;
                uso_max = None;
            }
            // Saída, recurso e coleções: só limpam os usos locais.
            0x90 | 0xB0 | 0xA0 | 0xC0 => {
                usos.clear();
                uso_min = None;
                uso_max = None;
            }
            _ => {}
        }
    }
    (tem_x && tem_y).then_some(formato)
}

/// O descritor do tablet USB do QEMU: botões, x e y absolutos de 0 a 32767
/// e a roda.
const TABLET_QEMU: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x03,
    0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x05, 0x81, 0x01,
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x00, 0x26, 0xff, 0x7f, 0x35, 0x00, 0x46, 0xff, 0x7f,
    0x75, 0x10, 0x95, 0x02, 0x81, 0x02, 0x05, 0x01, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7f, 0x35, 0x00,
    0x45, 0x00, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06, 0xc0, 0xc0,
];

/// Teste do núcleo (o comando `testes` do monitor): lê o descritor do
/// tablet do QEMU e um relatório dele.
pub fn teste_descritor() -> Result<(), &'static str> {
    let f = ler_descritor(TABLET_QEMU).ok_or("não achou x e y")?;
    let certo = f.id.is_none()
        && (f.x.bit, f.x.tamanho, f.x.maximo) == (8, 16, 32767)
        && (f.y.bit, f.y.tamanho) == (24, 16)
        && f.botao == Some(0);
    if !certo {
        return Err("os campos do tablet saíram errados");
    }
    let relatorio = [0x01, 0xff, 0x3f, 0x00, 0x40, 0x00];
    if ler_bits(&relatorio, 0, 1) != Some(1)
        || ler_bits(&relatorio, 8, 16) != Some(0x3fff)
        || ler_bits(&relatorio, 24, 16) != Some(0x4000)
    {
        return Err("os bits do relatório saíram errados");
    }
    Ok(())
}
