//! `upa`: o gerenciador de pacotes do Upaon.
//!
//! Instala, atualiza e remove pacotes `.upa` de um repositório (o local em
//! `/repositorio` ou um na internet, por HTTPS) montando **gerações**: cada
//! mudança cria `/sistema/geracoes/<n>/` com ligações para os arquivos dos
//! pacotes em `/pacotes/<nome>/<versão>/`, e só no fim troca a geração em
//! uso, de uma vez. `upa voltar` volta para a anterior.
//!
//! Antes de usar o repositório, o `upa` confere a cadeia de assinaturas
//! (a chave raiz, gravada no `upa`, assina a lista de chaves; uma chave da
//! lista assina o índice) e o SHA-256 de cada `.upa` contra o índice. Um
//! pacote adulterado é recusado e nada muda no sistema.

#![no_std]
#![no_main]

extern crate alloc;

mod apps_de_fora;
mod desenvolvedor;
mod falhas;
mod geracao;
mod instalar;
mod loja;
mod repositorio;

use alloc::string::String;
use alloc::vec::Vec;

use libupa::resolver::Conjunto;
use libupaon::abi::modo;
use libupaon::arquivos::Arquivo;
use libupaon::{argumentos, eimprimirln, imprimir, imprimirln};

libupaon::programa!(principal);

const AJUDA: &str = "\
Uso: upa <comando>

  lista                    os pacotes da geração em uso
  disponiveis              os pacotes do repositório
  instalar <pacote>...     instala (ou atualiza) pacotes
  atualizar                atualiza todos os pacotes que têm versão nova
  remover <pacote>...      remove pacotes
  geracoes                 as gerações do sistema
  voltar [geração]         volta para a geração anterior (ou a escolhida)
  verificar                confere os arquivos instalados
  falhas                   os apps com falha conhecida numa biblioteca
  repositorio [origem]     mostra ou troca o repositório (https://... ou /pasta)
  desenvolvedor [...]      o modo desenvolvedor: apps de teste assinados pela
                           chave de um desenvolvedor (upa desenvolvedor ajuda)
  loja [...]               os apps da loja (upa loja ajuda)

Instalar, atualizar, remover, voltar e trocar o repositório precisam da
raiz: elevar upa instalar editar.
Com -s (ou --sim), o upa não pergunta antes de mudar o sistema.";

/// Onde o `upa` anota o que fez.
const DIARIO: &str = "/estado/diario/upa.log";

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    let sim = args.iter().any(|a| *a == "-s" || *a == "--sim");
    let essenciais = args.contains(&"--essenciais");
    let resto: Vec<&str> = args
        .iter()
        .copied()
        .filter(|a| !a.starts_with('-'))
        .collect();
    let resultado = match resto.as_slice() {
        ["lista"] => lista(),
        ["disponiveis"] => disponiveis(),
        ["instalar", pacotes @ ..] if !pacotes.is_empty() || essenciais => {
            instalar(pacotes, essenciais, sim)
        }
        ["atualizar"] => atualizar(sim),
        ["repositorio"] => {
            imprimirln!("Repositório: {}", repositorio::origem());
            Ok(())
        }
        ["repositorio", origem] => trocar_repositorio(origem),
        ["remover", pacotes @ ..] if !pacotes.is_empty() => remover(pacotes, sim),
        ["geracoes"] => geracoes(),
        ["voltar"] => voltar(None),
        ["voltar", n] => match n.parse() {
            Ok(n) => voltar(Some(n)),
            Err(_) => Err(alloc::format!("geração inválida: {n}")),
        },
        ["verificar"] => verificar(),
        ["falhas"] => falhas::mostrar(),
        ["desenvolvedor", "ajuda"] => {
            imprimirln!("{}", desenvolvedor::AJUDA);
            Ok(())
        }
        // O farol chama no boot: instala os apps do disco do desenvolvedor,
        // sem perguntar nada.
        ["desenvolvedor", "boot", pasta] => {
            match desenvolvedor::instalar_da_pasta(pasta, true, true) {
                Ok(apps) if !apps.is_empty() => {
                    imprimirln!("upa: modo desenvolvedor: instalei {}", apps.join(", "));
                    Ok(())
                }
                outro => outro.map(|_| ()),
            }
        }
        ["desenvolvedor", resto @ ..] => desenvolvedor::comando(resto, sim),
        ["loja", resto @ ..] => loja::comando(resto, sim),
        [] | ["ajuda"] => {
            imprimirln!("{AJUDA}");
            Ok(())
        }
        _ => {
            eimprimirln!("{AJUDA}");
            return 2;
        }
    };
    match resultado {
        Ok(()) => 0,
        Err(e) => {
            eimprimirln!("upa: {e}");
            1
        }
    }
}

