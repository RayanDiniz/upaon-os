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

/// As chaves que assinam: a de publicação (secreta) e a lista de chaves
/// assinada pela raiz. As de desenvolvimento, ou as de verdade quando o
/// `cargo xtask publicar` roda.
pub struct Chaves {
    pub publicacao: [u8; 32],
    pub lista: String,
    pub lista_sig: String,
}

pub fn chaves() -> Result<Chaves, String> {
    if crate::publicar::publicando() {
        let (lista, lista_sig) = crate::publicar::lista_de_chaves()?;
        return Ok(Chaves {
            publicacao: crate::publicar::chave_publicacao()?,
            lista,
            lista_sig,
        });
    }
    let raiz = upa_assinar::ler_ou_criar(&pasta_chaves().join("raiz.chave"))?;
    let publicacao = upa_assinar::ler_ou_criar(&pasta_chaves().join("publicacao.chave"))?;
    let lista = assinatura::texto_chaves(&[Chave {
        nome: "publicacao-desenvolvimento".into(),
        publica: upa_assinar::publica(&publicacao),
    }]);
    let lista_sig = upa_assinar::assinar(&raiz, lista.as_bytes());
    Ok(Chaves {
        publicacao,
        lista,
        lista_sig,
    })
}

/// Os arquivos de boot (núcleo, initrd e as assinaturas que o gerenciador
/// de boot confere), como ficam em `boot/` na partição EFI e no pacote
/// `nucleo`.
pub fn arquivos_de_boot(arq: Arq, compilados: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let ler = |p: &Path| fs::read(p).map_err(|e| format!("lendo {}: {e}", p.display()));
    let nucleo = ler(&compilados.join("nucleo"))?;
    let initrd = ler(&caminhos::saida().join(format!("initrd-{arq}.tar")))?;
    assinar_boot(nucleo, initrd)
}

/// Os arquivos de boot de um núcleo e um initrd, com a assinatura.
fn assinar_boot(nucleo: Vec<u8>, initrd: Vec<u8>) -> Result<Vec<(String, Vec<u8>)>, String> {
    let c = chaves()?;
    let mensagem = format!(
        "upaon-nucleo\n{}\n{}\n",
        libupa::sha256(&nucleo),
        libupa::sha256(&initrd)
    );
    let assinatura = upa_assinar::assinar(&c.publicacao, mensagem.as_bytes());
    Ok(vec![
        ("boot/nucleo.elf".into(), nucleo),
        ("boot/initrd.tar".into(), initrd),
        ("boot/nucleo.sig".into(), assinatura.into_bytes()),
        ("boot/chaves.toml".into(), c.lista.into_bytes()),
        ("boot/chaves.sig".into(), c.lista_sig.into_bytes()),
    ])
}

/// Troca a primeira instrução do núcleo por um laço sem fim (`jmp $` no
/// x86_64, `b .` no ARM) e assina de novo: um núcleo que o gerenciador de
/// boot aceita e que nunca chega ao `farol`.
fn quebrar_nucleo(arq: Arq, boot: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut nucleo = boot[0].1.clone();
    let u64_em = |d: &[u8], em: usize| u64::from_le_bytes(d[em..em + 8].try_into().unwrap());
    let entrada = u64_em(&nucleo, 24);
    let (tabela, tamanho, quantas) = (
        u64_em(&nucleo, 32) as usize,
        u16::from_le_bytes([nucleo[54], nucleo[55]]) as usize,
        u16::from_le_bytes([nucleo[56], nucleo[57]]) as usize,
    );
    let deslocamento = (0..quantas)
        .map(|i| tabela + i * tamanho)
        .find_map(|em| {
            let tipo = u32::from_le_bytes(nucleo[em..em + 4].try_into().unwrap());
            let (no_arquivo, virtual_, tam) = (
                u64_em(&nucleo, em + 8),
                u64_em(&nucleo, em + 16),
                u64_em(&nucleo, em + 32),
            );
            (tipo == 1 && (virtual_..virtual_ + tam).contains(&entrada))
                .then(|| (no_arquivo + entrada - virtual_) as usize)
        })
        .ok_or("não achei a entrada do núcleo")?;
    let laco: &[u8] = match arq {
        Arq::X86_64 => &[0xEB, 0xFE],
        Arq::Aarch64 => &[0x00, 0x00, 0x00, 0x14],
    };
    nucleo[deslocamento..deslocamento + laco.len()].copy_from_slice(laco);
    let initrd = boot[1].1.clone();
    *boot = assinar_boot(nucleo, initrd)?;
    Ok(())
}

