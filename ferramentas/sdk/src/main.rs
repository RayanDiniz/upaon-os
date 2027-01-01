//! `upaon-sdk`: o kit para criar apps do Upaon fora do repositório do
//! sistema (Etapa 15).
//!
//! ```text
//! upaon-sdk novo meu-app          # cria a pasta meu-app/ com o modelo
//! cd meu-app
//! upaon-sdk compilar              # compila para aarch64 e x86_64
//! upaon-sdk empacotar             # gera os .upa em target/upaon/
//! ```
//!
//! As bibliotecas do Upaon (a `libupaon`, a `libtela` e as que elas usam)
//! vêm já compiladas no SDK, em `bibliotecas/<arquitetura>/`, junto com o
//! roteiro do ligador dos programas. O código delas fica com a ZinidTech
//! (decisão do Rayan em 31/12/2026). Por isso o SDK só funciona com a mesma
//! versão do Rust com que as bibliotecas foram compiladas: o `novo` grava
//! essa versão no `rust-toolchain.toml` do app.
//!
//! O SDK é a pasta onde está o `bin/upaon-sdk`, ou a da variável
//! `UPAON_SDK`.

mod emulador;
mod sdk;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sdk::{Arq, Sdk};

const AJUDA: &str = "\
Uso: upaon-sdk <comando> [opções]

Comandos:
  novo <pasta> [--titulo \"Título\"]
              Cria um app novo na pasta, com o modelo do SDK (uma janela com
              um botão). O nome da pasta é o nome do pacote.
  compilar [--arq aarch64|x86_64] [--release]
              Compila o app da pasta atual (as duas arquiteturas, se nenhuma
              for escolhida).
  empacotar [--arq aarch64|x86_64]
              Compila em modo release e gera os pacotes .upa em
              target/upaon/, prontos para o upa instalar.
  emular [--edicao desktop|movel] [--arq aarch64|x86_64] [--novo]
              Empacota e liga o Upaon no QEMU com o app instalado (o modo
              desenvolvedor vem ligado). Padrão: celular, x86_64. --novo
              começa com o disco de dados vazio.
  chave       Mostra a chave do desenvolvedor, que assina os pacotes (para o
              elevar upa desenvolvedor confiar num aparelho de verdade).
  versao      Mostra a versão do SDK e a do Rust que ele pede.
  ajuda       Mostra esta mensagem.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match executar(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            eprintln!("upaon-sdk: {erro}");
            ExitCode::FAILURE
        }
    }
}

/// As opções que vêm depois do comando.
#[derive(Debug, Default, PartialEq)]
struct Opcoes {
    arq: Option<Arq>,
    release: bool,
    titulo: Option<String>,
    edicao: Option<emulador::Edicao>,
    novo: bool,
    serial: Option<String>,
    porta: Option<u16>,
    livres: Vec<String>,
}

fn ler_opcoes(args: &[String]) -> Result<Opcoes, String> {
    let mut o = Opcoes::default();
    let mut i = 0;
    while i < args.len() {
        let valor = |i: usize| {
            args.get(i + 1)
                .cloned()
                .ok_or(format!("faltou o valor de {}", args[i]))
        };
        match args[i].as_str() {
            "--release" => o.release = true,
            "--arq" => {
                let nome = valor(i)?;
                o.arq = Some(Arq::de_nome(&nome).ok_or(format!(
                    "arquitetura desconhecida: {nome} (use aarch64 ou x86_64)"
                ))?);
                i += 1;
            }
            "--titulo" => {
                o.titulo = Some(valor(i)?);
                i += 1;
            }
            "--edicao" => {
                let nome = valor(i)?;
                o.edicao = Some(emulador::Edicao::de_nome(&nome).ok_or(format!(
                    "edição desconhecida: {nome} (use desktop ou movel)"
                ))?);
                i += 1;
            }
            "--novo" => o.novo = true,
            "--serial" => {
                o.serial = Some(valor(i)?);
                i += 1;
            }
            "--porta" => {
                let texto = valor(i)?;
                o.porta = Some(
                    texto
                        .parse()
                        .map_err(|_| format!("porta inválida: {texto}"))?,
                );
                i += 1;
            }
            outro if outro.starts_with("--") => return Err(format!("opção desconhecida: {outro}")),
            livre => o.livres.push(livre.into()),
        }
        i += 1;
    }
    Ok(o)
}

