//! `cargo xtask sdk`: monta o SDK do Upaon em
//! `target/upaon/sdk/upaon-sdk-<versão>/` e o arquivo
//! `upaon-sdk-<versão>-<sistema>.tar.gz` para baixar (Etapa 15).
//!
//! ```text
//! upaon-sdk-0.12.0/
//! ├── sdk.toml                    a versão do SDK e a do Rust
//! ├── LEIA.md
//! ├── bin/upaon-sdk
//! └── bibliotecas/
//!     ├── aarch64/                as bibliotecas compiladas (.rlib) e o
//!     └── x86_64/                 roteiro do ligador (programa.ld)
//! ```
//!
//! As bibliotecas vão compiladas, sem o código (decisão do Rayan em
//! 31/12/2026): a `libtela` e tudo o que ela usa (`libupaon`, `upaon-abi`,
//! `zinidtech-desenho`...). Vão sem as informações de depuração, e os
//! caminhos do computador que compilou viram `upaon/` e `cargo/` nas
//! mensagens de pânico.
//!
//! O `testar` também cria um app com o SDK (`ola-sdk`) e guarda os `.upa`
//! em `target/upaon/externos/<arq>/`, que o repositório local do teste
//! publica junto com os pacotes do sistema.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::arq::Arq;
use crate::caminhos;
use crate::comandos::{cargo, executar};

/// A versão do SDK é a do sistema.
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");

/// A pasta do SDK montado.
pub fn pasta() -> PathBuf {
    caminhos::saida()
        .join("sdk")
        .join(format!("upaon-sdk-{VERSAO}"))
}

/// Os `.upa` feitos fora do repositório (pelo SDK) que o repositório local
/// do teste publica.
pub fn pasta_externos(arq: Arq) -> PathBuf {
    caminhos::saida().join("externos").join(arq.to_string())
}

