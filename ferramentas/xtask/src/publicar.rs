//! `cargo xtask publicar`: o repositório de verdade, para o GitHub Pages.
//!
//! Usa as chaves de verdade em vez das de desenvolvimento:
//!
//! - `pacotes/chaves/raiz.publica`: a chave raiz pública (vai gravada no
//!   `upa`). A secreta fica fora do computador e do GitHub, com o dono.
//! - `pacotes/chaves/chaves.toml` e `chaves.toml.sig`: a lista de chaves de
//!   publicação, assinada pela raiz no computador do dono
//!   (`upa-assinar assinar raiz.chave chaves.toml`).
//! - `UPAON_CHAVE_PUBLICACAO` (variável de ambiente, um segredo do GitHub
//!   Actions): a chave de publicação secreta, que assina o índice.
//!
//! Grava em `target/upaon/publicado/`:
//!
//! - `<arq>/`: `chaves.toml`, `chaves.sig`, `indice.toml`, `indice.sig` e os
//!   `.upa` (o `upa` lê de `https://<site>/<arq>`);
//! - `imagens/`: a imagem do Desktop (`upaon-desktop-x86_64.iso`), a de
//!   teste no QEMU aarch64 (`upaon-qemu-aarch64.iso`), o `SHA256SUMS` e o
//!   `SHA256SUMS.sig`;
//! - `index.html`: a página de baixar, separada por edição.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use libupa::assinatura;

use crate::arq::Arq;
use crate::{caminhos, imagem, pacotes, programas};

/// O endereço do site (GitHub Pages) onde o repositório é publicado.
pub const SITE: &str = "https://rayandiniz.github.io/upaon-os";

/// Se esta compilação é a de publicação (com as chaves de verdade).
static PUBLICANDO: AtomicBool = AtomicBool::new(false);

pub fn publicando() -> bool {
    PUBLICANDO.load(Ordering::Relaxed)
}

fn pasta_chaves() -> PathBuf {
    caminhos::raiz().join("pacotes").join("chaves")
}

fn ler(caminho: &Path) -> Result<String, String> {
    fs::read_to_string(caminho).map_err(|e| {
        format!(
            "lendo {}: {e} (veja pacotes/chaves/LEIA.md)",
            caminho.display()
        )
    })
}

/// A chave raiz pública de verdade, em hexadecimal.
pub fn chave_raiz() -> Result<String, String> {
    let texto = ler(&pasta_chaves().join("raiz.publica"))?;
    let texto = texto.trim();
    assinatura::ler_chave(texto)
        .ok_or("pacotes/chaves/raiz.publica não tem uma chave pública válida")?;
    Ok(texto.to_string())
}

/// A lista de chaves assinada (`chaves.toml`, `chaves.toml.sig`).
pub fn lista_de_chaves() -> Result<(String, String), String> {
    Ok((
        ler(&pasta_chaves().join("chaves.toml"))?,
        ler(&pasta_chaves().join("chaves.toml.sig"))?,
    ))
}

/// A chave de publicação secreta, da variável de ambiente.
pub fn chave_publicacao() -> Result<[u8; 32], String> {
    let texto = std::env::var("UPAON_CHAVE_PUBLICACAO")
        .map_err(|_| "falta a variável UPAON_CHAVE_PUBLICACAO (a chave de publicação secreta)")?;
    libupa::de_hex(texto.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| "UPAON_CHAVE_PUBLICACAO não é uma chave válida".to_string())
}

/// O `repositorio.toml` das imagens publicadas: o repositório do site.
pub fn repositorio_toml() -> String {
    format!(
        "# De onde o upa baixa os pacotes (ver o comando upa repositorio).\nendereco = \"{SITE}/{{arquitetura}}\"\n"
    )
}

