//! Teclado e mouse PS/2: o controlador 8042 do PC, que o QEMU, o
//! VirtualBox e muitos PCs têm (Etapa 11).
//!
//! O teclado manda o conjunto de códigos 1. Cada tecla vira o código do
//! `evdev` (o mesmo do virtio-keyboard) e vai para `eventos`: sem dono dos
//! eventos, o console recebe o caractere, com o mapa americano
//! (`teclas.rs`); com o `vitral` aberto, a tecla vai para o serviço
//! `entrada`. O layout ABNT2 entra depois.
//!
//! O mouse manda pacotes de 3 bytes: botões e quanto andou em x e y. Cada
//! pacote vira eventos `RELATIVO` e o botão esquerdo.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use upaon_abi::{EventoBruto, evento};

use super::porta::{escrever_u8, ler_u8};

const DADOS: u16 = 0x60;
const ESTADO: u16 = 0x64;
/// Bit do estado: há um byte para ler.
const SAIDA_CHEIA: u8 = 0x01;
/// Bit do estado: o controlador ainda não leu o último byte escrito.
const ENTRADA_CHEIA: u8 = 0x02;
/// Bit do estado: o byte para ler veio do mouse.
const DO_MOUSE: u8 = 0x20;

/// O último código foi 0xE0 (tecla estendida: setas, Ctrl da direita...).
static ESTENDIDA: AtomicBool = AtomicBool::new(false);
static TEM_MOUSE: AtomicBool = AtomicBool::new(false);
/// Pacote do mouse em montagem: os bytes e quantos já chegaram.
static PACOTE: AtomicU32 = AtomicU32::new(0);
static BYTES: AtomicU8 = AtomicU8::new(0);
static BOTAO: AtomicBool = AtomicBool::new(false);

fn estado() -> u8 {
    // SEGURANÇA: leitura do registro de estado do 8042.
    unsafe { ler_u8(ESTADO) }
}