/// A versão do Rust do `rust-toolchain.toml`.
fn versao_do_rust() -> Result<String, String> {
    let caminho = caminhos::raiz().join("rust-toolchain.toml");
    let texto =
        fs::read_to_string(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    texto
        .lines()
        .find_map(|l| {
            let (chave, valor) = l.split_once('=')?;
            (chave.trim() == "channel").then(|| valor.trim().trim_matches('"').to_string())
        })
        .ok_or("o rust-toolchain.toml não diz o channel".into())
}

/// Monta o SDK e devolve a pasta.
pub fn gerar() -> Result<PathBuf, String> {
    let destino = pasta();
    if destino.exists() {
        fs::remove_dir_all(&destino).map_err(|e| format!("limpando {}: {e}", destino.display()))?;
    }
    for arq in Arq::TODAS {
        println!("==> [{arq}] Bibliotecas do SDK");
        bibliotecas(arq, &destino.join("bibliotecas").join(arq.to_string()))?;
    }
    println!("==> O programa upaon-sdk");
    executar(cargo().args(["build", "--quiet", "--release", "--package", "upaon-sdk"]))?;
    let exe = format!("upaon-sdk{}", std::env::consts::EXE_SUFFIX);
    let bin = destino.join("bin");
    fs::create_dir_all(&bin).map_err(|e| format!("criando {}: {e}", bin.display()))?;
    copiar(
        &caminhos::raiz().join("target").join("release").join(&exe),
        &bin.join(&exe),
    )?;
    let rust = versao_do_rust()?;
    gravar(
        &destino.join("sdk.toml"),
        format!(
            "# O SDK do Upaon. O upaon-sdk acha a pasta por este arquivo.\nversao = \"{VERSAO}\"\nrust = \"{rust}\"\n"
        )
        .as_bytes(),
    )?;
    copiar(
        &caminhos::raiz()
            .join("ferramentas")
            .join("sdk")
            .join("LEIA.md"),
        &destino.join("LEIA.md"),
    )?;
    let arquivo = empacotar(&destino)?;
    println!("SDK pronto: {} ({})", destino.display(), arquivo.display());
    Ok(destino)
}

/// Compila a `libtela` (e o que ela usa) para a arquitetura e copia as
/// bibliotecas e o roteiro do ligador para `destino`.
fn bibliotecas(arq: Arq, destino: &Path) -> Result<(), String> {
    fs::create_dir_all(destino).map_err(|e| format!("criando {}: {e}", destino.display()))?;
    let raiz = caminhos::raiz();
    let cargo_home = std::env::var("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".cargo")))
        .unwrap_or_default();
    // As opções do .cargo/config.toml continuam; estas entram depois delas.
    let trocas = format!(
        "target.{}.rustflags=[\"--remap-path-prefix={}=upaon\", \"--remap-path-prefix={}=cargo\"]",
        arq.alvo_nucleo(),
        raiz.display(),
        cargo_home.display()
    );
    let mut cmd = cargo();
    cmd.args([
        "--config",
        &trocas,
        "build",
        "--release",
        "--package",
        "libtela",
        "--target",
        arq.alvo_nucleo(),
        "--message-format=json-render-diagnostics",
    ])
    .env("CARGO_TARGET_DIR", raiz.join("target").join("sdk"))
    .env("CARGO_PROFILE_RELEASE_DEBUG", "0")
    .stdout(std::process::Stdio::piped());
    let saida = cmd
        .output()
        .map_err(|e| format!("compilando as bibliotecas do SDK: {e}"))?;
    if !saida.status.success() {
        return Err(format!("as bibliotecas do SDK para {arq} não compilaram"));
    }
    let mut copiadas = 0;
    for linha in String::from_utf8_lossy(&saida.stdout).lines() {
        if !linha.contains("\"reason\":\"compiler-artifact\"") {
            continue;
        }
        for rlib in arquivos_rlib(linha) {
            let origem = PathBuf::from(&rlib);
            let nome = origem.file_name().ok_or("rlib sem nome")?;
            copiar(&origem, &destino.join(nome))?;
            copiadas += 1;
        }
    }
    if copiadas == 0 {
        return Err(format!("nenhuma biblioteca do SDK saiu para {arq}"));
    }
    copiar(
        &raiz
            .join("libs")
            .join("libupaon")
            .join(format!("programa-{arq}.ld")),
        &destino.join("programa.ld"),
    )
}

/// Os caminhos `.rlib` da lista `"filenames":[...]` de uma linha do cargo.
fn arquivos_rlib(linha: &str) -> Vec<String> {
    let Some(comeco) = linha.find("\"filenames\":[") else {
        return Vec::new();
    };
    let resto = &linha[comeco + "\"filenames\":[".len()..];
    let lista = &resto[..resto.find(']').unwrap_or(resto.len())];
    lista
        .split(',')
        .map(|s| s.trim().trim_matches('"').replace("\\\\", "\\"))
        .filter(|s| s.ends_with(".rlib"))
        .collect()
}

/// O `.tar.gz` do SDK, ao lado da pasta.
fn empacotar(pasta: &Path) -> Result<PathBuf, String> {
    let sistema = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let nome = pasta
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("pasta do SDK sem nome")?;
    let arquivo = pasta.with_file_name(format!("{nome}-{sistema}.tar.gz"));
    let saida =
        fs::File::create(&arquivo).map_err(|e| format!("criando {}: {e}", arquivo.display()))?;
    let gz = flate2::write::GzEncoder::new(saida, flate2::Compression::default());
    let mut tar = tar::Builder::new(gz);
    tar.append_dir_all(nome, pasta)
        .map_err(|e| format!("empacotando o SDK: {e}"))?;
    let mut gz = tar
        .into_inner()
        .map_err(|e| format!("empacotando o SDK: {e}"))?;
    gz.flush().map_err(|e| format!("empacotando o SDK: {e}"))?;
    gz.finish().map_err(|e| format!("empacotando o SDK: {e}"))?;
    Ok(arquivo)
}

/// Cria o `ola-sdk` com o SDK, como um desenvolvedor faria, e guarda os
/// `.upa` dele em [`pasta_externos`].
pub fn app_de_exemplo(sdk: &Path) -> Result<(), String> {
    let nome = crate::qemu::APP_DO_SDK;
    let pasta_app = caminhos::saida().join("sdk-exemplo").join(nome);
    if pasta_app.exists() {
        fs::remove_dir_all(&pasta_app)
            .map_err(|e| format!("limpando {}: {e}", pasta_app.display()))?;
    }
    let upaon_sdk = sdk
        .join("bin")
        .join(format!("upaon-sdk{}", std::env::consts::EXE_SUFFIX));
    // O app fica fora do repositório para o cargo dele não achar o
    // workspace do sistema.
    let fora = std::env::temp_dir().join(format!("upaon-sdk-exemplo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&fora);
    fs::create_dir_all(&fora).map_err(|e| format!("criando {}: {e}", fora.display()))?;
    let app = fora.join(nome);
    println!("==> O app {nome}, criado com o SDK");
    executar(
        Command::new(&upaon_sdk)
            .args(["novo", nome, "--titulo", "Olá SDK"])
            .current_dir(&fora),
    )?;
    executar(Command::new(&upaon_sdk).arg("empacotar").current_dir(&app))?;
    for arq in Arq::TODAS {
        let upa = format!("{nome}-0.1.0-{arq}.upa");
        let pasta = pasta_externos(arq);
        if pasta.exists() {
            fs::remove_dir_all(&pasta).map_err(|e| format!("limpando {}: {e}", pasta.display()))?;
        }
        fs::create_dir_all(&pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
        copiar(
            &app.join("target").join("upaon").join(&upa),
            &pasta.join(&upa),
        )?;
    }
    // Uma cópia do projeto, para olhar depois (sem o target).
    fs::create_dir_all(&pasta_app).map_err(|e| format!("criando {}: {e}", pasta_app.display()))?;
    for arquivo in [
        "Cargo.toml",
        "upaon.toml",
        "rust-toolchain.toml",
        "src/main.rs",
    ] {
        let destino = pasta_app.join(arquivo);
        if let Some(pai) = destino.parent() {
            fs::create_dir_all(pai).map_err(|e| format!("criando {}: {e}", pai.display()))?;
        }
        copiar(&app.join(arquivo), &destino)?;
    }
    let _ = fs::remove_dir_all(&fora);
    Ok(())
}

fn copiar(de: &Path, para: &Path) -> Result<(), String> {
    fs::copy(de, para)
        .map(|_| ())
        .map_err(|e| format!("copiando {} para {}: {e}", de.display(), para.display()))
}

fn gravar(caminho: &Path, dados: &[u8]) -> Result<(), String> {
    fs::write(caminho, dados).map_err(|e| format!("gravando {}: {e}", caminho.display()))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_as_rlib_da_linha_do_cargo() {
        let linha = r#"{"reason":"compiler-artifact","filenames":["/a/libx-1.rlib","/a/libx-1.rmeta"],"fresh":true}"#;
        assert_eq!(arquivos_rlib(linha), vec!["/a/libx-1.rlib".to_string()]);
        assert!(arquivos_rlib(r#"{"reason":"build-script-executed"}"#).is_empty());
    }

    #[test]
    fn le_a_versao_do_rust() {
        assert!(versao_do_rust().unwrap().starts_with("1."));
    }
}
