//! `cargo xtask empacotar`: monta os pacotes `.upa` das receitas em
//! `pacotes/receitas/`, o índice assinado e o disco do repositório local
//! (`target/upaon/repositorio-<arq>.img`, com o volume `upaon-pacotes`),
//! que o QEMU recebe como segundo disco.
//!
//! As chaves de desenvolvimento ficam em `target/upaon/chaves/` (fora do
//! git) e são criadas na primeira vez: `raiz.chave` assina a lista de
//! chaves, `publicacao.chave` assina o índice. A chave raiz pública vai
//! gravada no `upa` (variável `UPAON_CHAVE_RAIZ` na compilação). As chaves
//! de verdade, guardadas fora do computador, vêm com o repositório na
//! internet (Etapa 9).

use std::fs;
use std::path::{Path, PathBuf};

use libupa::assinatura::{self, Chave};
use libupa::indice::{Entrada, Indice};
use libupa::manifesto::{Arquivo, Conteudo, Manifesto};
use libupa::texto;
use libupa::versao::Versao;

use crate::arq::Arq;
use crate::{caminhos, ext2, programas};

/// Nome do volume do disco do repositório (o `farol` monta em
/// `/repositorio`).
pub const ROTULO: &str = "upaon-pacotes";

fn pasta_chaves() -> PathBuf {
    caminhos::saida().join("chaves")
}

/// A chave raiz pública, em hexadecimal (cria as chaves na primeira vez).
pub fn chave_raiz_publica() -> Result<String, String> {
    if crate::publicar::publicando() {
        return crate::publicar::chave_raiz();
    }
    let raiz = upa_assinar::ler_ou_criar(&pasta_chaves().join("raiz.chave"))?;
    Ok(libupa::hex(&upa_assinar::publica(&raiz)))
}

/// Uma receita de `pacotes/receitas/<nome>.toml`.
struct Receita {
    nome: String,
    versao: Versao,
    descricao: String,
    essencial: bool,
    programa: String,
    comandos_do_base: bool,
    adulterado: bool,
    dependencias: Vec<(String, libupa::versao::Requisito)>,
}

