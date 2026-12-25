//! `upa-assinar`: as chaves e as assinaturas dos repositórios de pacotes.
//!
//! ```text
//! upa-assinar chave nova <arquivo>          cria uma chave secreta e mostra a pública
//! upa-assinar chave publica <arquivo>       mostra a chave pública
//! upa-assinar assinar <chave> <arquivo>     grava <arquivo>.sig
//! upa-assinar conferir <pública> <arquivo>  confere <arquivo>.sig
//! ```
//!
//! A chave raiz assina só `chaves.toml` (a lista de chaves de publicação);
//! uma chave de publicação assina `indice.toml`. O `cargo xtask empacotar`
//! faz tudo isso sozinho com chaves de desenvolvimento em
//! `target/upaon/chaves/`.

use std::path::Path;
use std::process::ExitCode;

const AJUDA: &str = "\
Uso:
  upa-assinar chave nova <arquivo>          cria uma chave secreta e mostra a pública
  upa-assinar chave publica <arquivo>       mostra a chave pública
  upa-assinar assinar <chave> <arquivo>     grava <arquivo>.sig
  upa-assinar conferir <pública> <arquivo>  confere <arquivo>.sig";

fn executar(args: &[String]) -> Result<(), String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["chave", "nova", arquivo] => {
            let caminho = Path::new(arquivo);
            if caminho.exists() {
                return Err(format!("{arquivo} já existe; não vou trocar uma chave"));
            }
            let chave = upa_assinar::chave_nova()?;
            upa_assinar::gravar_chave(caminho, &chave)?;
            println!("{}", libupa::hex(&upa_assinar::publica(&chave)));
            Ok(())
        }
        ["chave", "publica", arquivo] => {
            let chave = upa_assinar::ler_chave(Path::new(arquivo))?;
            println!("{}", libupa::hex(&upa_assinar::publica(&chave)));
            Ok(())
        }
        ["assinar", chave, arquivo] => {
            let chave = upa_assinar::ler_chave(Path::new(chave))?;
            let dados = std::fs::read(arquivo).map_err(|e| format!("lendo {arquivo}: {e}"))?;
            let sig = format!("{arquivo}.sig");
            std::fs::write(&sig, upa_assinar::assinar(&chave, &dados))
                .map_err(|e| format!("gravando {sig}: {e}"))?;
            println!("Assinado: {sig}");
            Ok(())
        }
        ["conferir", publica, arquivo] => {
            let publica = libupa::assinatura::ler_chave(publica)
                .ok_or("a chave pública precisa ter 32 bytes em hexadecimal")?;
            let dados = std::fs::read(arquivo).map_err(|e| format!("lendo {arquivo}: {e}"))?;
            let sig = std::fs::read_to_string(format!("{arquivo}.sig"))
                .map_err(|e| format!("lendo {arquivo}.sig: {e}"))?;
            if libupa::assinatura::confere(&publica, &dados, &sig) {
                println!("A assinatura confere.");
                Ok(())
            } else {
                Err("a assinatura NÃO confere".into())
            }
        }
        _ => Err(AJUDA.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match executar(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("upa-assinar: {e}");
            ExitCode::FAILURE
        }
    }
}
