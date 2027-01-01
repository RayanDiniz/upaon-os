//! Instalar apps de fora (Etapa 15): os do modo desenvolvedor e os da loja.
//! O repositório já foi conferido (a assinatura e o SHA-256 de cada
//! pacote); aqui entram as regras de `libupa::apps`: nenhum app toma o nome
//! de um pacote do sistema, cada um só traz o próprio programa (com a
//! marca de app de fora), a entrada do Início e os próprios dados.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::imprimirln;

use crate::geracao;
use crate::repositorio::{self, Repositorio};

/// Instala (ou atualiza) os apps `nomes` do repositório `repo`. Com
/// `silencioso`, não diz nada quando não há o que fazer. Devolve os apps
/// que entraram.
pub fn instalar(
    repo: &Repositorio,
    nomes: &[String],
    sim: bool,
    silencioso: bool,
    acao: &str,
) -> Result<Vec<String>, String> {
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
    for nome in nomes {
        let Some(entrada) = repo.indice.versoes(nome).first().copied() else {
            return Err(format!("{nome} não está no repositório"));
        };
        if do_sistema.contains(nome) || entrada.essencial {
            return Err(format!("recusei {nome}: é o nome de um pacote do sistema"));
        }
        if let Some(v) = instalados.get(nome)
            && crate::instalar::manifesto(nome, v).is_ok_and(|m| m.essencial)
        {
            return Err(format!("recusei {nome}: é um pacote do sistema"));
        }
        if !entrada.dependencias.is_empty() {
            return Err(format!(
                "recusei {nome}: um app de fora não tem dependências"
            ));
        }
        if instalados.get(nome).is_none_or(|v| entrada.versao > *v) && !pedidos.contains(nome) {
            pedidos.push(nome.clone());
        }
    }
    if pedidos.is_empty() {
        if !silencioso {
            imprimirln!("Nada a fazer: já está instalado.");
        }
        return Ok(Vec::new());
    }
    for nome in &pedidos {
        let versao = repo.indice.versoes(nome)[0].versao;
        let upa = repo.baixar(nome, &versao)?;
        let pacote = libupa::pacote::abrir(&upa).map_err(|e| format!("recusei {nome}: {e}"))?;
        libupa::apps::conferir_arquivos(nome, &pacote.manifesto)?;
        let caminho = format!("dados/apps/{nome}.toml");
        if let Some((_, bytes)) = pacote.arquivos.iter().find(|(c, _)| *c == caminho) {
            let texto = core::str::from_utf8(bytes)
                .map_err(|_| format!("recusei {nome}: a entrada do Início não é texto"))?;
            libupa::apps::ler_entrada(nome, texto).map_err(|e| format!("recusei {nome}: {e}"))?;
        }
    }
    let novo = libupa::resolver::instalar(&repo.indice, &instalados, &pedidos)?;
    crate::mudar(repo, atual, &instalados, novo, sim, acao)?;
    Ok(pedidos)
}
