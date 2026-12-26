//! `som`: a saída de som do Upaon (Etapa 12).
//!
//! - `som` (ou `som info`): mostra o controlador e a saída que o núcleo
//!   escolheu (`/info/som`);
//! - `som teste [segundos]`: toca um lá (440 Hz) por alguns segundos (2, se
//!   não disser);
//! - `som tocar <arquivo.wav>`: toca um WAV de 16 bits, com um ou dois
//!   canais, em qualquer taxa (levada para 48 kHz).
//!
//! O som sai por `/disp/som`, em 48 kHz, 16 bits e dois canais. Escrever
//! com o anel do núcleo cheio espera, então o som sai no ritmo certo.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use libupaon::abi::modo;
use libupaon::arquivos::{self, Arquivo};
use libupaon::{argumentos, eimprimirln, imprimir, imprimirln};

libupaon::programa!(principal);

const TAXA: u32 = 48_000;
const SAIDA: &str = "/disp/som";
/// O anel do núcleo tem 64 KiB: um terço de segundo.
const ANEL_MS: u64 = 350;

fn principal() -> i32 {
    let args: Vec<String> = argumentos().skip(1).map(String::from).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["info"] => info(),
        ["teste"] => teste(2),
        ["teste", segundos] => match segundos.parse::<u32>() {
            Ok(s) if (1..=60).contains(&s) => teste(s),
            _ => {
                eimprimirln!("som: os segundos vão de 1 a 60");
                2
            }
        },
        ["tocar", arquivo] => tocar(arquivo),
        _ => {
            eimprimirln!("Uso: som [info] | som teste [segundos] | som tocar <arquivo.wav>");
            2
        }
    }
}

fn info() -> i32 {
    match arquivos::ler_arquivo("/info/som") {
        Ok(texto) => {
            imprimir!("{}", String::from_utf8_lossy(&texto));
            0
        }
        Err(_) => {
            eimprimirln!("som: este aparelho não tem um controlador de som que o Upaon conheça");
            1
        }
    }
}

fn abrir_saida() -> Option<Arquivo> {
    match Arquivo::abrir(SAIDA, modo::ESCREVER) {
        Ok(a) => Some(a),
        Err(e) => {
            eimprimirln!("som: não consegui abrir {SAIDA}: {e}");
            None
        }
    }
}

/// Um seno de 256 pontos, de -32767 a 32767, pela fórmula de Bhaskara
/// (sem ponto flutuante).
fn tabela_seno() -> [i32; 256] {
    let mut t = [0i32; 256];
    for (i, v) in t.iter_mut().enumerate() {
        // x em graus, de 0 a 180, em cada metade.
        let (metade, sinal) = if i < 128 { (i, 1) } else { (i - 128, -1) };
        let x = (metade as i64 * 180) / 128;
        let y = 4 * x * (180 - x) * 32767 / (40500 - x * (180 - x));
        *v = sinal * y as i32;
    }
    t
}

fn teste(segundos: u32) -> i32 {
    let Some(saida) = abrir_saida() else { return 1 };
    imprimirln!("som: tocando 440 Hz por {segundos} s");
    let seno = tabela_seno();
    // A fase em 32 bits: uma volta inteira é 2^32.
    let passo = ((440u64 << 32) / TAXA as u64) as u32;
    let mut fase: u32 = 0;
    let mut quadros = TAXA * segundos;
    let mut bloco = Vec::with_capacity(4096);
    while quadros > 0 {
        bloco.clear();
        let n = quadros.min(1024);
        for _ in 0..n {
            // Um quarto do volume máximo.
            let v = (seno[(fase >> 24) as usize] / 4) as i16;
            bloco.extend_from_slice(&v.to_le_bytes());
            bloco.extend_from_slice(&v.to_le_bytes());
            fase = fase.wrapping_add(passo);
        }
        if let Err(e) = saida.escrever(&bloco) {
            eimprimirln!("som: {e}");
            return 1;
        }
        quadros -= n;
    }
    libupaon::dormir(ANEL_MS);
    imprimirln!("som: fim");
    0
}

