//! Compila os programas do sistema e monta o initrd (`initrd.tar`), que o
//! Limine carrega na memória junto com o núcleo.

use std::fs;
use std::path::PathBuf;

use crate::arq::Arq;
use crate::comandos::{cargo, executar};
use crate::{caminhos, tar};

/// Programas que vão para o initrd, na pasta `programas/`. Cada um é um
/// pacote do workspace em `sistema/<nome>`.
pub const PROGRAMAS: &[&str] = &["ola", "contar", "provas"];

/// Compila os programas para a arquitetura e monta o initrd. Devolve o
/// caminho do `initrd-<arq>.tar`.
pub fn gerar_initrd(arq: Arq, release: bool) -> Result<PathBuf, String> {
    let mut cmd = cargo();
    cmd.args(["build", "--target", arq.alvo_nucleo()]);
    for programa in PROGRAMAS {
        cmd.args(["--package", programa]);
    }
    if release {
        cmd.arg("--release");
    }
    executar(&mut cmd)?;

    let perfil = if release { "release" } else { "debug" };
    let pasta = caminhos::raiz()
        .join("target")
        .join(arq.alvo_nucleo())
        .join(perfil);
    let mut arquivos = Vec::new();
    for programa in PROGRAMAS {
        let caminho = pasta.join(programa);
        let dados = fs::read(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
        arquivos.push((format!("programas/{programa}"), dados));
    }
    let initrd = caminhos::saida().join(format!("initrd-{arq}.tar"));
    fs::create_dir_all(caminhos::saida()).map_err(|e| format!("criando a pasta de saída: {e}"))?;
    fs::write(&initrd, tar::montar(&arquivos)?)
        .map_err(|e| format!("gravando {}: {e}", initrd.display()))?;
    Ok(initrd)
}