/// Uma receita de `pacotes/receitas/<nome>.toml`.
struct Receita {
    nome: String,
    versao: Versao,
    descricao: String,
    essencial: bool,
    /// O programa de `sistema/<programa>` que vai para `bin/`. Uma receita
    /// só de dados (como a das fontes) não tem programa, e tem `dados`.
    programa: Option<String>,
    /// Uma pasta deste repositório cujos arquivos vão, todos, para uma
    /// pasta do pacote: `(pasta = "pacotes/fontes", destino = "dados/fontes")`.
    dados: Option<(String, String)>,
    comandos_do_base: bool,
    adulterado: bool,
    /// Só no repositório do teste da volta sozinha: o núcleo trava na
    /// entrada (ver `quebrar_nucleo`).
    quebrado: bool,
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
    let programa = raiz.texto("programa").map(String::from);
    let dados = match (raiz.texto("pasta"), raiz.texto("destino")) {
        (Some(p), Some(d)) => Some((String::from(p), String::from(d))),
        (None, None) => None,
        _ => return Err(erro("pasta e destino vêm juntos".into())),
    };
    if programa.is_some() == dados.is_some() {
        return Err(erro(
            "a receita tem um programa ou uma pasta de dados (e não os dois)".into(),
        ));
    }
    if let Some((_, destino)) = &dados
        && (destino.starts_with('/') || destino.split('/').any(|p| p.is_empty() || p == ".."))
    {
        return Err(erro(format!("destino inválido: {destino}")));
    }
    Ok(Receita {
        versao: Versao::ler(&campo("versao")?).ok_or_else(|| erro("versão inválida".into()))?,
        descricao: campo("descricao")?,
        essencial: logico("essencial"),
        programa,
        dados,
        comandos_do_base: logico("comandos_do_base"),
        adulterado: logico("adulterado"),
        quebrado: false,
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
        if let Some(programa) = &r.programa
            && programa != "nucleo"
            && !programas::PROGRAMAS.contains(&programa.as_str())
        {
            return Err(format!(
                "a receita {} usa o programa {programa}, que o xtask não compila",
                r.nome
            ));
        }
    }
    Ok(lidas)
}

/// Os arquivos de uma pasta de dados, em ordem: `(destino/nome, bytes)`.
fn arquivos_da_pasta(pasta: &str, destino: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let caminho = caminhos::raiz().join(pasta);
    let mut nomes: Vec<String> = fs::read_dir(&caminho)
        .map_err(|e| format!("lendo {}: {e}", caminho.display()))?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.') && n != "LEIA.md")
        .collect();
    nomes.sort();
    nomes
        .into_iter()
        .map(|nome| {
            let dados =
                fs::read(caminho.join(&nome)).map_err(|e| format!("lendo {pasta}/{nome}: {e}"))?;
            Ok((format!("{destino}/{nome}"), dados))
        })
        .collect()
}

/// Os arquivos das receitas só de dados (as fontes), com o caminho dentro
/// do sistema (`dados/fontes/Inter-Regular.ttf`). A imagem também os leva,
/// para a sessão de teste ter as fontes antes de instalar.
pub fn arquivos_de_dados() -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut todos = Vec::new();
    for r in receitas()? {
        if let Some((pasta, destino)) = &r.dados {
            todos.extend(arquivos_da_pasta(pasta, destino)?);
        }
    }
    Ok(todos)
}

