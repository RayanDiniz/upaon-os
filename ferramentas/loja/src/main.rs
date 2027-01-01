//! `upaon-loja`: publica na loja de apps do Upaon.
//!
//! ```text
//! upaon-loja conta <loja> <nome> <chave-pública>
//! upaon-loja publicar <loja> <envio> --sistema <indice.toml> --chave <loja.chave>
//!                     --chaves <chaves.toml> --chaves-sig <chaves.sig>
//! upaon-loja tirar <loja> <app> [motivo] --chave ... --chaves ... --chaves-sig ...
//! upaon-loja lista-de-chaves <loja.chave>
//! upaon-loja falhas-do-rustsec <advisory-db> <falhas.toml>
//! ```
//!
//! `<loja>` é a pasta da loja; `<envio>` é o repositório que o
//! `upaon-sdk empacotar` monta (`target/upaon/repositorio/`). A lista de
//! chaves da loja (`lista-de-chaves`) é assinada uma vez pela chave raiz
//! do Upaon com o `upa-assinar`.

use std::path::PathBuf;
use std::process::ExitCode;

use upaon_loja::{Assinatura, Loja};

const AJUDA: &str = "\
Uso:
  upaon-loja conta <loja> <nome> <chave-pública>   cria a conta de um desenvolvedor (grátis)
  upaon-loja publicar <loja> <envio> OPÇÕES        confere o envio e publica os apps dele
  upaon-loja tirar <loja> <app> [motivo] OPÇÕES    tira um app do ar
  upaon-loja lista-de-chaves <loja.chave>          a lista de chaves da loja, para a raiz assinar
  upaon-loja falhas-do-rustsec <banco> <saida>     a lista de falhas conhecidas a partir de uma
                                                   cópia do banco do RustSec (advisory-db)

Opções de publicar e tirar:
  --chave <arquivo>        a chave secreta da loja
  --chaves <arquivo>       a lista de chaves da loja (chaves.toml)
  --chaves-sig <arquivo>   a assinatura dela pela chave raiz
  --sistema <indice.toml>  (publicar) o índice do sistema: os nomes que um app não pode ter";

fn main() -> ExitCode {
    match executar() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("upaon-loja: {e}");
            ExitCode::FAILURE
        }
    }
}

fn executar() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut soltos = Vec::new();
    let mut opcoes = std::collections::BTreeMap::new();
    let mut i = 0;
    while i < args.len() {
        if let Some(nome) = args[i].strip_prefix("--") {
            let valor = args
                .get(i + 1)
                .ok_or(format!("falta o valor de --{nome}"))?;
            opcoes.insert(nome.to_string(), valor.clone());
            i += 2;
        } else {
            soltos.push(args[i].as_str());
            i += 1;
        }
    }
    let arquivo = |nome: &str| -> Result<PathBuf, String> {
        opcoes
            .get(nome)
            .map(PathBuf::from)
            .ok_or(format!("falta --{nome}"))
    };
    let ler = |nome: &str| -> Result<String, String> {
        let caminho = arquivo(nome)?;
        std::fs::read_to_string(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))
    };
    let assinatura = || -> Result<Assinatura, String> {
        Ok(Assinatura {
            chave: upa_assinar::ler_chave(&arquivo("chave")?)?,
            lista: ler("chaves")?,
            lista_sig: ler("chaves-sig")?,
        })
    };
    match soltos.as_slice() {
        ["conta", loja, nome, chave] => {
            let chave = libupa::assinatura::ler_chave(chave)
                .ok_or("a chave pública tem 64 dígitos hexadecimais (a do upaon-sdk chave)")?;
            Loja::abrir(loja.as_ref())?.criar_conta(nome, &chave)?;
            println!("Conta {nome} criada.");
            Ok(())
        }
        ["publicar", loja, envio] => {
            let sistema = upaon_loja::nomes_do_indice(&arquivo("sistema")?)?;
            let (conta, linhas) =
                Loja::abrir(loja.as_ref())?.publicar(envio.as_ref(), &sistema, &assinatura()?)?;
            println!("Publicado pela conta {conta}:");
            for linha in linhas {
                println!("  {linha}");
            }
            Ok(())
        }
        ["tirar", loja, app, motivo @ ..] => {
            let motivo = if motivo.is_empty() {
                "tirado pela ZinidTech".to_string()
            } else {
                motivo.join(" ")
            };
            Loja::abrir(loja.as_ref())?.tirar(app, &motivo, &assinatura()?)?;
            println!("{app} saiu da loja.");
            Ok(())
        }
        ["lista-de-chaves", chave] => {
            let semente = upa_assinar::ler_chave(chave.as_ref())?;
            print!(
                "{}",
                upaon_loja::lista_de_chaves(&upa_assinar::publica(&semente))
            );
            Ok(())
        }
        ["falhas-do-rustsec", banco, saida] => {
            let versao = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_secs();
            let (falhas, ruins) = upaon_loja::rustsec::ler_banco(banco.as_ref(), versao)?;
            std::fs::write(saida, falhas.texto()).map_err(|e| format!("gravando {saida}: {e}"))?;
            println!(
                "Lista de falhas {versao}: {} falha(s) em {saida}.",
                falhas.lista.len()
            );
            if ruins > 0 {
                println!("Aviso: {ruins} aviso(s) do banco não deu para ler.");
            }
            Ok(())
        }
        _ => {
            println!("{AJUDA}");
            Ok(())
        }
    }
}
