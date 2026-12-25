//! `ponte`: conversa com um Upaon a partir do computador de
//! desenvolvimento, como o `adb` do Android.
//!
//! ```text
//! cargo ponte shell                   # o Upaon do `cargo xtask rodar`
//! cargo ponte shell 192.168.0.20      # um aparelho na rede
//! ```
//!
//! Do lado do Upaon, quem atende é o serviço `cais`, na porta 5555. O
//! `cargo xtask rodar` liga a porta 5555 do computador (só em 127.0.0.1)
//! à do Upaon no QEMU.
//!
//! O terminal do computador mostra o que se digita e manda a linha no
//! Enter; o Upaon responde com a saída do shell. `exit` (ou Ctrl+D) fecha.
//!
//! Por enquanto só existe o `shell`. Copiar arquivos, instalar pacotes e
//! ver o diário ao vivo vêm depois (veja `docs/03-comandos.md`).

use std::io::{self, BufRead, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

/// A porta do `cais`.
const PORTA: u16 = 5555;
const PADRAO: &str = "127.0.0.1";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["shell"] => shell(PADRAO),
        ["shell", destino] => shell(destino),
        ["enviar" | "receber" | "instalar" | "diario", ..] => {
            eprintln!(
                "ponte: \"{}\" ainda não existe; por enquanto, só \"ponte shell\".",
                args[0]
            );
            ExitCode::FAILURE
        }
        _ => {
            eprintln!("Uso: ponte shell [endereço[:porta]]");
            eprintln!("     (sem endereço: {PADRAO}:{PORTA}, o Upaon do cargo xtask rodar)");
            ExitCode::FAILURE
        }
    }
}

/// Junta a porta padrão a um endereço sem porta.
fn com_porta(destino: &str) -> String {
    let tem_porta = destino
        .rsplit_once(':')
        .is_some_and(|(_, porta)| porta.parse::<u16>().is_ok());
    if tem_porta {
        destino.to_string()
    } else {
        format!("{destino}:{PORTA}")
    }
}

fn conectar(destino: &str) -> io::Result<TcpStream> {
    let mut ultimo = io::Error::new(io::ErrorKind::NotFound, "endereço não encontrado");
    for endereco in destino.to_socket_addrs()? {
        match TcpStream::connect_timeout(&endereco, Duration::from_secs(5)) {
            Ok(conexao) => return Ok(conexao),
            Err(e) => ultimo = e,
        }
    }
    Err(ultimo)
}

fn shell(destino: &str) -> ExitCode {
    let destino = com_porta(destino);
    let conexao = match conectar(&destino) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ponte: não consegui conectar em {destino}: {e}");
            eprintln!(
                "O Upaon está ligado? No QEMU, use \"cargo xtask rodar\" e espere o shell aparecer."
            );
            return ExitCode::FAILURE;
        }
    };
    let _ = conexao.set_nodelay(true);
    let mut leitura = match conexao.try_clone() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ponte: {e}");
            return ExitCode::FAILURE;
        }
    };
    // O que o Upaon manda vai direto para a tela.
    let mostrar = thread::spawn(move || {
        let mut espaco = [0u8; 4096];
        let mut tela = io::stdout();
        loop {
            match leitura.read(&mut espaco) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let _ = tela.write_all(&espaco[..n]);
                    let _ = tela.flush();
                }
            }
        }
    });
    // O que se digita vai para o Upaon, uma linha de cada vez.
    let mut escrita = conexao;
    thread::spawn(move || {
        let entrada = io::stdin();
        for linha in entrada.lock().lines() {
            let Ok(linha) = linha else { break };
            if escrita.write_all(format!("{linha}\n").as_bytes()).is_err() {
                break;
            }
        }
        // Fim da entrada (Ctrl+D): o shell do Upaon vê o fim e sai.
        let _ = escrita.shutdown(Shutdown::Write);
    });
    // Termina quando o Upaon fecha a conexão.
    let _ = mostrar.join();
    println!();
    ExitCode::SUCCESS
}
