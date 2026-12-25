//! Saída de texto do núcleo: vai para a serial e para a tela.
//!
//! No ARM a serial só liga depois de ler a árvore de dispositivos. Até lá,
//! o texto fica guardado e vai para a serial quando ela ficar pronta.

use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arq::serial;
use crate::tela;
use crate::trava::Trava;

static SERIAL_PRONTA: AtomicBool = AtomicBool::new(false);

/// Uma escrita formatada inteira por vez: a linha de um processo não se
/// mistura com a de outro.
static ESCRITA: Trava<()> = Trava::new(());

/// Texto escrito antes de a serial ficar pronta.
struct Guardado {
    bytes: [u8; 4096],
    tamanho: usize,
}

static GUARDADO: Trava<Guardado> = Trava::new(Guardado {
    bytes: [0; 4096],
    tamanho: 0,
});

fn serial_texto(texto: &str) {
    for byte in texto.bytes() {
        if byte == b'\n' {
            serial::escrever_byte(b'\r');
        }
        serial::escrever_byte(byte);
    }
}

struct Console;

impl Write for Console {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        if SERIAL_PRONTA.load(Ordering::Relaxed) {
            serial_texto(texto);
        } else {
            let mut guardado = GUARDADO.pegar();
            let inicio = guardado.tamanho;
            let n = texto.len().min(guardado.bytes.len() - inicio);
            guardado.bytes[inicio..inicio + n].copy_from_slice(&texto.as_bytes()[..n]);
            guardado.tamanho += n;
        }
        tela::escrever(texto);
        Ok(())
    }
}

/// A arquitetura avisa que a serial já funciona; o texto guardado vai junto.
pub fn serial_pronta() {
    let guardado = GUARDADO.pegar();
    let texto = &guardado.bytes[..guardado.tamanho];
    // O corte pode ter caído no meio de uma letra; o que sobra é válido.
    let valido = match core::str::from_utf8(texto) {
        Ok(t) => t,
        Err(e) => core::str::from_utf8(&texto[..e.valid_up_to()]).unwrap_or(""),
    };
    serial_texto(valido);
    SERIAL_PRONTA.store(true, Ordering::Relaxed);
}

/// Escreve texto formatado. Use as macros `imprimir!` e `logln!`. O texto
/// também vai para o diário do núcleo (`/info/diario`).
pub fn escrever_fmt(args: fmt::Arguments) {
    let _vez = ESCRITA.pegar();
    let _ = Console.write_fmt(args);
    let _ = Diario.write_fmt(args);
}

/// Escreve o que um programa mandou para o console (não vai para o diário).
pub fn escrever_usuario(bytes: &[u8]) {
    let _vez = ESCRITA.pegar();
    for pedaco in bytes.utf8_chunks() {
        let _ = Console.write_str(pedaco.valid());
        if !pedaco.invalid().is_empty() {
            let _ = Console.write_str("\u{FFFD}");
        }
    }
}

/// Escreve só no diário do núcleo, sem mostrar na tela.
pub fn registrar_fmt(args: fmt::Arguments) {
    let _ = Diario.write_fmt(args);
}

// ---- Diário do núcleo ----

const TAMANHO_DIARIO: usize = 16 * 1024;

/// As mensagens do núcleo mais recentes, num anel de 16 KiB.
struct Anel {
    bytes: [u8; TAMANHO_DIARIO],
    /// Onde escrever o próximo byte.
    fim: usize,
    /// Se o anel já deu a volta.
    cheio: bool,
}

static DIARIO: Trava<Anel> = Trava::new(Anel {
    bytes: [0; TAMANHO_DIARIO],
    fim: 0,
    cheio: false,
});

struct Diario;

impl Write for Diario {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        let mut anel = DIARIO.pegar();
        for &byte in texto.as_bytes() {
            let fim = anel.fim;
            anel.bytes[fim] = byte;
            anel.fim = (fim + 1) % TAMANHO_DIARIO;
            if anel.fim == 0 {
                anel.cheio = true;
            }
        }
        Ok(())
    }
}

