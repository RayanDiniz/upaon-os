//! Os certificados do teste do HTTPS, feitos com o `openssl` do computador.
//!
//! Ficam em `target/upaon/tls/` (fora do git), como as chaves de
//! desenvolvimento dos pacotes:
//!
//! - `ac.pem` e `ac.chave`: uma autoridade de teste. A imagem de
//!   desenvolvimento a confia (vai para `/config/certificados/teste.pem`);
//!   a imagem de lançamento (`--release`) não.
//! - `servidor.pem` e `servidor.chave`: o certificado de `10.0.2.2` (o
//!   computador visto de dentro do QEMU), assinado pela autoridade.
//! - `estranho.pem` e `estranho.chave`: um certificado de `10.0.2.2` que
//!   ninguém assinou, para o teste ver o Upaon recusá-lo.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn pasta() -> PathBuf {
    crate::caminhos::saida().join("tls")
}

/// Se o `openssl` existe no computador.
pub fn tem_openssl() -> bool {
    Command::new("openssl")
        .arg("version")
        .output()
        .is_ok_and(|s| s.status.success())
}

fn openssl(pasta: &Path, args: &[&str]) -> Result<(), String> {
    let saida = Command::new("openssl")
        .args(args)
        .current_dir(pasta)
        .output()
        .map_err(|e| format!("não consegui rodar o openssl: {e}"))?;
    if !saida.status.success() {
        return Err(format!(
            "openssl {} falhou: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&saida.stderr)
        ));
    }
    Ok(())
}

/// Cria os certificados que faltam e devolve a pasta.
pub fn preparar() -> Result<PathBuf, String> {
    let pasta = pasta();
    fs::create_dir_all(&pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    let curva = [
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:P-256",
        "-nodes",
    ];
    if !pasta.join("ac.pem").exists() {
        let mut args = vec!["req", "-x509"];
        args.extend(curva);
        args.extend([
            "-keyout",
            "ac.chave",
            "-out",
            "ac.pem",
            "-days",
            "3650",
            "-subj",
            "/CN=Upaon teste (autoridade de desenvolvimento)",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
        ]);
        openssl(&pasta, &args)?;
        let _ = fs::remove_file(pasta.join("servidor.pem"));
    }
    let extensoes =
        "subjectAltName=IP:10.0.2.2\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n";
    fs::write(pasta.join("extensoes.txt"), extensoes).map_err(|e| e.to_string())?;
    if !pasta.join("servidor.pem").exists() {
        let mut args = vec!["req"];
        args.extend(curva);
        args.extend([
            "-keyout",
            "servidor.chave",
            "-out",
            "servidor.csr",
            "-subj",
            "/CN=10.0.2.2",
        ]);
        openssl(&pasta, &args)?;
        openssl(
            &pasta,
            &[
                "x509",
                "-req",
                "-in",
                "servidor.csr",
                "-CA",
                "ac.pem",
                "-CAkey",
                "ac.chave",
                "-CAcreateserial",
                "-out",
                "servidor.pem",
                "-days",
                "825",
                "-extfile",
                "extensoes.txt",
            ],
        )?;
    }
    if !pasta.join("estranho.pem").exists() || !pasta.join("estranho.v2").exists() {
        let mut args = vec!["req", "-x509"];
        args.extend(curva);
        args.extend([
            "-keyout",
            "estranho.chave",
            "-out",
            "estranho.pem",
            "-days",
            "825",
            "-subj",
            "/CN=10.0.2.2",
            "-addext",
            "subjectAltName=IP:10.0.2.2",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
        ]);
        openssl(&pasta, &args)?;
        fs::write(pasta.join("estranho.v2"), "").map_err(|e| e.to_string())?;
    }
    Ok(pasta)
}

/// A autoridade de teste, para a imagem de desenvolvimento. Sem o
/// `openssl`, a imagem sai sem ela (e o teste do HTTPS não roda).
pub fn autoridade_de_teste() -> Result<Option<Vec<u8>>, String> {
    if !tem_openssl() {
        eprintln!("Aviso: sem o openssl, a imagem sai sem a autoridade do teste do HTTPS");
        return Ok(None);
    }
    let pasta = preparar()?;
    fs::read(pasta.join("ac.pem"))
        .map(Some)
        .map_err(|e| format!("lendo ac.pem: {e}"))
}