struct Wav<'a> {
    canais: u16,
    taxa: u32,
    amostras: &'a [u8],
}

fn ler_wav(dados: &[u8]) -> Result<Wav<'_>, &'static str> {
    if dados.len() < 12 || &dados[0..4] != b"RIFF" || &dados[8..12] != b"WAVE" {
        return Err("não é um arquivo WAV");
    }
    let mut i = 12;
    let mut formato = None;
    while i + 8 <= dados.len() {
        let nome = &dados[i..i + 4];
        let tamanho = u32::from_le_bytes(dados[i + 4..i + 8].try_into().unwrap()) as usize;
        let corpo = &dados[i + 8..(i + 8 + tamanho).min(dados.len())];
        match nome {
            b"fmt " if corpo.len() >= 16 => {
                let tipo = u16::from_le_bytes([corpo[0], corpo[1]]);
                let canais = u16::from_le_bytes([corpo[2], corpo[3]]);
                let taxa = u32::from_le_bytes(corpo[4..8].try_into().unwrap());
                let bits = u16::from_le_bytes([corpo[14], corpo[15]]);
                if tipo != 1 || bits != 16 {
                    return Err("só toco WAV PCM de 16 bits");
                }
                if !(1..=2).contains(&canais) || taxa == 0 {
                    return Err("só toco WAV com um ou dois canais");
                }
                formato = Some((canais, taxa));
            }
            b"data" => {
                let (canais, taxa) = formato.ok_or("o WAV não diz o formato antes do som")?;
                return Ok(Wav {
                    canais,
                    taxa,
                    amostras: corpo,
                });
            }
            _ => {}
        }
        i += 8 + tamanho + (tamanho & 1);
    }
    Err("o WAV não tem som")
}

fn tocar(caminho: &str) -> i32 {
    let dados = match arquivos::ler_arquivo(caminho) {
        Ok(d) => d,
        Err(e) => {
            eimprimirln!("som: {caminho}: {e}");
            return 1;
        }
    };
    let wav = match ler_wav(&dados) {
        Ok(w) => w,
        Err(e) => {
            eimprimirln!("som: {caminho}: {e}");
            return 1;
        }
    };
    let Some(saida) = abrir_saida() else { return 1 };
    let tamanho_quadro = 2 * wav.canais as usize;
    let quadros = wav.amostras.len() / tamanho_quadro;
    let segundos = quadros as u64 * 10 / wav.taxa as u64;
    imprimirln!(
        "som: tocando {caminho} ({} Hz, {} canal(is), {}.{} s)",
        wav.taxa,
        wav.canais,
        segundos / 10,
        segundos % 10
    );
    let amostra = |q: usize, canal: usize| -> [u8; 2] {
        let c = canal.min(wav.canais as usize - 1);
        let i = q * tamanho_quadro + 2 * c;
        [wav.amostras[i], wav.amostras[i + 1]]
    };
    // Levado para 48 kHz pelo vizinho mais perto.
    let total = quadros as u64 * TAXA as u64 / wav.taxa as u64;
    let mut bloco = Vec::with_capacity(4096);
    let mut saidos = 0u64;
    while saidos < total {
        bloco.clear();
        let fim = (saidos + 1024).min(total);
        for s in saidos..fim {
            let q = ((s * wav.taxa as u64 / TAXA as u64) as usize).min(quadros - 1);
            bloco.extend_from_slice(&amostra(q, 0));
            bloco.extend_from_slice(&amostra(q, 1));
        }
        if let Err(e) = saida.escrever(&bloco) {
            eimprimirln!("som: {e}");
            return 1;
        }
        saidos = fim;
    }
    libupaon::dormir(ANEL_MS);
    imprimirln!("som: fim");
    0
}
