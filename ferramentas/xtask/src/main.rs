//! `cargo xtask`: compila o Upaon, monta a imagem de boot e roda no QEMU.

mod arq;
mod caminhos;
mod certificados;
mod comandos;
use upaon_ext2 as ext2;
mod fat;
mod imagem;
mod limine;
mod pacotes;
mod programas;
mod publicar;
mod qemu;
mod qmp;
mod sdk;
mod tar;

use std::process::ExitCode;

use arq::Arq;

const AJUDA: &str = "\
Uso: cargo xtask <comando> [--arq aarch64|x86_64] [--release]

Comandos:
  compilar    Compila o núcleo e os programas e gera target/upaon/upaon-<arq>.iso
              (as duas arquiteturas, se nenhuma for escolhida)
  imagem      O mesmo que compilar
  rodar       Compila e abre o Upaon no QEMU (aarch64, se nenhuma for escolhida)
  testar      Roda os testes e liga o Upaon no QEMU sem janela
              (as duas arquiteturas, se nenhuma for escolhida)
  verificar   Confere a formatação e roda o clippy
  empacotar   Monta os pacotes .upa das receitas (pacotes/receitas), o índice
              assinado e o disco do repositório local
              (target/upaon/repositorio-<arq>.img); o compilar já faz isso
  disco-novo  Apaga o disco de dados do rodar (target/upaon/dados-<arq>.img)
              e cria outro, vazio (o Upaon instala o sistema de novo)
  sdk         Monta o SDK do Upaon em target/upaon/sdk/ (o upaon-sdk, as
              bibliotecas compiladas e as imagens do emulador), para criar
              apps fora do repositório
  publicar    Monta o repositório de verdade e as imagens de teste em
              target/upaon/publicado/, com as chaves de pacotes/chaves/ e a
              variável UPAON_CHAVE_PUBLICACAO (o GitHub Actions faz isso)
  ajuda       Mostra esta mensagem
";

struct Opcoes {
    arq: Option<Arq>,
    release: bool,
}

fn ler_opcoes(args: &[String]) -> Result<Opcoes, String> {
    let mut opcoes = Opcoes {
        arq: None,
        release: false,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--release" => opcoes.release = true,
            "--arq" => {
                let nome = args
                    .get(i + 1)
                    .ok_or("faltou o nome da arquitetura depois de --arq")?;
                opcoes.arq = Some(Arq::de_nome(nome).ok_or(format!(
                    "arquitetura desconhecida: {nome} (use aarch64 ou x86_64)"
                ))?);
                i += 1;
            }
            outro => return Err(format!("opção desconhecida: {outro}")),
        }
        i += 1;
    }
    Ok(opcoes)
}

fn executar(args: &[String]) -> Result<(), String> {
    let comando = args.first().map(String::as_str);
    let opcoes = ler_opcoes(args.get(1..).unwrap_or(&[]))?;
    let escolhidas: Vec<Arq> = opcoes.arq.map(|a| vec![a]).unwrap_or(Arq::TODAS.to_vec());
    match comando {
        Some("compilar") | Some("imagem") => {
            for arq in escolhidas {
                let iso = imagem::gerar(arq, opcoes.release)?;
                println!("Imagem pronta: {}", iso.display());
            }
            Ok(())
        }
        Some("rodar") => {
            let arq = opcoes.arq.unwrap_or(Arq::PADRAO);
            let iso = imagem::gerar(arq, opcoes.release)?;
            qemu::rodar(arq, &iso, &imagem::disco_de_dados(arq)?)
        }
        Some("testar") => comandos::testar(&escolhidas),
        Some("empacotar") => {
            for arq in escolhidas {
                let disco = pacotes::empacotar(arq, opcoes.release)?;
                println!("Repositório pronto: {}", disco.display());
            }
            Ok(())
        }
        Some("disco-novo") => {
            for arq in escolhidas {
                let caminho = imagem::disco_de_dados(arq)?;
                std::fs::remove_file(&caminho)
                    .map_err(|e| format!("apagando {}: {e}", caminho.display()))?;
                imagem::disco_de_dados(arq)?;
            }
            Ok(())
        }
        Some("sdk") => sdk::gerar(true).map(|_| ()),
        Some("verificar") => comandos::verificar(),
        Some("publicar") => publicar::publicar(),
        Some("ajuda") | Some("--ajuda") | Some("-h") | Some("--help") | None => {
            print!("{AJUDA}");
            Ok(())
        }
        Some(outro) => Err(format!("comando desconhecido: {outro}\n\n{AJUDA}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match executar(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            eprintln!("erro: {erro}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(lista: &[&str]) -> Vec<String> {
        lista.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn opcoes_vazias() {
        let o = ler_opcoes(&[]).unwrap();
        assert_eq!(o.arq, None);
        assert!(!o.release);
    }

    #[test]
    fn opcoes_com_arquitetura_e_release() {
        let o = ler_opcoes(&args(&["--arq", "x86_64", "--release"])).unwrap();
        assert_eq!(o.arq, Some(Arq::X86_64));
        assert!(o.release);
    }

    #[test]
    fn opcoes_invalidas() {
        assert!(ler_opcoes(&args(&["--arq"])).is_err());
        assert!(ler_opcoes(&args(&["--arq", "mips"])).is_err());
        assert!(ler_opcoes(&args(&["--rapido"])).is_err());
    }
}
