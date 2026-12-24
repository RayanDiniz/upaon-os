//! Comandos que juntam várias etapas: `testar` e `verificar`.

use std::process::Command;

use crate::{caminhos, imagem, qemu};

/// Roda um comando e transforma uma saída com erro em mensagem.
pub fn executar(cmd: &mut Command) -> Result<(), String> {
    let descricao = format!("{cmd:?}");
    let estado = cmd
        .status()
        .map_err(|e| format!("não consegui rodar {descricao}: {e}"))?;
    if estado.success() {
        Ok(())
    } else {
        Err(format!("{descricao} terminou com {estado}"))
    }
}

fn cargo() -> Command {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(caminhos::raiz());
    cmd
}

pub fn testar() -> Result<(), String> {
    println!("==> Testes das ferramentas");
    executar(cargo().args(["test", "--quiet", "--package", "xtask"]))?;

    println!("==> Montando a imagem");
    let iso = imagem::gerar(false)?;

    println!("==> Ligando o Upaon no QEMU");
    qemu::testar_boot(&iso)?;
    println!("Tudo certo: o Upaon ligou no QEMU.");
    Ok(())
}

pub fn verificar() -> Result<(), String> {
    println!("==> Formatação");
    executar(cargo().args(["fmt", "--all", "--check"]))?;

    println!("==> Clippy das ferramentas");
    executar(cargo().args(["clippy", "--package", "xtask", "--", "-D", "warnings"]))?;

    println!("==> Clippy do núcleo");
    executar(cargo().args([
        "clippy",
        "--package",
        "nucleo",
        "--target",
        imagem::ALVO_NUCLEO,
        "--",
        "-D",
        "warnings",
    ]))?;
    Ok(())
}
