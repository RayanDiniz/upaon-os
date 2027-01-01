//! O modo desenvolvedor (Etapa 15): instalar apps de teste assinados pela
//! chave de um desenvolvedor, fora do repositório do sistema. Vem
//! desligado; liga pelas Configurações ou com `elevar upa desenvolvedor
//! ligar` (decisão do Rayan em 31/12/2026).
//!
//! `/config/desenvolvedor.toml`:
//!
//! ```toml
//! ligado = true
//!
//! [[chave]]
//! nome = "maria"
//! publica = "3b6a27bc..."
//! ```
//!
//! O `upaon-sdk empacotar` monta um repositório pequeno, assinado pela
//! chave do desenvolvedor (ela assina a lista de chaves e o índice). O
//! `upa desenvolvedor instalar <pasta>` confere a assinatura contra as
//! chaves confiáveis e instala os apps numa geração nova, como qualquer
//! pacote. Um app de desenvolvedor só traz o próprio programa e os próprios
//! dados, e não pode ter o nome de um pacote do sistema.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libupa::assinatura::{self, ChavePublica};
use libupa::manifesto::Conteudo;
use libupaon::arquivos::{self, Arquivo};
use libupaon::imprimirln;

use crate::repositorio::{self, DoDesenvolvedor};
use crate::{R, geracao, instalar};

pub const ARQUIVO: &str = "/config/desenvolvedor.toml";

/// O que está em `/config/desenvolvedor.toml`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub ligado: bool,
    pub chaves: Vec<(String, ChavePublica)>,
}

impl Config {
    pub fn ler() -> Config {
        arquivos::ler_arquivo(ARQUIVO)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .map(|t| Config::interpretar(&t))
            .unwrap_or_default()
    }

    pub fn interpretar(texto: &str) -> Config {
        let Ok(blocos) = libupa::texto::ler(texto) else {
            return Config::default();
        };
        let ligado = blocos[0]
            .valor("ligado")
            .and_then(libupa::texto::Valor::logico)
            .unwrap_or(false);
        let chaves = blocos
            .iter()
            .filter(|b| b.lista && b.nome == "chave")
            .filter_map(|b| {
                Some((
                    String::from(b.texto("nome")?),
                    assinatura::ler_chave(b.texto("publica")?)?,
                ))
            })
            .collect();
        Config { ligado, chaves }
    }

    pub fn texto(&self) -> String {
        let mut t = String::from(
            "# O modo desenvolvedor: instala apps de teste assinados pelas chaves\n# abaixo (veja upa desenvolvedor). Vem desligado.\n",
        );
        t += &format!("ligado = {}\n", self.ligado);
        for (nome, chave) in &self.chaves {
            t += &format!(
                "\n[[chave]]\nnome = {}\npublica = \"{}\"\n",
                libupa::texto::aspas(nome),
                libupa::hex(chave)
            );
        }
        t
    }

    fn gravar(&self) -> R {
        Arquivo::criar(ARQUIVO)
            .and_then(|a| a.escrever(self.texto().as_bytes()))
            .map_err(|e| format!("{ARQUIVO}: {e}"))
    }
}

pub const AJUDA: &str = "\
Uso: upa desenvolvedor [comando]

  (sem comando)               mostra se o modo está ligado e as chaves
  ligar | desligar            liga ou desliga o modo desenvolvedor
  confiar <nome> <chave>      passa a aceitar os apps dessa chave
  esquecer <nome>             deixa de aceitar os apps dessa chave
  instalar <pasta> [-s]       instala os apps do repositório do
                              desenvolvedor (o que o upaon-sdk empacotar
                              monta em target/upaon/repositorio/)

Tudo, menos mostrar, precisa da raiz: elevar upa desenvolvedor ligar.";

pub fn comando(args: &[&str], sim: bool) -> R {
    match args {
        [] => mostrar(),
        ["ligar"] => ligar(true),
        ["desligar"] => ligar(false),
        ["confiar", nome, chave] => confiar(nome, chave),
        ["esquecer", nome] => esquecer(nome),
        ["instalar", pasta] => instalar_da_pasta(pasta, sim, false).map(|_| ()),
        _ => Err(String::from(AJUDA)),
    }
}

fn mostrar() -> R {
    let c = Config::ler();
    imprimirln!(
        "Modo desenvolvedor: {}",
        if c.ligado { "ligado" } else { "desligado" }
    );
    if c.chaves.is_empty() {
        imprimirln!("Nenhuma chave de desenvolvedor confiável.");
    }
    for (nome, chave) in &c.chaves {
        imprimirln!("  {nome:<20} {}", libupa::hex(chave));
    }
    Ok(())
}