/// O diário do núcleo, do mais antigo ao mais recente. Se o anel já deu a
/// volta, começa na primeira linha inteira.
pub fn diario() -> Vec<u8> {
    let anel = DIARIO.pegar();
    let mut saida = Vec::with_capacity(TAMANHO_DIARIO);
    if anel.cheio {
        saida.extend_from_slice(&anel.bytes[anel.fim..]);
    }
    saida.extend_from_slice(&anel.bytes[..anel.fim]);
    drop(anel);
    if let Some(primeira) = saida.iter().position(|&b| b == b'\n')
        && saida.len() == TAMANHO_DIARIO
    {
        saida.drain(..=primeira);
    }
    saida
}

// ---- Leitura do console, uma linha por vez ----

const TAMANHO_LINHA: usize = 512;

/// A linha que está sendo digitada: o núcleo mostra o que se digita, apaga
/// com Backspace e entrega a linha inteira no Enter. Ctrl+D numa linha
/// vazia é o fim da entrada.
struct Linha {
    bytes: [u8; TAMANHO_LINHA],
    tamanho: usize,
    /// A linha terminou (Enter ou Ctrl+D) e está sendo entregue.
    pronta: bool,
    /// Quanto da linha pronta já foi entregue.
    entregue: usize,
    ultimo_foi_cr: bool,
}

static LINHA: Trava<Linha> = Trava::new(Linha {
    bytes: [0; TAMANHO_LINHA],
    tamanho: 0,
    pronta: false,
    entregue: 0,
    ultimo_foi_cr: false,
});

const CTRL_D: u8 = 0x04;

/// Processo que pôs o console no modo cru, ou 0 no modo normal (por linha).
static DONO_DO_MODO_CRU: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Processo que pediu o modo sem eco (senhas), ou 0.
static DONO_DO_SEM_ECO: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Põe o console no modo cru (cada tecla vai na hora, sem eco) para o
/// processo `pid`.
pub fn modo_cru(pid: u32) {
    DONO_DO_SEM_ECO.store(0, core::sync::atomic::Ordering::Relaxed);
    DONO_DO_MODO_CRU.store(pid, core::sync::atomic::Ordering::Relaxed);
}

/// Por linha, mas sem mostrar o que se digita (para senhas), para o
/// processo `pid`.
pub fn modo_sem_eco(pid: u32) {
    DONO_DO_MODO_CRU.store(0, core::sync::atomic::Ordering::Relaxed);
    DONO_DO_SEM_ECO.store(pid, core::sync::atomic::Ordering::Relaxed);
}

/// Volta ao modo normal.
pub fn modo_normal(_pid: u32) {
    DONO_DO_MODO_CRU.store(0, core::sync::atomic::Ordering::Relaxed);
    DONO_DO_SEM_ECO.store(0, core::sync::atomic::Ordering::Relaxed);
}

fn com_eco() -> bool {
    DONO_DO_SEM_ECO.load(core::sync::atomic::Ordering::Relaxed) == 0
}

/// Volta ao modo normal se quem pôs o modo cru foi o processo `pid` (que
/// terminou): um editor que caiu não deixa o shell sem eco.
pub fn soltar_modo_cru(pid: u32) {
    let _ = DONO_DO_SEM_ECO.compare_exchange(
        pid,
        0,
        core::sync::atomic::Ordering::Relaxed,
        core::sync::atomic::Ordering::Relaxed,
    );
    let _ = DONO_DO_MODO_CRU.compare_exchange(
        pid,
        0,
        core::sync::atomic::Ordering::Relaxed,
        core::sync::atomic::Ordering::Relaxed,
    );
}