pub fn publicar() -> Result<(), String> {
    PUBLICANDO.store(true, Ordering::Relaxed);
    // Confere as chaves antes de compilar qualquer coisa.
    let raiz = chave_raiz()?;
    let (chaves, chaves_sig) = lista_de_chaves()?;
    let publicacao = chave_publicacao()?;
    let raiz_bytes = assinatura::ler_chave(&raiz).expect("conferida acima");
    let lista = assinatura::ler_chaves(&chaves).map_err(|e| format!("chaves.toml: {e}"))?;
    if !assinatura::confere(&raiz_bytes, chaves.as_bytes(), &chaves_sig) {
        return Err(
            "chaves.toml.sig não é da chave raiz de raiz.publica: assine chaves.toml de novo"
                .into(),
        );
    }
    let minha = upa_assinar::publica(&publicacao);
    if !lista.iter().any(|c| c.publica == minha) {
        return Err(
            "a chave de UPAON_CHAVE_PUBLICACAO não está em chaves.toml: junte a pública dela à lista e assine de novo"
                .into(),
        );
    }

    let saida = caminhos::saida().join("publicado");
    if saida.exists() {
        fs::remove_dir_all(&saida).map_err(|e| format!("limpando {}: {e}", saida.display()))?;
    }
    let imagens = saida.join("imagens");
    fs::create_dir_all(&imagens).map_err(|e| e.to_string())?;
    let versao = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let mut somas = String::new();
    for arq in Arq::TODAS {
        let iso = imagem::gerar(arq, true)?;
        let nome = imagem::nome_publicado(arq);
        let dados = fs::read(&iso).map_err(|e| format!("lendo {}: {e}", iso.display()))?;
        somas.push_str(&format!("{}  {nome}\n", libupa::sha256(&dados)));
        fs::write(imagens.join(&nome), &dados).map_err(|e| e.to_string())?;
        pacotes::publicar_com_chaves(
            arq,
            &programas::pasta_compilados(arq, true),
            &saida.join(arq.to_string()),
            versao,
            &publicacao,
            &chaves,
            &chaves_sig,
        )?;
    }
    fs::write(imagens.join("SHA256SUMS"), &somas).map_err(|e| e.to_string())?;
    fs::write(
        imagens.join("SHA256SUMS.sig"),
        upa_assinar::assinar(&publicacao, somas.as_bytes()),
    )
    .map_err(|e| e.to_string())?;
    fs::write(saida.join("index.html"), pagina(versao, &raiz)).map_err(|e| e.to_string())?;
    fs::write(saida.join(".nojekyll"), "").map_err(|e| e.to_string())?;
    println!("Publicação pronta em {} (índice {versao})", saida.display());
    Ok(())
}

/// A página de baixar, separada por edição.
fn pagina(versao: u64, raiz: &str) -> String {
    let linha = |edicao: &str, aparelho: &str, arquivo: Option<&str>, etapa: &str| match arquivo {
        Some(a) => format!(
            "<tr><td>{edicao}</td><td>{aparelho}</td><td><a href=\"imagens/{a}\">{a}</a></td></tr>\n"
        ),
        None => format!("<tr><td>{edicao}</td><td>{aparelho}</td><td>chega na {etapa}</td></tr>\n"),
    };
    let mut tabela = String::new();
    tabela += &linha(
        "Desktop (primeiros passos)",
        "PC ou notebook com UEFI (pendrive), VirtualBox e QEMU x86_64",
        Some("upaon-desktop-x86_64.iso"),
        "",
    );
    tabela += &linha(
        "Teste no QEMU",
        "QEMU aarch64 com UEFI",
        Some("upaon-qemu-aarch64.iso"),
        "",
    );
    tabela += &linha(
        "Desktop completo",
        "PC ou notebook, com a área de trabalho",
        None,
        "Etapa 12",
    );
    tabela += &linha("Móvel", "PinePhone (cartão microSD)", None, "Etapa 13");
    tabela += &linha("Tablet", "PineTab 2 (cartão microSD)", None, "Etapa 14");
    tabela += &linha("TV", "Raspberry Pi 4 ou 5 (cartão SD)", None, "Etapa 16");
    tabela += &linha("Relógio", "QEMU com tela pequena", None, "Etapa 17");
    format!(
        r#"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Upaon: baixar</title>
<style>
body {{ font-family: system-ui, sans-serif; max-width: 52rem; margin: 2rem auto; padding: 0 1rem; line-height: 1.5; }}
table {{ border-collapse: collapse; width: 100%; }}
td, th {{ border-bottom: 1px solid #ccc; padding: .4rem; text-align: left; }}
code {{ word-break: break-all; }}
</style>
</head>
<body>
<h1>Upaon</h1>
<p>O sistema operacional da ZinidTech, escrito do zero em Rust. Projeto de estudo.
Código em <a href="https://github.com/RayanDiniz/upaon-os">github.com/RayanDiniz/upaon-os</a>.</p>
<h2>Baixar</h2>
<table>
<tr><th>Edição</th><th>Aparelho</th><th>Imagem</th></tr>
{tabela}</table>
<p>As somas SHA-256 estão em <a href="imagens/SHA256SUMS">SHA256SUMS</a>, assinadas com a chave de
publicação em <a href="imagens/SHA256SUMS.sig">SHA256SUMS.sig</a>. A chave raiz pública é
<code>{raiz}</code>.</p>
<p>As imagens ligam no QEMU com firmware UEFI (o OVMF no x86_64, o AAVMF no aarch64), de
preferência com <code>-device virtio-rng-pci</code> e uma placa de rede virtio. A imagem de teste
entra com a conta <code>upaon</code>, senha <code>upaon</code>.</p>
<h2>Repositório de pacotes</h2>
<p>O <code>upa</code> das imagens daqui já aponta para este repositório:
<code>{SITE}/{{arquitetura}}</code> (índice {versao}). Cada pacote é conferido pela assinatura e
pelo SHA-256 antes de entrar no sistema.</p>
</body>
</html>
"#
    )
}