fn ligar(ligado: bool) -> R {
    crate::precisa_de_raiz("desenvolvedor")?;
    let mut c = Config::ler();
    c.ligado = ligado;
    c.gravar()?;
    crate::anotar(&format!(
        "modo desenvolvedor {}",
        if ligado { "ligado" } else { "desligado" }
    ));
    imprimirln!(
        "Modo desenvolvedor {}.",
        if ligado { "ligado" } else { "desligado" }
    );
    Ok(())
}

fn confiar(nome: &str, chave: &str) -> R {
    crate::precisa_de_raiz("desenvolvedor")?;
    let publica = assinatura::ler_chave(chave)
        .ok_or("chave inválida (são 64 dígitos hexadecimais, o que o upaon-sdk chave mostra)")?;
    if nome.is_empty() || nome.len() > 64 || nome.chars().any(|c| c.is_control() || c == '"') {
        return Err("nome inválido".into());
    }
    let mut c = Config::ler();
    c.chaves.retain(|(n, k)| n != nome && *k != publica);
    c.chaves.push((String::from(nome), publica));
    c.gravar()?;
    crate::anotar(&format!("desenvolvedor: confio na chave {nome}"));
    imprimirln!("Passei a aceitar os apps da chave {nome}.");
    Ok(())
}

fn esquecer(nome: &str) -> R {
    crate::precisa_de_raiz("desenvolvedor")?;
    let mut c = Config::ler();
    let antes = c.chaves.len();
    c.chaves.retain(|(n, _)| n != nome);
    if c.chaves.len() == antes {
        return Err(format!("não conheço a chave {nome}"));
    }
    c.gravar()?;
    crate::anotar(&format!("desenvolvedor: esqueci a chave {nome}"));
    imprimirln!("Deixei de aceitar os apps da chave {nome}.");
    Ok(())
}

/// Instala os apps do repositório do desenvolvedor em `pasta`. Com
/// `no_boot`, nada é perguntado: uma chave que não é confiável só vira um
/// aviso. Devolve os apps que entraram.
pub fn instalar_da_pasta(pasta: &str, sim: bool, no_boot: bool) -> Result<Vec<String>, String> {
    crate::precisa_de_raiz("desenvolvedor")?;
    let mut config = Config::ler();
    if !config.ligado {
        return Err(
            "o modo desenvolvedor está desligado (ligue nas Configurações ou com elevar upa desenvolvedor ligar)"
                .into(),
        );
    }
    let pasta = pasta.replace("{arquitetura}", repositorio::ARQUITETURA);
    let (repo, chave) = match repositorio::abrir_do_desenvolvedor(&pasta, &config.chaves) {
        Ok(aberto) => aberto,
        Err(DoDesenvolvedor::Erro(e)) => return Err(e),
        Err(DoDesenvolvedor::Desconhecida(nome, publica)) => {
            let hex = libupa::hex(&publica);
            if no_boot || sim {
                return Err(format!(
                    "os apps de {pasta} são da chave \"{nome}\" ({hex}), que este Upaon não conhece (use upa desenvolvedor confiar)"
                ));
            }
            imprimirln!("Os apps de {pasta} são assinados pela chave \"{nome}\":");
            imprimirln!("  {hex}");
            imprimirln!("Só confie se a chave for a que o upaon-sdk chave mostrou para você.");
            imprimirln!("Confiar nesta chave?");
            if !crate::confirmar() {
                return Err("não confiei na chave; nada mudou".into());
            }
            let nome_livre = nome_livre(&config, &nome);
            config.chaves.push((nome_livre.clone(), publica));
            config.gravar()?;
            crate::anotar(&format!("desenvolvedor: confio na chave {nome_livre}"));
            match repositorio::abrir_do_desenvolvedor(&pasta, &config.chaves) {
                Ok(aberto) => aberto,
                Err(DoDesenvolvedor::Erro(e)) => return Err(e),
                Err(DoDesenvolvedor::Desconhecida(..)) => {
                    return Err("a chave não confere com a assinatura".into());
                }
            }
        }
    };
    // O repositório do sistema, para nenhum app tomar o nome de um pacote
    // dele (pode não estar acessível: aí valem os pacotes instalados).
    let do_sistema: Vec<String> = repositorio::abrir()
        .map(|r| r.indice.pacotes.into_iter().map(|p| p.nome).collect())
        .unwrap_or_default();
    let atual = geracao::atual();
    let instalados = match atual {
        Some(n) => geracao::pacotes(n)?,
        None => return Err("nenhuma geração instalada".into()),
    };
    let mut pedidos = Vec::new();
    for entrada in &repo.indice.pacotes {
        let nome = &entrada.nome;
        if do_sistema.contains(nome) || entrada.essencial {
            return Err(format!("recusei {nome}: é o nome de um pacote do sistema"));
        }
        if let Some(v) = instalados.get(nome)
            && instalar::manifesto(nome, v).is_ok_and(|m| m.essencial)
        {
            return Err(format!("recusei {nome}: é um pacote do sistema"));
        }
        if !entrada.dependencias.is_empty() {
            return Err(format!(
                "recusei {nome}: um app de desenvolvedor não tem dependências"
            ));
        }
        let maior = repo.indice.versoes(nome).first().map(|e| e.versao);
        if maior.is_some_and(|m| instalados.get(nome).is_none_or(|v| m > *v))
            && !pedidos.contains(nome)
        {
            pedidos.push(nome.clone());
        }
    }
    if pedidos.is_empty() {
        if !no_boot {
            imprimirln!("Nada a fazer: os apps de {pasta} já estão instalados.");
        }
        return Ok(Vec::new());
    }
    // Cada pacote só pode trazer o próprio programa e os próprios dados.
    for nome in &pedidos {
        let versao = repo.indice.versoes(nome)[0].versao;
        let upa = repo.baixar(nome, &versao)?;
        let pacote = libupa::pacote::abrir(&upa).map_err(|e| format!("recusei {nome}: {e}"))?;
        conferir_arquivos(nome, &pacote.manifesto)?;
    }
    let novo = libupa::resolver::instalar(&repo.indice, &instalados, &pedidos)?;
    crate::mudar(
        &repo,
        atual,
        &instalados,
        novo,
        sim || no_boot,
        &format!("desenvolvedor ({chave})"),
    )?;
    Ok(pedidos)
}

