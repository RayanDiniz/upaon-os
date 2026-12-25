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
//! Desde a Etapa 7, o Upaon pede usuário e senha. Para a senha não
//! aparecer, o `login` manda `ESC ] upaon;eco=0 BEL` antes de perguntar e
//! `ESC ] upaon;eco=1 BEL` depois; o `ponte` tira essas marcas da tela e
//! desliga e liga o eco do terminal (com o `stty`, no Linux e no macOS).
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
    // O que o Upaon manda vai para a tela, sem as marcas de eco.
    let mostrar = thread::spawn(move || {
        let mut espaco = [0u8; 4096];
        let mut tela = io::stdout();
        let mut marcas = Marcas::default();
        loop {
            match leitura.read(&mut espaco) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let _ = tela.write_all(&marcas.filtrar(&espaco[..n]));
                    let _ = tela.flush();
                }
            }
        }
        eco(true);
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

const MARCA_SEM_ECO: &[u8] = b"\x1b]upaon;eco=0\x07";
const MARCA_COM_ECO: &[u8] = b"\x1b]upaon;eco=1\x07";

/// Tira as marcas de eco do que o Upaon manda, mesmo quando uma marca
/// chega partida em duas leituras.
#[derive(Default)]
struct Marcas {
    guardado: Vec<u8>,
}

impl Marcas {
    fn filtrar(&mut self, chegou: &[u8]) -> Vec<u8> {
        let mut dados = std::mem::take(&mut self.guardado);
        dados.extend_from_slice(chegou);
        let mut saida = Vec::with_capacity(dados.len());
        let mut i = 0;
        while i < dados.len() {
            let resto = &dados[i..];
            if resto.starts_with(MARCA_SEM_ECO) {
                eco(false);
                i += MARCA_SEM_ECO.len();
            } else if resto.starts_with(MARCA_COM_ECO) {
                eco(true);
                i += MARCA_COM_ECO.len();
            } else if resto[0] == 0x1b
                && (MARCA_SEM_ECO.starts_with(resto) || MARCA_COM_ECO.starts_with(resto))
            {
                // O começo de uma marca: espera o resto na próxima leitura.
                self.guardado = resto.to_vec();
                break;
            } else {
                saida.push(resto[0]);
                i += 1;
            }
        }
        saida
    }
}

/// Liga ou desliga o eco do terminal do computador, se a entrada for um
/// terminal.
fn eco(ligado: bool) {
    use std::io::IsTerminal;
    if !io::stdin().is_terminal() {
        return;
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("stty")
            .arg(if ligado { "echo" } else { "-echo" })
            .stdin(std::process::Stdio::inherit())
            .status();
    }
    #[cfg(not(unix))]
    let _ = ligado;
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tira_as_marcas_mesmo_partidas() {
        let mut m = Marcas::default();
        let mut tela = m.filtrar(b"senha: \x1b]upaon;e");
        tela.extend(m.filtrar(b"co=0\x07\x1b]upaon;eco=1\x07\nOla"));
        assert_eq!(tela, b"senha: \nOla");
    }
}