type R = Result<(), String>;

/// `comando` é o do `upa` (`instalar`), para a dica do `elevar`.
fn precisa_de_raiz(comando: &str) -> R {
    if libupaon::usuario::quem_sou().uid_efetivo != 0 {
        return Err(alloc::format!(
            "só a raiz muda o sistema (use elevar upa {comando} ...)"
        ));
    }
    Ok(())
}

fn lista() -> R {
    let Some(n) = geracao::atual() else {
        imprimirln!("Nenhuma geração instalada: o sistema roda os programas do initrd.");
        return Ok(());
    };
    imprimirln!("Geração {n}:");
    for (nome, versao) in geracao::pacotes(n)? {
        let descricao = instalar::manifesto(&nome, &versao)
            .map(|m| m.descricao)
            .unwrap_or_default();
        imprimirln!("  {nome:<20} {:<10} {descricao}", versao.to_string());
    }
    Ok(())
}

fn disponiveis() -> R {
    let indice = repositorio::abrir()?.indice;
    let instalados = geracao::atual()
        .map(geracao::pacotes)
        .transpose()?
        .unwrap_or_default();
    for p in &indice.pacotes {
        let marca = match instalados.get(&p.nome) {
            Some(v) if *v == p.versao => "instalado",
            Some(_) => "outra versão instalada",
            None => "",
        };
        imprimirln!(
            "  {:<20} {:<10} {:>7} KiB  {:<22} {}",
            p.nome,
            p.versao.to_string(),
            p.tamanho.div_ceil(1024),
            marca,
            p.descricao
        );
    }
    Ok(())
}

fn instalar(pedidos: &[&str], essenciais: bool, sim: bool) -> R {
    precisa_de_raiz("instalar")?;
    let repo = repositorio::abrir()?;
    let atual = geracao::atual();
    let instalados = match atual {
        Some(n) => geracao::pacotes(n)?,
        None => Conjunto::new(),
    };
    let mut nomes: Vec<String> = pedidos.iter().map(|p| String::from(*p)).collect();
    if essenciais {
        for p in &repo.indice.pacotes {
            if p.essencial && !nomes.contains(&p.nome) {
                nomes.push(p.nome.clone());
            }
        }
    }
    let novo = libupa::resolver::instalar(&repo.indice, &instalados, &nomes)?;
    mudar(&repo, atual, &instalados, novo, sim, "instalar")
}

fn atualizar(sim: bool) -> R {
    precisa_de_raiz("atualizar")?;
    let repo = repositorio::abrir()?;
    imprimirln!(
        "Repositório: {} (índice {})",
        repo.origem,
        repo.indice.versao
    );
    // A lista de falhas conhecidas vem junto; uma lista recusada não para a
    // atualização, mas avisa.
    if let Err(e) = falhas::baixar(&repo.origem) {
        eimprimirln!("Aviso: {e}");
    }
    let atual = geracao::atual().ok_or("nenhuma geração instalada")?;
    let instalados = geracao::pacotes(atual)?;
    // Só os que têm versão maior no repositório (um repositório com versões
    // mais velhas não faz o sistema voltar).
    let nomes: Vec<String> = instalados
        .iter()
        .filter(|(nome, versao)| {
            repo.indice
                .versoes(nome)
                .first()
                .is_some_and(|e| e.versao > **versao)
        })
        .map(|(nome, _)| nome.clone())
        .collect();
    if nomes.is_empty() {
        repo.lembrar_versao();
        imprimirln!("Tudo em dia: nenhum pacote tem versão nova.");
        falhas::conferir(Some(atual), true);
        return Ok(());
    }
    let novo = libupa::resolver::instalar(&repo.indice, &instalados, &nomes)?;
    mudar(&repo, Some(atual), &instalados, novo, sim, "atualizar")
}

