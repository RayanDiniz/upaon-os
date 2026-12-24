//! `cargo xtask`: compila o Upaon, monta a imagem de boot e roda no QEMU.
//!
//! Comandos:
//! - `compilar [--release]`: compila o núcleo e gera `target/upaon/upaon.iso`
//! - `imagem [--release]`: o mesmo que `compilar`
//! - `rodar [--release]`: compila e abre o Upaon no QEMU
//! - `testar`: compila, roda os testes das ferramentas e liga o Upaon no QEMU
//!   sem janela, conferindo o que ele escreve na serial
//! - `verificar`: formatação e clippy de todo o código

mod caminhos;
mod comandos;
mod imagem;
mod limine;
mod qemu;

use std::process::ExitCode;

const AJUDA: &str = "\
Uso: cargo xtask <comando> [--release]

Comandos:
  compilar    Compila o núcleo e gera target/upaon/upaon.iso
  imagem      O mesmo que compilar
  rodar       Compila e abre o Upaon no QEMU
  testar      Compila, roda os testes e liga o Upaon no QEMU sem janela
  verificar   Confere a formatação e roda o clippy
  ajuda       Mostra esta mensagem
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let release = args.iter().any(|a| a == "--release");
    let resultado = match args.first().map(String::as_str) {
        Some("compilar") | Some("imagem") => imagem::gerar(release).map(|iso| {
            println!("Imagem pronta: {}", iso.display());
        }),
        Some("rodar") => imagem::gerar(release).and_then(|iso| qemu::rodar(&iso)),
        Some("testar") => comandos::testar(),
        Some("verificar") => comandos::verificar(),
        Some("ajuda") | Some("--ajuda") | Some("-h") | Some("--help") | None => {
            print!("{AJUDA}");
            Ok(())
        }
        Some(outro) => Err(format!("comando desconhecido: {outro}\n\n{AJUDA}")),
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            eprintln!("erro: {erro}");
            ExitCode::FAILURE
        }
    }
}