/// O manifesto e os arquivos de uma receita.
fn montar(receita: &Receita, arq: Arq, programas_compilados: &Path) -> Result<Vec<u8>, String> {
    let manifesto = |arquivos| Manifesto {
        nome: receita.nome.clone(),
        versao: receita.versao,
        arquitetura: arq.to_string(),
        descricao: receita.descricao.clone(),
        essencial: receita.essencial,
        dependencias: receita.dependencias.clone(),
        bibliotecas: Vec::new(),
        arquivos,
    };
    // Uma receita só de dados leva os arquivos da pasta.
    if let Some((pasta, destino)) = &receita.dados {
        let arquivos = arquivos_da_pasta(pasta, destino)?;
        let lista = arquivos
            .iter()
            .map(|(caminho, _)| Arquivo {
                caminho: caminho.clone(),
                conteudo: Conteudo::Dados {
                    sha256: String::new(),
                    modo: 0o644,
                },
            })
            .collect();
        return libupa::pacote::montar(&manifesto(lista), &arquivos);
    }
    let programa = receita.programa.as_deref().unwrap_or_default();
    // O pacote do núcleo leva os arquivos de boot (ver `arquivos_de_boot`).
    if programa == "nucleo" {
        let mut boot = arquivos_de_boot(arq, programas_compilados)?;
        if receita.quebrado {
            quebrar_nucleo(arq, &mut boot)?;
        }
        let lista = boot
            .iter()
            .map(|(caminho, _)| Arquivo {
                caminho: caminho.clone(),
                conteudo: Conteudo::Dados {
                    sha256: String::new(),
                    modo: 0o644,
                },
            })
            .collect();
        return libupa::pacote::montar(&manifesto(lista), &boot);
    }
    let caminho = programas_compilados.join(programa);
    let dados = fs::read(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    let principal = format!("bin/{programa}");
    let mut arquivos = vec![Arquivo {
        caminho: principal.clone(),
        conteudo: Conteudo::Dados {
            sha256: String::new(),
            modo: programas::modo_do_programa(programa),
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
    libupa::pacote::montar(&manifesto(arquivos), &[(principal, dados)])
}

/// Compila os programas e monta os pacotes, o índice assinado e o disco do
/// repositório da arquitetura. Devolve o caminho do disco.
pub fn empacotar(arq: Arq, release: bool) -> Result<PathBuf, String> {
    crate::imagem::compilar_nucleo(arq, release)?;
    programas::gerar_initrd(arq, release)?;
    empacotar_compilados(arq, &programas::pasta_compilados(arq, release))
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
        None,
        |_| {},
    )?;
    let disco = repositorio(arq);
    let mut no_disco: Vec<(String, Vec<u8>)> = no_disco
        .into_iter()
        .map(|(nome, dados)| (format!("{arq}/{nome}"), dados))
        .collect();
    // A loja do teste (Etapa 15), se o `testar` publicou uma, ao lado do
    // sistema: o `upa` procura em `/repositorio/loja/<arquitetura>`.
    let loja = pasta_da_loja().join(arq.to_string());
    if let Ok(entradas) = fs::read_dir(&loja) {
        let mut nomes: Vec<String> = entradas
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        nomes.sort();
        for nome in nomes {
            let dados = fs::read(loja.join(&nome)).map_err(|e| format!("lendo {nome}: {e}"))?;
            no_disco.push((format!("loja/{arq}/{nome}"), dados));
        }
    }
    let no_disco_total: usize = no_disco.iter().map(|(_, d)| d.len()).sum();
    let mib = (no_disco_total * 2 / (1024 * 1024) + 4).clamp(8, 128);
    fs::write(&disco, ext2::criar_com(mib, ROTULO, &no_disco)?)
        .map_err(|e| format!("gravando {}: {e}", disco.display()))?;
    let falhas = falhas_de_teste();
    publicar(
        arq,
        compilados,
        &pasta_atualizada(arq),
        versao + 1,
        Some(&falhas),
        |r| {
            if r.nome == "ola" {
                r.versao = VERSAO_ATUALIZADA;
            }
        },
    )?;
    // A loja ao lado do repositório atualizado, com o ola-loja recompilado
    // com a biblioteca corrigida (ver `sdk::loja_de_teste`).
    let corrigida = pasta_da_loja_corrigida().join(arq.to_string());
    if let Ok(entradas) = fs::read_dir(&corrigida) {
        let destino = pasta_atualizada(arq).join("loja");
        fs::create_dir_all(&destino).map_err(|e| format!("criando {}: {e}", destino.display()))?;
        for e in entradas.filter_map(Result::ok) {
            fs::copy(e.path(), destino.join(e.file_name()))
                .map_err(|err| format!("copiando {}: {err}", e.path().display()))?;
        }
    }
    publicar(
        arq,
        compilados,
        &pasta_quebrada(arq),
        versao + 2,
        Some(&falhas),
        |r| {
            if r.nome == "ola" {
                r.versao = VERSAO_ATUALIZADA;
            }
            if r.nome == "nucleo" {
                r.versao = VERSAO_QUEBRADA;
                r.quebrado = true;
            }
        },
    )?;
    println!(
        "Pacotes de {arq}: {quantos} pacotes, {} KiB, em {}",
        total.div_ceil(1024),
        saida.join(arq.to_string()).display()
    );
    Ok(disco)
}

/// A biblioteca que o `ola-loja` do teste usa: a 0.1.0 tem uma falha grave
/// na lista do repositório atualizado, e a 0.1.1 é a corrigida.
pub const BIBLIOTECA_DE_TESTE: &str = "biblioteca-de-teste";

/// A lista de falhas conhecidas dos repositórios atualizado e quebrado do
/// teste (Etapa 15).
pub fn falhas_de_teste() -> String {
    libupa::falhas::Falhas {
        versao: 1,
        lista: vec![libupa::falhas::Falha {
            id: "TESTE-2027-0001".into(),
            biblioteca: BIBLIOTECA_DE_TESTE.into(),
            titulo: "falha de teste".into(),
            gravidade: libupa::falhas::Gravidade::Grave,
            explorada: false,
            corrigidas: vec![libupa::versao::Requisito::ler(">=0.1.1").expect("requisito")],
            sem_falha: Vec::new(),
            alcanca: vec!["rede".into()],
        }],
    }
    .texto()
}

/// A versão do `ola` no repositório atualizado do teste.
pub const VERSAO_ATUALIZADA: Versao = Versao {
    maior: 0,
    menor: 2,
    correcao: 0,
};

/// A versão do núcleo quebrado do teste da volta sozinha.
pub const VERSAO_QUEBRADA: Versao = Versao {
    maior: 0,
    menor: 9,
    correcao: 0,
};

/// O repositório do teste da volta sozinha: o atualizado, mais um núcleo
/// 0.9.0 que trava na entrada.
pub fn pasta_quebrada(arq: Arq) -> PathBuf {
    caminhos::saida()
        .join("pacotes")
        .join(format!("{arq}-quebrado"))
}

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
    falhas: Option<&str>,
    ajustar: impl Fn(&mut Receita),
) -> Result<Publicado, String> {
    let c = chaves()?;
    montar_repositorio(
        arq,
        compilados,
        pasta,
        versao,
        ajustar,
        &c.publicacao,
        &c.lista,
        &c.lista_sig,
        falhas,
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
    // A lista de falhas conhecidas de verdade (`pacotes/falhas.toml`, feita
    // com `upaon-loja falhas-do-rustsec`), se existe.
    let caminho = caminhos::raiz().join("pacotes").join("falhas.toml");
    let falhas = fs::read_to_string(&caminho).ok();
    if let Some(f) = &falhas {
        libupa::falhas::Falhas::ler(f).map_err(|e| format!("{}: {e}", caminho.display()))?;
    }
    montar_repositorio(
        arq,
        compilados,
        pasta,
        versao,
        |_| {},
        publicacao,
        chaves,
        chaves_sig,
        falhas.as_deref(),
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
    falhas: Option<&str>,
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
            titulo: String::new(),
            desenvolvedor: String::new(),
            permissoes: Vec::new(),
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
    if let Some(falhas) = falhas {
        arquivos.push((
            "falhas.sig".into(),
            upa_assinar::assinar(publicacao, falhas.as_bytes()).into_bytes(),
        ));
        arquivos.push(("falhas.toml".into(), falhas.as_bytes().to_vec()));
    }
    let mut total = 0;
    for (nome, dados) in &arquivos {
        let caminho = pasta.join(nome);
        fs::write(&caminho, dados).map_err(|e| format!("gravando {}: {e}", caminho.display()))?;
        total += dados.len();
    }
    Ok((total, indice.pacotes.len(), arquivos))
}

/// A pasta da loja do teste (Etapa 15).
pub fn pasta_da_loja() -> PathBuf {
    caminhos::saida().join("loja")
}

/// A loja do repositório atualizado do teste, com o app recompilado.
pub fn pasta_da_loja_corrigida() -> PathBuf {
    caminhos::saida().join("loja-corrigida")
}

/// Os nomes dos pacotes do sistema (as receitas): nenhum app da loja pode
/// ter um deles.
pub fn nomes_do_sistema() -> Result<Vec<String>, String> {
    Ok(receitas()?.into_iter().map(|r| r.nome).collect())
}

/// As chaves de desenvolvimento da loja: `loja.chave`, que assina o índice
/// da loja, e a lista de chaves da loja (`uso = "loja"`) assinada pela
/// chave raiz de desenvolvimento.
pub fn assinatura_da_loja() -> Result<upaon_loja::Assinatura, String> {
    let raiz = upa_assinar::ler_ou_criar(&pasta_chaves().join("raiz.chave"))?;
    let chave = upa_assinar::ler_ou_criar(&pasta_chaves().join("loja.chave"))?;
    let lista = upaon_loja::lista_de_chaves(&upa_assinar::publica(&chave));
    let lista_sig = upa_assinar::assinar(&raiz, lista.as_bytes());
    Ok(upaon_loja::Assinatura {
        chave,
        lista,
        lista_sig,
    })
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
        // Todo programa do sistema (menos os de teste do monitor e o
        // instalador, que só serve na imagem) tem um pacote essencial.
        for programa in programas::PROGRAMAS {
            if ["ola", "contar", "provas", "instalar", "instalador"].contains(programa) {
                continue;
            }
            assert!(
                lidas
                    .iter()
                    .any(|r| r.programa.as_deref() == Some(*programa) && r.essencial),
                "falta o pacote de {programa}"
            );
        }
        // As fontes vêm num pacote só de dados, com a licença de cada uma.
        let fontes = lidas.iter().find(|r| r.nome == "fontes").unwrap();
        assert!(fontes.essencial && fontes.programa.is_none());
        let arquivos = arquivos_de_dados().unwrap();
        for nome in [
            "Inter-Regular.ttf",
            "Inter-SemiBold.ttf",
            "NotoSans-Regular.ttf",
            "JetBrainsMono-Regular.ttf",
            "LICENCA-Inter.txt",
            "LICENCA-Noto.txt",
            "LICENCA-JetBrainsMono.txt",
        ] {
            assert!(
                arquivos
                    .iter()
                    .any(|(c, _)| c == &format!("dados/fontes/{nome}")),
                "falta {nome}"
            );
        }
    }
}