fn ler_receita(caminho: &Path) -> Result<Receita, String> {
    let texto_receita =
        fs::read_to_string(caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    let erro = |e: String| format!("{}: {e}", caminho.display());
    let blocos = texto::ler(&texto_receita).map_err(erro)?;
    let raiz = &blocos[0];
    let campo = |nome: &str| {
        raiz.texto(nome)
            .map(String::from)
            .ok_or_else(|| erro(format!("falta {nome}")))
    };
    let logico = |nome: &str| {
        raiz.valor(nome)
            .and_then(texto::Valor::logico)
            .unwrap_or(false)
    };
    let nome = campo("nome")?;
    if !libupa::nome_valido(&nome) {
        return Err(erro(format!("nome inválido: {nome}")));
    }
    let mut dependencias = Vec::new();
    for b in &blocos[1..] {
        match b.nome.as_str() {
            "dependencias" => {
                dependencias = libupa::manifesto::ler_dependencias(&b.pares).map_err(erro)?
            }
            outro => return Err(erro(format!("seção desconhecida: [{outro}]"))),
        }
    }
    Ok(Receita {
        versao: Versao::ler(&campo("versao")?).ok_or_else(|| erro("versão inválida".into()))?,
        descricao: campo("descricao")?,
        essencial: logico("essencial"),
        programa: campo("programa")?,
        comandos_do_base: logico("comandos_do_base"),
        adulterado: logico("adulterado"),
        nome,
        dependencias,
    })
}

fn receitas() -> Result<Vec<Receita>, String> {
    let pasta = caminhos::raiz().join("pacotes").join("receitas");
    let mut caminhos_receitas: Vec<PathBuf> = fs::read_dir(&pasta)
        .map_err(|e| format!("lendo {}: {e}", pasta.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|c| c.extension().is_some_and(|x| x == "toml"))
        .collect();
    caminhos_receitas.sort();
    let lidas: Vec<Receita> = caminhos_receitas
        .iter()
        .map(|c| ler_receita(c))
        .collect::<Result<_, _>>()?;
    for r in &lidas {
        if !programas::PROGRAMAS.contains(&r.programa.as_str()) {
            return Err(format!(
                "a receita {} usa o programa {}, que o xtask não compila",
                r.nome, r.programa
            ));
        }
    }
    Ok(lidas)
}

/// O manifesto e os arquivos de uma receita.
fn montar(receita: &Receita, arq: Arq, programas_compilados: &Path) -> Result<Vec<u8>, String> {
    let caminho = programas_compilados.join(&receita.programa);
    let dados = fs::read(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    let principal = format!("bin/{}", receita.programa);
    let mut arquivos = vec![Arquivo {
        caminho: principal.clone(),
        conteudo: Conteudo::Dados {
            sha256: String::new(),
            modo: programas::modo_do_programa(&receita.programa),
        },
    }];
    if receita.comandos_do_base {
        for comando in programas::comandos_do_base()? {
            arquivos.push(Arquivo {
                caminho: format!("bin/{comando}"),
                conteudo: Conteudo::Ligado(principal.clone()),
            });
        }
    }
    let manifesto = Manifesto {
        nome: receita.nome.clone(),
        versao: receita.versao,
        arquitetura: arq.to_string(),
        descricao: receita.descricao.clone(),
        essencial: receita.essencial,
        dependencias: receita.dependencias.clone(),
        arquivos,
    };
    libupa::pacote::montar(&manifesto, &[(principal, dados)])
}

/// Compila os programas e monta os pacotes, o índice assinado e o disco do
/// repositório da arquitetura. Devolve o caminho do disco.
pub fn empacotar(arq: Arq, release: bool) -> Result<PathBuf, String> {
    let compilados = programas::compilar(arq, release)?;
    empacotar_compilados(arq, &compilados)
}

/// O mesmo que [`empacotar`], com os programas já compilados. Também monta
/// `target/upaon/pacotes/<arq>-atualizado/`: o mesmo repositório com o
/// `ola` na versão 0.2.0 e um índice mais novo, que o teste serve por
/// HTTPS para o `upa atualizar`.
pub fn empacotar_compilados(arq: Arq, compilados: &Path) -> Result<PathBuf, String> {
    // O número do índice cresce a cada vez (os segundos desde 1970), para o
    // `upa` aceitar o repositório novo e recusar um mais velho.
    let versao = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let saida = caminhos::saida().join("pacotes");
    let (total, quantos, no_disco) = publicar(
        arq,
        compilados,
        &saida.join(arq.to_string()),
        versao,
        |_| {},
    )?;
    let mib = (total * 2 / (1024 * 1024) + 4).clamp(8, 128);
    let disco = repositorio(arq);
    let no_disco: Vec<(String, Vec<u8>)> = no_disco
        .into_iter()
        .map(|(nome, dados)| (format!("{arq}/{nome}"), dados))
        .collect();
    fs::write(&disco, ext2::criar_com(mib, ROTULO, &no_disco)?)
        .map_err(|e| format!("gravando {}: {e}", disco.display()))?;
    publicar(arq, compilados, &pasta_atualizada(arq), versao + 1, |r| {
        if r.nome == "ola" {
            r.versao = VERSAO_ATUALIZADA;
        }
    })?;
    println!(
        "Pacotes de {arq}: {quantos} pacotes, {} KiB, em {}",
        total.div_ceil(1024),
        saida.join(arq.to_string()).display()
    );
    Ok(disco)
}

/// A versão do `ola` no repositório atualizado do teste.
pub const VERSAO_ATUALIZADA: Versao = Versao {
    maior: 0,
    menor: 2,
    correcao: 0,
};

/// O repositório atualizado do teste do `upa atualizar`.
pub fn pasta_atualizada(arq: Arq) -> PathBuf {
    caminhos::saida()
        .join("pacotes")
        .join(format!("{arq}-atualizado"))
}

/// Um repositório publicado: total de bytes, quantos pacotes e os arquivos
/// (nome, conteúdo).
type Publicado = (usize, usize, Vec<(String, Vec<u8>)>);

/// Monta os pacotes das receitas (depois de `ajustar` cada uma), o índice
/// número `versao` e as assinaturas, em `pasta`. Devolve o total de bytes,
/// quantos pacotes e os arquivos (nome, conteúdo).
fn publicar(
    arq: Arq,
    compilados: &Path,
    pasta: &Path,
    versao: u64,
    ajustar: impl Fn(&mut Receita),
) -> Result<Publicado, String> {
    let raiz = upa_assinar::ler_ou_criar(&pasta_chaves().join("raiz.chave"))?;
    let publicacao = upa_assinar::ler_ou_criar(&pasta_chaves().join("publicacao.chave"))?;
    let chaves = assinatura::texto_chaves(&[Chave {
        nome: "publicacao-desenvolvimento".into(),
        publica: upa_assinar::publica(&publicacao),
    }]);
    let chaves_sig = upa_assinar::assinar(&raiz, chaves.as_bytes());
    montar_repositorio(
        arq,
        compilados,
        pasta,
        versao,
        ajustar,
        &publicacao,
        &chaves,
        &chaves_sig,
    )
}

/// O repositório de verdade: as receitas sem ajuste nem o pacote
/// adulterado, assinado com a chave de publicação e a lista de chaves de
/// `pacotes/chaves/` (ver `publicar.rs`).
pub fn publicar_com_chaves(
    arq: Arq,
    compilados: &Path,
    pasta: &Path,
    versao: u64,
    publicacao: &[u8; 32],
    chaves: &str,
    chaves_sig: &str,
) -> Result<(), String> {
    montar_repositorio(
        arq,
        compilados,
        pasta,
        versao,
        |_| {},
        publicacao,
        chaves,
        chaves_sig,
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn montar_repositorio(
    arq: Arq,
    compilados: &Path,
    pasta: &Path,
    versao: u64,
    ajustar: impl Fn(&mut Receita),
    publicacao: &[u8; 32],
    chaves: &str,
    chaves_sig: &str,
) -> Result<Publicado, String> {
    let de_verdade = crate::publicar::publicando();
    if pasta.exists() {
        fs::remove_dir_all(pasta).map_err(|e| format!("limpando {}: {e}", pasta.display()))?;
    }
    fs::create_dir_all(pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    let mut indice = Indice {
        versao,
        arquitetura: arq.to_string(),
        pacotes: Vec::new(),
    };
    let mut arquivos = Vec::new();
    for mut receita in receitas()? {
        if de_verdade && receita.adulterado {
            continue;
        }
        ajustar(&mut receita);
        let mut upa = montar(&receita, arq, compilados)?;
        let arquivo = format!("{}-{}-{arq}.upa", receita.nome, receita.versao);
        indice.pacotes.push(Entrada {
            nome: receita.nome.clone(),
            versao: receita.versao,
            arquivo: arquivo.clone(),
            sha256: libupa::sha256(&upa),
            tamanho: upa.len() as u64,
            descricao: receita.descricao.clone(),
            essencial: receita.essencial,
            dependencias: receita.dependencias.clone(),
        });
        if receita.adulterado {
            // Depois de o índice guardar o SHA-256: o upa tem de recusar.
            let meio = upa.len() / 2;
            upa[meio] ^= 0x55;
        }
        arquivos.push((arquivo, upa));
    }
    let indice_texto = indice.texto();
    arquivos.push(("chaves.toml".into(), chaves.as_bytes().to_vec()));
    arquivos.push(("chaves.sig".into(), chaves_sig.as_bytes().to_vec()));
    arquivos.push((
        "indice.sig".into(),
        upa_assinar::assinar(publicacao, indice_texto.as_bytes()).into_bytes(),
    ));
    arquivos.push(("indice.toml".into(), indice_texto.into_bytes()));
    let mut total = 0;
    for (nome, dados) in &arquivos {
        let caminho = pasta.join(nome);
        fs::write(&caminho, dados).map_err(|e| format!("gravando {}: {e}", caminho.display()))?;
        total += dados.len();
    }
    Ok((total, indice.pacotes.len(), arquivos))
}

/// O disco do repositório local da arquitetura.
pub fn repositorio(arq: Arq) -> PathBuf {
    caminhos::saida().join(format!("repositorio-{arq}.img"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn as_receitas_estao_certas() {
        let lidas = receitas().unwrap();
        assert!(lidas.iter().any(|r| r.nome == "base" && r.comandos_do_base));
        assert!(lidas.iter().any(|r| r.adulterado && !r.essencial));
        // Todo programa do sistema (menos os de teste do monitor) tem um
        // pacote essencial.
        for programa in programas::PROGRAMAS {
            if ["ola", "contar", "provas"].contains(programa) {
                continue;
            }
            assert!(
                lidas.iter().any(|r| r.programa == *programa && r.essencial),
                "falta o pacote de {programa}"
            );
        }
    }
}