/// Um nome de chave que ainda não está na lista.
fn nome_livre(config: &Config, nome: &str) -> String {
    let base = if nome.is_empty() {
        "desenvolvedor"
    } else {
        nome
    };
    let mut candidato = base.to_string();
    let mut n = 2;
    while config.chaves.iter().any(|(c, _)| *c == candidato) {
        candidato = format!("{base}-{n}");
        n += 1;
    }
    candidato
}

/// A marca de app de fora no programa (Etapa 15).
const APP: u32 = libupaon::abi::permissao::APP;

/// Um app de desenvolvedor só traz `bin/<nome>` (com a marca de app de
/// fora), `dados/apps/<nome>.toml` e arquivos em `dados/<nome>/`, sem a
/// marca de rodar como dono.
pub fn conferir_arquivos(nome: &str, m: &libupa::manifesto::Manifesto) -> R {
    let programa = format!("bin/{nome}");
    let inicio = format!("dados/apps/{nome}.toml");
    let dados = format!("dados/{nome}/");
    for a in &m.arquivos {
        let caminho = &a.caminho;
        let permitido = *caminho == programa || *caminho == inicio || caminho.starts_with(&dados);
        if !permitido || !libupa::caminho_seguro(caminho) {
            return Err(format!(
                "recusei {nome}: um app de desenvolvedor não pode trazer {caminho}"
            ));
        }
        // O programa do app tem a marca de app de fora: o núcleo só o deixa
        // usar o que a pessoa deu (a internet, por exemplo). Nenhum arquivo
        // tem outra marca especial (rodar como o dono).
        let marca = if *caminho == programa { APP } else { 0 };
        match &a.conteudo {
            Conteudo::Dados { modo, .. } if modo & 0o7000 != marca => {
                return Err(if marca == APP {
                    format!(
                        "recusei {nome}: {caminho} não tem a marca de app ({modo:04o}; empacote com o upaon-sdk)"
                    )
                } else {
                    format!("recusei {nome}: {caminho} pede permissões especiais ({modo:04o})")
                });
            }
            Conteudo::Ligado(_) => {
                return Err(format!("recusei {nome}: {caminho} é uma ligação"));
            }
            _ => {}
        }
    }
    if m.essencial {
        return Err(format!(
            "recusei {nome}: um app de desenvolvedor não é essencial"
        ));
    }
    Ok(())
}