/// Entrega a linha digitada, se já houver uma. `None` = ainda não há linha
/// inteira (quem lê deve esperar `Evento::Entrada`); `Some(0)` = fim.
/// No modo cru, entrega as teclas que chegaram, sem esperar o Enter.
pub fn tentar_ler_linha(espaco: &mut [u8]) -> Option<usize> {
    if DONO_DO_MODO_CRU.load(core::sync::atomic::Ordering::Relaxed) != 0 {
        let mut n = 0;
        while n < espaco.len() {
            match crate::entrada::tirar() {
                Some(byte) => {
                    espaco[n] = byte;
                    n += 1;
                }
                None => break,
            }
        }
        return (n > 0 || espaco.is_empty()).then_some(n);
    }
    let mut linha = LINHA.pegar();
    while !linha.pronta {
        let byte = crate::entrada::tirar()?;
        let era_cr = linha.ultimo_foi_cr;
        linha.ultimo_foi_cr = byte == b'\r';
        match byte {
            b'\n' if era_cr => {} // "\r\n" conta como um Enter só
            b'\r' | b'\n' => {
                let t = linha.tamanho.min(TAMANHO_LINHA - 1);
                linha.bytes[t] = b'\n';
                linha.tamanho = t + 1;
                linha.pronta = true;
                escrever_usuario(b"\n");
            }
            CTRL_D => {
                linha.pronta = true;
                if linha.tamanho == 0 {
                    linha.pronta = false;
                    return Some(0);
                }
            }
            0x08 | 0x7F => {
                // Apaga uma letra inteira (em UTF-8, pode ter vários bytes).
                let mut apagou = false;
                while linha.tamanho > 0 {
                    linha.tamanho -= 1;
                    apagou = true;
                    if linha.bytes[linha.tamanho] & 0xC0 != 0x80 {
                        break;
                    }
                }
                if apagou && com_eco() {
                    escrever_usuario(b"\x08 \x08");
                }
            }
            0x20..=0x7E | 0x80..=0xFF if linha.tamanho < TAMANHO_LINHA - 1 => {
                let t = linha.tamanho;
                linha.bytes[t] = byte;
                linha.tamanho += 1;
                if !com_eco() {
                    // Senha: guarda sem mostrar.
                } else if byte < 0x80 {
                    escrever_usuario(&[byte]);
                } else if byte & 0xC0 != 0x80 {
                    // Mostra a letra quando chegar o último byte dela.
                } else {
                    let inicio = linha.bytes[..t + 1]
                        .iter()
                        .rposition(|&b| b & 0xC0 != 0x80)
                        .unwrap_or(t);
                    let letra = linha.bytes[inicio..t + 1].to_vec();
                    if core::str::from_utf8(&letra).is_ok() {
                        escrever_usuario(&letra);
                    }
                }
            }
            _ => {}
        }
    }
    let inicio = linha.entregue;
    let n = espaco.len().min(linha.tamanho - inicio);
    espaco[..n].copy_from_slice(&linha.bytes[inicio..inicio + n]);
    linha.entregue += n;
    if linha.entregue == linha.tamanho {
        linha.pronta = false;
        linha.tamanho = 0;
        linha.entregue = 0;
    }
    Some(n)
}

/// Escreve só na serial, sem esperar trava. Só para o pânico, que depois
/// desenha a tela de erro.
pub fn escrever_panico(args: fmt::Arguments) {
    struct Panico;
    impl Write for Panico {
        fn write_str(&mut self, texto: &str) -> fmt::Result {
            serial_texto(texto);
            Ok(())
        }
    }
    let _ = Panico.write_fmt(args);
}

/// Escreve texto sem pular linha.
#[macro_export]
macro_rules! imprimir {
    ($($arg:tt)*) => {
        $crate::console::escrever_fmt(format_args!($($arg)*))
    };
}

/// Escreve uma linha.
#[macro_export]
macro_rules! logln {
    () => {
        $crate::console::escrever_fmt(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::console::escrever_fmt(format_args!("{}\n", format_args!($($arg)*)))
    };
}