fn executar(args: &[String]) -> Result<(), String> {
    let comando = args.first().map(String::as_str);
    let o = ler_opcoes(args.get(1..).unwrap_or(&[]))?;
    let arqs: Vec<Arq> = o.arq.map(|a| vec![a]).unwrap_or(Arq::TODAS.to_vec());
    match comando {
        Some("novo") => {
            let [pasta] = o.livres.as_slice() else {
                return Err("uso: upaon-sdk novo <pasta> [--titulo \"Título\"]".into());
            };
            let sdk = Sdk::achar()?;
            let pasta = PathBuf::from(pasta);
            let nome = sdk::novo(&sdk, &pasta, o.titulo.as_deref())?;
            println!("App {nome} criado em {}.", pasta.display());
            println!(
                "Para compilar: cd {} && upaon-sdk empacotar",
                pasta.display()
            );
            Ok(())
        }
        Some("compilar") => {
            let sdk = Sdk::achar()?;
            let app = Path::new(".");
            for arq in arqs {
                let programa = sdk::compilar(&sdk, app, arq, o.release)?;
                println!("Compilado: {}", programa.display());
            }
            Ok(())
        }
        Some("empacotar") => {
            let sdk = Sdk::achar()?;
            let app = Path::new(".");
            for arq in arqs {
                let upa = sdk::empacotar(&sdk, app, arq)?;
                println!("Pacote pronto: {}", upa.display());
            }
            Ok(())
        }
        Some("emular") => {
            let sdk = Sdk::achar()?;
            let opcoes = emulador::Opcoes {
                edicao: o.edicao.unwrap_or(emulador::Edicao::Movel),
                arq: o.arq.unwrap_or(Arq::X86_64),
                novo: o.novo,
                serial: o.serial.map(PathBuf::from),
                porta: o.porta.unwrap_or(5555),
            };
            emulador::emular(&sdk, Path::new("."), &opcoes)
        }
        Some("chave") => {
            let chave = sdk::Chave::do_desenvolvedor()?;
            println!("Chave do desenvolvedor \"{}\":", chave.nome);
            println!("  {}", chave.publica_hex());
            println!(
                "Guardada em {} (não compartilhe esse arquivo).",
                chave.caminho.display()
            );
            println!("Para um aparelho aceitar os seus apps de teste:");
            println!(
                "  elevar upa desenvolvedor confiar {} {}",
                chave.nome,
                chave.publica_hex()
            );
            Ok(())
        }
        Some("versao") | Some("--versao") | Some("-V") => {
            let sdk = Sdk::achar()?;
            println!("SDK do Upaon {} (Rust {})", sdk.versao, sdk.rust);
            println!("Em {}", sdk.raiz.display());
            Ok(())
        }
        Some("ajuda") | Some("--ajuda") | Some("-h") | Some("--help") | None => {
            print!("{AJUDA}");
            Ok(())
        }
        Some(outro) => Err(format!("comando desconhecido: {outro}\n\n{AJUDA}")),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(lista: &[&str]) -> Vec<String> {
        lista.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn opcoes() {
        let o = ler_opcoes(&args(&[
            "meu-app", "--titulo", "Meu App", "--arq", "x86_64",
        ]))
        .unwrap();
        assert_eq!(o.livres, vec!["meu-app".to_string()]);
        assert_eq!(o.titulo.as_deref(), Some("Meu App"));
        assert_eq!(o.arq, Some(Arq::X86_64));
        assert!(ler_opcoes(&args(&["--arq", "mips"])).is_err());
        assert!(ler_opcoes(&args(&["--titulo"])).is_err());
        assert!(ler_opcoes(&args(&["--rapido"])).is_err());
    }
}
