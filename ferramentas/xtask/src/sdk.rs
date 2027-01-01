//! `cargo xtask sdk`: monta o SDK do Upaon em
//! `target/upaon/sdk/upaon-sdk-<versão>/` e o arquivo
//! `upaon-sdk-<versão>-<sistema>.tar.gz` para baixar (Etapa 15).
//!
//! ```text
//! upaon-sdk-0.12.0/
//! ├── sdk.toml                    a versão do SDK e a do Rust
//! ├── LEIA.md
//! ├── bin/upaon-sdk
//! ├── imagens/<arq>/              a ISO e o repositório do sistema, para o
//! │                               emulador (só no `cargo xtask sdk`)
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
//! O `testar` também cria um app com o SDK (`ola-sdk`), assinado com uma
//! chave de desenvolvedor do teste, e monta o disco do desenvolvedor
//! (`target/upaon/desenvolvedor.img`), que o QEMU liga como o emulador do
//! SDK liga. Com o modo desenvolvedor ligado, o `farol` instala o app.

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

/// O disco do desenvolvedor do teste (`upaon-dev`), com o repositório do
/// app que o teste cria com o SDK, nas duas arquiteturas.
pub fn disco_do_desenvolvedor() -> PathBuf {
    caminhos::saida().join("desenvolvedor.img")
}

/// A chave do desenvolvedor do teste (fora do git, como as outras).
fn arquivo_da_chave() -> PathBuf {
    caminhos::saida().join("chaves").join("desenvolvedor.chave")
}

/// O nome com que o teste assina o app.
const NOME_DO_TESTE: &str = "teste-do-sdk";

