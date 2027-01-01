//! Comandos que juntam várias etapas: `testar` e `verificar`.

use std::process::Command;

use crate::arq::Arq;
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

pub fn cargo() -> Command {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(caminhos::raiz());
    cmd
}

pub fn testar(arqs: &[Arq]) -> Result<(), String> {
    println!("==> Testes das ferramentas");
    executar(cargo().args([
        "test",
        "--quiet",
        "--package",
        "xtask",
        "--package",
        "libupa",
        "--package",
        "upa-assinar",
        "--package",
        "libformatar",
        "--package",
        "upaon-sdk",
        "--package",
        "upaon-loja",
    ]))?;
    // O SDK e um app feito com ele, que o repositório local publica.
    let sdk = crate::sdk::gerar(false)?;
    crate::sdk::app_de_exemplo(&sdk)?;
    // A loja do teste, com um app publicado por uma conta (Etapa 15).
    crate::sdk::loja_de_teste(&sdk)?;
    // O ponte de verdade, que a partida da rede usa para abrir o shell.
    executar(cargo().args(["build", "--quiet", "--package", "ponte"]))?;
    let ponte = caminhos::raiz()
        .join("target")
        .join("debug")
        .join(format!("ponte{}", std::env::consts::EXE_SUFFIX));

    for &arq in arqs {
        println!("==> [{arq}] Montando a imagem");
        let iso = imagem::gerar(arq, false)?;
        println!("==> [{arq}] Ligando o Upaon no QEMU");
        qemu::testar_boot(
            arq,
            &iso,
            &imagem::iso_monitor(arq),
            &imagem::disco_de_teste(arq)?,
            &ponte,
        )?;
        println!("==> [{arq}] O Upaon ligou.");
    }
    println!("Tudo certo.");
    Ok(())
}

pub fn verificar() -> Result<(), String> {
    println!("==> Formatação");
    executar(cargo().args(["fmt", "--all", "--check"]))?;

    println!("==> Clippy das ferramentas");
    executar(cargo().args([
        "clippy",
        "--package",
        "xtask",
        "--package",
        "ponte",
        "--package",
        "upa-assinar",
        "--package",
        "libupa",
        "--package",
        "libformatar",
        "--package",
        "upaon-sdk",
        "--package",
        "upaon-loja",
        "--all-features",
        "--tests",
        "--",
        "-D",
        "warnings",
    ]))?;

    for arq in Arq::TODAS {
        println!("==> [{arq}] Clippy do núcleo e dos programas");
        let mut cmd = cargo();
        cmd.args(["clippy", "--target", arq.alvo_nucleo()]);
        for pacote in ["nucleo", "upaon-abi", "libupaon", "libupa"]
            .iter()
            .chain(crate::programas::PROGRAMAS)
        {
            cmd.args(["--package", pacote]);
        }
        executar(cmd.args(["--", "-D", "warnings"]))?;

        println!("==> [{arq}] Clippy do gerenciador de boot");
        executar(cargo().args([
            "clippy",
            "--target",
            arq.alvo_uefi(),
            "--package",
            "arranque",
            "--",
            "-D",
            "warnings",
        ]))?;
    }
    Ok(())
}