/// Escreve na porta depois que o controlador esvaziou a entrada. Devolve
/// `false` se ele não respondeu (PC sem 8042).
fn escrever(porta: u16, byte: u8) -> bool {
    for _ in 0..100_000 {
        if estado() & ENTRADA_CHEIA == 0 {
            // SEGURANÇA: 0x64 recebe comandos e 0x60 dados do 8042, que
            // já leu o byte anterior.
            unsafe { escrever_u8(porta, byte) };
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn ler_resposta() -> Option<u8> {
    for _ in 0..100_000 {
        if estado() & SAIDA_CHEIA != 0 {
            // SEGURANÇA: há um byte na porta de dados do 8042.
            return Some(unsafe { ler_u8(DADOS) });
        }
        core::hint::spin_loop();
    }
    None
}

/// Manda um byte ao mouse e espera a confirmação (0xFA).
fn para_o_mouse(byte: u8) -> bool {
    escrever(ESTADO, 0xD4) && escrever(DADOS, byte) && ler_resposta() == Some(0xFA)
}

/// Esvazia o controlador e liga o mouse, se houver. Roda com as
/// interrupções desligadas, então as respostas são lidas aqui mesmo.
pub fn iniciar() {
    for _ in 0..64 {
        if estado() & SAIDA_CHEIA == 0 {
            break;
        }
        // SEGURANÇA: há um byte sobrando na porta de dados do 8042.
        let _ = unsafe { ler_u8(DADOS) };
    }
    // Liga a porta do mouse (0xA8) e lê a configuração (0x20).
    if !escrever(ESTADO, 0xA8) || !escrever(ESTADO, 0x20) {
        return;
    }
    let Some(configuracao) = ler_resposta() else {
        return;
    };
    // Liga a interrupção do mouse (bit 1) sem desligar o relógio da porta
    // dele (bit 5).
    if !escrever(ESTADO, 0x60) || !escrever(DADOS, (configuracao | 0b10) & !0b10_0000) {
        return;
    }
    // Valores padrão (0xF6) e envio de pacotes (0xF4).
    if para_o_mouse(0xF6) && para_o_mouse(0xF4) {
        TEM_MOUSE.store(true, Ordering::Relaxed);
        crate::logln!("Entrada: mouse PS/2");
    }
}

/// Se o mouse PS/2 respondeu (para ligar a interrupção 12).
pub fn tem_mouse() -> bool {
    TEM_MOUSE.load(Ordering::Relaxed)
}

/// Interrupção do teclado (1) ou do mouse (12): lê o byte e vê de quem é.
pub fn ao_receber() {
    let estado = estado();
    if estado & SAIDA_CHEIA == 0 {
        return;
    }
    // SEGURANÇA: há um byte na porta de dados do 8042.
    let byte = unsafe { ler_u8(DADOS) };
    if estado & DO_MOUSE != 0 {
        do_mouse(byte);
    } else {
        do_teclado(byte);
    }
}

fn chegou(tipo: u16, codigo: u16, valor: i32) {
    crate::eventos::chegou(EventoBruto {
        tipo,
        codigo,
        valor,
    });
}

fn do_teclado(byte: u8) {
    if byte == 0xE0 {
        ESTENDIDA.store(true, Ordering::Relaxed);
        return;
    }
    let estendida = ESTENDIDA.swap(false, Ordering::Relaxed);
    let solta = byte & 0x80 != 0;
    let Some(codigo) = codigo_evdev(byte & 0x7F, estendida) else {
        return;
    };
    chegou(evento::TECLA, codigo, if solta { 0 } else { 1 });
    chegou(evento::SINCRONIA, 0, 0);
}

/// Do conjunto 1 para o código do `evdev`. Nas teclas comuns os dois são
/// iguais; as estendidas (0xE0 antes) têm códigos próprios.
fn codigo_evdev(codigo: u8, estendida: bool) -> Option<u16> {
    if !estendida {
        return (1..=0x58).contains(&codigo).then_some(codigo as u16);
    }
    Some(match codigo {
        0x1C => 96,  // Enter do teclado numérico
        0x1D => 97,  // Ctrl da direita
        0x35 => 98,  // / do teclado numérico
        0x38 => 100, // Alt da direita
        0x47 => 102, // Home
        0x48 => 103, // seta para cima
        0x49 => 104, // Page Up
        0x4B => 105, // seta para a esquerda
        0x4D => 106, // seta para a direita
        0x4F => 107, // End
        0x50 => 108, // seta para baixo
        0x51 => 109, // Page Down
        0x52 => 110, // Insert
        0x53 => 111, // Delete
        0x5B => 125, // tecla do sistema da esquerda
        0x5C => 126, // tecla do sistema da direita
        _ => return None,
    })
}

fn do_mouse(byte: u8) {
    let n = BYTES.load(Ordering::Relaxed);
    // O primeiro byte sempre tem o bit 3 ligado: sem ele, o pacote está
    // fora de ordem e o byte é descartado.
    if n == 0 && byte & 0x08 == 0 {
        return;
    }
    let pacote = PACOTE.load(Ordering::Relaxed) | (byte as u32) << (8 * n);
    if n < 2 {
        PACOTE.store(pacote, Ordering::Relaxed);
        BYTES.store(n + 1, Ordering::Relaxed);
        return;
    }
    PACOTE.store(0, Ordering::Relaxed);
    BYTES.store(0, Ordering::Relaxed);
    let (b0, b1, b2) = (pacote as u8, (pacote >> 8) as u8, (pacote >> 16) as u8);
    if b0 & 0xC0 != 0 {
        return; // estouro: o pacote não vale
    }
    let dx = b1 as i32 - (((b0 as i32) << 4) & 0x100);
    let dy = b2 as i32 - (((b0 as i32) << 3) & 0x100);
    if dx != 0 {
        chegou(evento::RELATIVO, evento::EIXO_X, dx);
    }
    if dy != 0 {
        // No PS/2, y cresce para cima.
        chegou(evento::RELATIVO, evento::EIXO_Y, -dy);
    }
    let apertado = b0 & 1 != 0;
    if BOTAO.swap(apertado, Ordering::Relaxed) != apertado {
        chegou(evento::TECLA, evento::BOTAO_ESQUERDO, apertado as i32);
    }
    chegou(evento::SINCRONIA, 0, 0);
}