/// O nome e a chave pública do desenvolvedor do teste.
pub fn chave_do_teste() -> Result<(String, String), String> {
    let semente = upa_assinar::ler_ou_criar(&arquivo_da_chave())?;
    Ok((
        NOME_DO_TESTE.into(),
        libupa::hex(&upa_assinar::publica(&semente)),
    ))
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

/// Monta o SDK e devolve a pasta. Com `imagens`, também as imagens do
/// emulador (a ISO e o repositório de cada arquitetura), que o `testar`
/// não precisa.
pub fn gerar(imagens: bool) -> Result<PathBuf, String> {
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
    if imagens {
        // A loja do teste não vai para as imagens do emulador.
        let _ = fs::remove_dir_all(crate::pacotes::pasta_da_loja());
        let _ = fs::remove_dir_all(crate::pacotes::pasta_da_loja_corrigida());
        for arq in Arq::TODAS {
            println!("==> [{arq}] Imagens do emulador");
            let iso = crate::imagem::gerar(arq, false)?;
            let pasta = destino.join("imagens").join(arq.to_string());
            fs::create_dir_all(&pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
            copiar(&iso, &pasta.join("upaon.iso"))?;
            copiar(
                &crate::pacotes::repositorio(arq),
                &pasta.join("repositorio.img"),
            )?;
        }
    }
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

/// O programa `upaon-sdk` do SDK em `sdk`.
fn upaon_sdk(sdk: &Path) -> PathBuf {
    sdk.join("bin")
        .join(format!("upaon-sdk{}", std::env::consts::EXE_SUFFIX))
}

/// Cria o app de teste `nome` com o SDK, como um desenvolvedor faria, numa
/// pasta fora do repositório (para o cargo dele não achar o workspace do
/// sistema), e empacota com a chave em `chave`. O app usa a internet com a
/// permissão da pessoa (o `main.rs` de `ferramentas/xtask/ola-sdk/`).
/// Devolve a pasta do app.
fn criar_app_de_teste(
    sdk: &Path,
    nome: &str,
    titulo: &str,
    chave: &Path,
    nome_da_chave: &str,
) -> Result<PathBuf, String> {
    let fora = std::env::temp_dir().join(format!("upaon-sdk-{nome}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&fora);
    fs::create_dir_all(&fora).map_err(|e| format!("criando {}: {e}", fora.display()))?;
    let app = fora.join(nome);
    println!("==> O app {nome}, criado com o SDK");
    executar(
        Command::new(upaon_sdk(sdk))
            .args(["novo", nome, "--titulo", titulo])
            .current_dir(&fora),
    )?;
    let codigo = include_str!("../ola-sdk/main.rs").replace("@nome@", nome);
    fs::write(app.join("src").join("main.rs"), codigo)
        .map_err(|e| format!("escrevendo o main.rs de {nome}: {e}"))?;
    let upaon_toml = app.join("upaon.toml");
    let texto = fs::read_to_string(&upaon_toml)
        .map_err(|e| format!("lendo {}: {e}", upaon_toml.display()))?
        .replace("# permissoes = [\"rede\"]", "permissoes = [\"rede\"]");
    if !texto.contains("\npermissoes = [\"rede\"]") {
        return Err("o upaon.toml do modelo não tem a linha das permissões".into());
    }
    fs::write(&upaon_toml, texto)
        .map_err(|e| format!("escrevendo {}: {e}", upaon_toml.display()))?;
    empacotar_app(sdk, &app, chave, nome_da_chave)?;
    Ok(app)
}

fn empacotar_app(sdk: &Path, app: &Path, chave: &Path, nome_da_chave: &str) -> Result<(), String> {
    executar(
        Command::new(upaon_sdk(sdk))
            .arg("empacotar")
            .env("UPAON_SDK_CHAVE", chave)
            .env("UPAON_SDK_NOME", nome_da_chave)
            .current_dir(app),
    )
}

/// A biblioteca que o `ola-loja` usa, para o teste das falhas conhecidas:
/// um crate vazio ao lado do app, na versão `versao`, e a dependência no
/// `Cargo.toml` do app (que vai para o `Cargo.lock` e para o manifesto).
fn usar_biblioteca_de_teste(app: &Path, versao: &str) -> Result<(), String> {
    let nome = crate::pacotes::BIBLIOTECA_DE_TESTE;
    let pasta = app
        .parent()
        .ok_or("o app não tem pasta de cima")?
        .join(nome);
    fs::create_dir_all(pasta.join("src"))
        .map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    gravar(
        &pasta.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{nome}\"\nversion = \"{versao}\"\nedition = \"2024\"\npublish = false\n\n[lib]\ntest = false\nbench = false\n"
        )
        .as_bytes(),
    )?;
    gravar(
        &pasta.join("src").join("lib.rs"),
        b"//! Uma biblioteca vazia, para o teste das falhas conhecidas.\n#![no_std]\n",
    )?;
    let cargo_toml = app.join("Cargo.toml");
    let texto = fs::read_to_string(&cargo_toml)
        .map_err(|e| format!("lendo {}: {e}", cargo_toml.display()))?;
    if !texto.contains(&format!("\n{nome} = ")) {
        gravar(
            &cargo_toml,
            format!("{texto}\n[dependencies]\n{nome} = {{ path = \"../{nome}\" }}\n").as_bytes(),
        )?;
    }
    Ok(())
}

/// Cria o `ola-sdk` com o SDK e monta o disco do desenvolvedor com o
/// repositório dele, assinado com a chave do teste
/// ([`disco_do_desenvolvedor`]).
pub fn app_de_exemplo(sdk: &Path) -> Result<(), String> {
    let nome = crate::qemu::APP_DO_SDK;
    let pasta_app = caminhos::saida().join("sdk-exemplo").join(nome);
    if pasta_app.exists() {
        fs::remove_dir_all(&pasta_app)
            .map_err(|e| format!("limpando {}: {e}", pasta_app.display()))?;
    }
    chave_do_teste()?;
    let app = criar_app_de_teste(sdk, nome, "Olá SDK", &arquivo_da_chave(), NOME_DO_TESTE)?;
    let mut no_disco = Vec::new();
    for arq in Arq::TODAS {
        let repositorio = app
            .join("target")
            .join("upaon")
            .join("repositorio")
            .join(arq.to_string());
        let mut nomes: Vec<String> = fs::read_dir(&repositorio)
            .map_err(|e| format!("lendo {}: {e}", repositorio.display()))?
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        nomes.sort();
        for arquivo in nomes {
            let dados = fs::read(repositorio.join(&arquivo))
                .map_err(|e| format!("lendo {arquivo}: {e}"))?;
            no_disco.push((format!("{arq}/{arquivo}"), dados));
        }
    }
    let total: usize = no_disco.iter().map(|(_, d)| d.len()).sum();
    let mib = (total * 2 / (1024 * 1024) + 4).clamp(4, 128);
    gravar(
        &disco_do_desenvolvedor(),
        &crate::ext2::criar_com(mib, "upaon-dev", &no_disco)?,
    )?;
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
    if let Some(fora) = app.parent() {
        let _ = fs::remove_dir_all(fora);
    }
    Ok(())
}

/// O app que o teste publica na loja e instala pelo app Loja.
pub const APP_DA_LOJA: &str = "ola-loja";

/// A conta da loja do teste.
const CONTA_DA_LOJA: &str = "teste-da-loja";

/// A loja do teste (Etapa 15): uma conta nova, o `ola-loja` criado com o
/// SDK e assinado pela chave dessa conta, e a curadoria automática da
/// `upaon-loja`, que publica em `target/upaon/loja/`. O disco do
/// repositório leva a loja em `loja/<arquitetura>/`, ao lado do sistema.
pub fn loja_de_teste(sdk: &Path) -> Result<(), String> {
    let chave = caminhos::saida().join("chaves").join("conta-da-loja.chave");
    let semente = upa_assinar::ler_ou_criar(&chave)?;
    let app = criar_app_de_teste(sdk, APP_DA_LOJA, "Olá Loja", &chave, CONTA_DA_LOJA)?;
    // Com a biblioteca do teste das falhas, na versão que vai ter falha.
    usar_biblioteca_de_teste(&app, "0.1.0")?;
    empacotar_app(sdk, &app, &chave, CONTA_DA_LOJA)?;
    println!("==> A loja do teste: a conta {CONTA_DA_LOJA} publica o {APP_DA_LOJA}");
    let pasta = crate::pacotes::pasta_da_loja();
    let _ = fs::remove_dir_all(&pasta);
    let mut loja = upaon_loja::Loja::abrir(&pasta)?;
    loja.criar_conta(CONTA_DA_LOJA, &upa_assinar::publica(&semente))?;
    let (_, publicados) = loja.publicar(
        &app.join("target").join("upaon").join("repositorio"),
        &crate::pacotes::nomes_do_sistema()?,
        &crate::pacotes::assinatura_da_loja()?,
    )?;
    for linha in publicados {
        println!("  publicado: {linha}");
    }
    // A loja do repositório atualizado (partida 3): já conhece a falha na
    // biblioteca do teste, recusa o ola-loja 0.1.0 e aceita o 0.2.0,
    // recompilado com a biblioteca corrigida.
    let corrigida = crate::pacotes::pasta_da_loja_corrigida();
    let _ = fs::remove_dir_all(&corrigida);
    fs::create_dir_all(&corrigida).map_err(|e| format!("criando {}: {e}", corrigida.display()))?;
    gravar(
        &corrigida.join("falhas.toml"),
        crate::pacotes::falhas_de_teste().as_bytes(),
    )?;
    let mut loja = upaon_loja::Loja::abrir(&corrigida)?;
    loja.criar_conta(CONTA_DA_LOJA, &upa_assinar::publica(&semente))?;
    let envio = app.join("target").join("upaon").join("repositorio");
    let sistema = crate::pacotes::nomes_do_sistema()?;
    let assinatura = crate::pacotes::assinatura_da_loja()?;
    match loja.publicar(&envio, &sistema, &assinatura) {
        Err(e) if e.contains(crate::pacotes::BIBLIOTECA_DE_TESTE) => {
            println!("  recusado pela falha conhecida: {e}");
        }
        outro => {
            return Err(format!(
                "a curadoria devia recusar o {APP_DA_LOJA} com a biblioteca com falha: {outro:?}"
            ));
        }
    }
    let upaon_toml = app.join("upaon.toml");
    let texto = fs::read_to_string(&upaon_toml)
        .map_err(|e| format!("lendo {}: {e}", upaon_toml.display()))?;
    gravar(
        &upaon_toml,
        texto
            .replace("versao = \"0.1.0\"", "versao = \"0.2.0\"")
            .as_bytes(),
    )?;
    usar_biblioteca_de_teste(&app, "0.1.1")?;
    empacotar_app(sdk, &app, &chave, CONTA_DA_LOJA)?;
    for linha in loja.publicar(&envio, &sistema, &assinatura)?.1 {
        println!("  publicado na loja corrigida: {linha}");
    }
    if let Some(fora) = app.parent() {
        let _ = fs::remove_dir_all(fora);
    }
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
