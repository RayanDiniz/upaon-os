//! Monitor do núcleo: o primeiro prompt do Upaon, antes de existirem
//! processos. Lê uma linha e executa comandos simples.

use crate::{arq, entrada, imprimir, logln, memoria, tela, tempo};

const PROMPT: &str = "upaon> ";
const TAMANHO_LINHA: usize = 128;

const AJUDA: &str = "\
Comandos do monitor:
  ajuda        mostra esta lista
  ver          versão, arquitetura e tela
  mem          memória total e livre
  tempo        há quanto tempo está ligado
  eco <texto>  repete o texto
  limpar       limpa a tela
  reiniciar    reinicia o aparelho
  desligar     desliga o aparelho";

struct Linha {
    bytes: [u8; TAMANHO_LINHA],
    tamanho: usize,
    ultimo_foi_cr: bool,
}

/// Mostra o prompt e atende comandos para sempre.
pub fn rodar() -> ! {
    logln!("Digite \"ajuda\" para ver os comandos.");
    imprimir!("{PROMPT}");
    let mut linha = Linha {
        bytes: [0; TAMANHO_LINHA],
        tamanho: 0,
        ultimo_foi_cr: false,
    };
    loop {
        while let Some(byte) = entrada::tirar() {
            tecla(&mut linha, byte);
        }
        arq::esperar_interrupcao();
    }
}

fn tecla(linha: &mut Linha, byte: u8) {
    let era_cr = linha.ultimo_foi_cr;
    linha.ultimo_foi_cr = byte == b'\r';
    match byte {
        b'\n' if era_cr => {} // "\r\n" conta como um Enter só
        b'\r' | b'\n' => {
            logln!();
            let tamanho = linha.tamanho;
            linha.tamanho = 0;
            if let Ok(texto) = core::str::from_utf8(&linha.bytes[..tamanho]) {
                executar(texto.trim());
            }
            imprimir!("{PROMPT}");
        }
        // Backspace ou Delete
        0x08 | 0x7F if linha.tamanho > 0 => {
            linha.tamanho -= 1;
            imprimir!("\u{8} \u{8}");
        }
        0x20..=0x7E if linha.tamanho < TAMANHO_LINHA => {
            linha.bytes[linha.tamanho] = byte;
            linha.tamanho += 1;
            imprimir!("{}", byte as char);
        }
        _ => {}
    }
}

fn executar(comando: &str) {
    let (nome, resto) = comando.split_once(' ').unwrap_or((comando, ""));
    match nome {
        "" => {}
        "ajuda" => logln!("{AJUDA}"),
        "ver" => {
            logln!("Upaon {}", crate::VERSAO);
            logln!("  arquitetura: {}", arq::NOME);
            if let Some(carregador) = crate::carregador() {
                logln!("  carregador: {carregador}");
            }
            match tela::resolucao() {
                Some((l, a)) => logln!("  tela: {l}x{a}"),
                None => logln!("  tela: nenhuma (só serial)"),
            }
        }
        "mem" => {
            let (total, livre) = memoria::resumo();
            logln!("Memória utilizável: {} MiB", total / (1024 * 1024));
            logln!("Livre para o sistema: {} MiB", livre / (1024 * 1024));
        }
        "tempo" => {
            let segundos = tempo::tiques() / tempo::TIQUES_POR_SEGUNDO;
            logln!("Ligado há {}min {}s", segundos / 60, segundos % 60);
        }
        "eco" => logln!("{}", resto.trim()),
        "limpar" => tela::limpar(),
        "reiniciar" => {
            logln!("Reiniciando...");
            arq::reiniciar();
        }
        "desligar" => {
            logln!("Desligando. Até logo.");
            arq::desligar();
        }
        outro => logln!("Comando desconhecido: {outro}. Digite \"ajuda\"."),
    }
}