fn trocar_repositorio(texto: &str) -> R {
    precisa_de_raiz("repositorio")?;
    let origem = if texto.starts_with("https://") || texto.starts_with("http://") {
        libhttp::Url::ler(texto)?;
        repositorio::Origem::Endereco(String::from(texto.trim_end_matches('/')))
    } else if texto.starts_with('/') {
        repositorio::Origem::Pasta(String::from(texto.trim_end_matches('/')))
    } else {
        return Err(alloc::format!(
            "origem inválida: {texto} (use https://... ou uma pasta como /repositorio/{{arquitetura}})"
        ));
    };
    repositorio::configurar(&origem)?;
    anotar(&alloc::format!("repositorio: {origem}"));
    imprimirln!("Repositório: {}", repositorio::origem());
    match repositorio::abrir() {
        Ok(repo) => imprimirln!(
            "Conferido: índice {} com {} pacotes, assinado.",
            repo.indice.versao,
            repo.indice.pacotes.len()
        ),
        Err(e) => eimprimirln!("Aviso: {e}"),
    }
    Ok(())
}

fn remover(pedidos: &[&str], sim: bool) -> R {
    precisa_de_raiz("remover")?;
    let repo = repositorio::abrir()?;
    let atual = geracao::atual().ok_or("nenhuma geração instalada")?;
    let instalados = geracao::pacotes(atual)?;
    for nome in pedidos {
        let essencial = instalados
            .get(*nome)
            .and_then(|v| instalar::manifesto(nome, v).ok())
            .is_some_and(|m| m.essencial);
        if essencial {
            return Err(alloc::format!(
                "{nome} faz parte do sistema; não dá para remover"
            ));
        }
    }
    let nomes: Vec<String> = pedidos.iter().map(|p| String::from(*p)).collect();
    let novo = libupa::resolver::remover(&repo.indice, &instalados, &nomes)?;
    mudar(&repo, Some(atual), &instalados, novo, sim, "remover")
}

/// Mostra o que muda, pergunta, prepara os pacotes e monta a geração nova.
fn mudar(
    repo: &repositorio::Repositorio,
    atual: Option<u32>,
    antes: &Conjunto,
    depois: Conjunto,
    sim: bool,
    acao: &str,
) -> R {
    let mut entram = Vec::new();
    let mut tamanho = 0;
    for (nome, versao) in &depois {
        if antes.get(nome) != Some(versao) {
            let entrada = repo
                .indice
                .achar(nome, versao)
                .ok_or_else(|| alloc::format!("{nome} {versao} saiu do repositório"))?;
            tamanho += entrada.tamanho;
            entram.push(match antes.get(nome) {
                Some(velha) => alloc::format!("{nome} {velha} → {versao}"),
                None => alloc::format!("{nome} {versao}"),
            });
        }
    }
    let saem: Vec<String> = antes
        .keys()
        .filter(|n| !depois.contains_key(*n))
        .cloned()
        .collect();
    if entram.is_empty() && saem.is_empty() {
        imprimirln!("Nada a fazer: o sistema já está assim.");
        return Ok(());
    }
    if !entram.is_empty() {
        imprimirln!(
            "Vai instalar ({} KiB): {}",
            tamanho.div_ceil(1024),
            entram.join(", ")
        );
    }
    if !saem.is_empty() {
        imprimirln!("Vai remover: {}", saem.join(", "));
    }
    if !sim && !confirmar() {
        imprimirln!("Nada mudou.");
        return Ok(());
    }
    // Baixa e confere tudo antes de mexer na geração: se um pacote foi
    // adulterado, o sistema em uso continua igual.
    for (nome, versao) in &depois {
        if antes.get(nome) != Some(versao) {
            instalar::preparar(repo, nome, versao)?;
        }
    }
    let n = geracao::montar(&depois)?;
    geracao::usar(n)?;
    repo.lembrar_versao();
    let resumo = alloc::format!(
        "{acao}: geração {n} (antes: {}){}{}",
        atual.map_or(String::from("nenhuma"), |a| alloc::format!("{a}")),
        if entram.is_empty() {
            String::new()
        } else {
            alloc::format!("; entrou {}", entram.join(", "))
        },
        if saem.is_empty() {
            String::new()
        } else {
            alloc::format!("; saiu {}", saem.join(", "))
        },
    );
    anotar(&resumo);
    imprimirln!("Pronto: geração {n} em uso.");
    falhas::conferir(atual, acao == "atualizar");
    Ok(())
}

fn confirmar() -> bool {
    imprimir!("Continuar? [s/N] ");
    let mut pendente = Vec::new();
    matches!(
        libupaon::ler_linha(&mut pendente).as_deref().map(str::trim),
        Some("s" | "S" | "sim")
    )
}

fn geracoes() -> R {
    let atual = geracao::atual();
    let lista = geracao::listar();
    if lista.is_empty() {
        imprimirln!("Nenhuma geração instalada: o sistema roda os programas do initrd.");
        return Ok(());
    }
    let mut anterior: Option<Conjunto> = None;
    for n in lista {
        let pacotes = geracao::pacotes(n).unwrap_or_default();
        let mut mudancas = Vec::new();
        if let Some(antes) = &anterior {
            for (nome, v) in &pacotes {
                if antes.get(nome) != Some(v) {
                    mudancas.push(alloc::format!("+{nome}"));
                }
            }
            for nome in antes.keys() {
                if !pacotes.contains_key(nome) {
                    mudancas.push(alloc::format!("-{nome}"));
                }
            }
        }
        imprimirln!(
            "{} {n:>3}  {} pacotes  {}",
            if Some(n) == atual { "*" } else { " " },
            pacotes.len(),
            mudancas.join(" ")
        );
        anterior = Some(pacotes);
    }
    Ok(())
}

fn voltar(escolhida: Option<u32>) -> R {
    precisa_de_raiz("voltar")?;
    let atual = geracao::atual().ok_or("nenhuma geração instalada")?;
    let lista = geracao::listar();
    let alvo = match escolhida {
        Some(n) if lista.contains(&n) => n,
        Some(n) => return Err(alloc::format!("a geração {n} não existe")),
        None => *lista
            .iter()
            .rev()
            .find(|n| **n < atual)
            .ok_or("não há geração anterior")?,
    };
    if alvo == atual {
        imprimirln!("A geração {atual} já está em uso.");
        return Ok(());
    }
    geracao::usar(alvo)?;
    anotar(&alloc::format!("voltar: geração {alvo} (antes: {atual})"));
    imprimirln!("Pronto: voltei para a geração {alvo} (antes: {atual}).");
    falhas::conferir(Some(atual), false);
    Ok(())
}

fn verificar() -> R {
    let n = geracao::atual().ok_or("nenhuma geração instalada")?;
    let mut problemas = 0;
    for (nome, versao) in geracao::pacotes(n)? {
        for problema in instalar::verificar(&nome, &versao) {
            imprimirln!("{nome}: {problema}");
            problemas += 1;
        }
    }
    if problemas == 0 {
        imprimirln!("Tudo certo: os arquivos da geração {n} batem com os manifestos.");
        Ok(())
    } else {
        Err(alloc::format!("{problemas} arquivo(s) com problema"))
    }
}

/// Anota uma linha em `/estado/diario/upa.log`.
pub fn anotar(texto: &str) {
    let ms = libupaon::tempo();
    let linha = alloc::format!("[{:>5}.{:03}] {texto}\n", ms / 1000, ms % 1000);
    if let Ok(arquivo) = Arquivo::abrir(DIARIO, modo::ESCREVER | modo::CRIAR | modo::ACRESCENTAR) {
        let _ = arquivo.escrever(linha.as_bytes());
    }
}

use alloc::string::ToString;
