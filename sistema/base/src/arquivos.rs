//! Comandos de arquivos e pastas.

use alloc::format;
use alloc::string::String;

use libupaon::abi::{descritor, tipo};
use libupaon::arquivos::{self, Arquivo};
use libupaon::{eimprimirln, imprimirln};

use crate::opcoes;

/// O último pedaço de um caminho.
fn nome_de(caminho: &str) -> &str {
    caminho
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(caminho)
}

fn juntar(pasta: &str, nome: &str) -> String {
    if pasta.ends_with('/') {
        format!("{pasta}{nome}")
    } else {
        format!("{pasta}/{nome}")
    }
}

pub fn lista(args: &[&str]) -> i32 {
    let (letras, mut caminhos) = opcoes(args);
    let longo = letras.contains('l');
    let ocultos = letras.contains('a');
    if caminhos.is_empty() {
        caminhos.push(".");
    }
    let varios = caminhos.len() > 1;
    let mut codigo = 0;
    for (i, caminho) in caminhos.iter().enumerate() {
        let info = match arquivos::info(caminho) {
            Ok(info) => info,
            Err(e) => {
                eimprimirln!("lista: {caminho}: {e}");
                codigo = 1;
                continue;
            }
        };
        let contas = if longo {
            libcontas::Contas::ler().unwrap_or_default()
        } else {
            libcontas::Contas::default()
        };
        if info.tipo != tipo::PASTA as u64 {
            mostrar(caminho, info.tipo as u8, longo.then_some(&info), &contas);
            continue;
        }
        if varios {
            if i > 0 {
                imprimirln!();
            }
            imprimirln!("{caminho}:");
        }
        match arquivos::listar(caminho) {
            Ok(entradas) => {
                for entrada in entradas {
                    if entrada.nome.starts_with('.') && !ocultos {
                        continue;
                    }
                    let info = if longo {
                        arquivos::info(&juntar(caminho, &entrada.nome)).ok()
                    } else {
                        None
                    };
                    mostrar(&entrada.nome, entrada.tipo, info.as_ref(), &contas);
                }
            }
            Err(e) => {
                eimprimirln!("lista: {caminho}: {e}");
                codigo = 1;
            }
        }
    }
    codigo
}

/// Uma linha do `lista`. Com `info` (o `-l`): tipo, permissões, dono,
/// grupo e tamanho.
fn mostrar(
    nome: &str,
    tipo_: u8,
    info: Option<&libupaon::abi::InfoArquivo>,
    contas: &libcontas::Contas,
) {
    let barra = if tipo_ == tipo::PASTA { "/" } else { "" };
    if let Some(info) = info {
        let letra = match tipo_ {
            tipo::PASTA => 'p',
            tipo::DISPOSITIVO => 'd',
            _ => '-',
        };
        imprimirln!(
            "{letra}{} {:<8} {:<8} {:>9}  {nome}{barra}",
            libcontas::texto_permissoes(info.modo),
            contas.nome_do_usuario(info.dono),
            contas.nome_do_grupo(info.grupo),
            info.tamanho
        );
    } else {
        imprimirln!("{nome}{barra}");
    }
}

/// Copia tudo de um descritor para a saída padrão.
fn copiar_para_saida(origem: &Arquivo) -> Result<(), libupaon::Erro> {
    let mut espaco = [0u8; 512];
    loop {
        let n = origem.ler(&mut espaco)?;
        if n == 0 {
            return Ok(());
        }
        libupaon::escrever_tudo(descritor::SAIDA, &espaco[..n])?;
    }
}

pub fn mostra(args: &[&str]) -> i32 {
    if args.is_empty() {
        let entrada = Arquivo::do_descritor(descritor::ENTRADA);
        return copiar_para_saida(&entrada).map_or(1, |_| 0);
    }
    let mut codigo = 0;
    for caminho in args {
        let resultado = Arquivo::ler_de(caminho).and_then(|a| copiar_para_saida(&a));
        if let Err(e) = resultado {
            eimprimirln!("mostra: {caminho}: {e}");
            codigo = 1;
        }
    }
    codigo
}

pub fn onde(_args: &[&str]) -> i32 {
    imprimirln!("{}", arquivos::pasta_atual());
    0
}

pub fn pasta(args: &[&str]) -> i32 {
    let (letras, caminhos) = opcoes(args);
    let com_pais = letras.contains('p');
    let mut codigo = 0;
    for caminho in caminhos {
        let resultado = if com_pais {
            let mut parcial = String::new();
            if caminho.starts_with('/') {
                parcial.push('/');
            }
            let mut ultimo = Ok(());
            for parte in caminho.split('/').filter(|p| !p.is_empty()) {
                parcial.push_str(parte);
                ultimo = match arquivos::criar_pasta(&parcial) {
                    Err(libupaon::Erro::JaExiste) => Ok(()),
                    outro => outro,
                };
                parcial.push('/');
            }
            ultimo
        } else {
            arquivos::criar_pasta(caminho)
        };
        if let Err(e) = resultado {
            eimprimirln!("pasta: {caminho}: {e}");
            codigo = 1;
        }
    }
    codigo
}

pub fn tirapasta(args: &[&str]) -> i32 {
    let mut codigo = 0;
    for caminho in args {
        let resultado = match arquivos::info(caminho) {
            Ok(i) if i.tipo != tipo::PASTA as u64 => Err(libupaon::Erro::NaoEPasta),
            Ok(_) => arquivos::remover(caminho),
            Err(e) => Err(e),
        };
        if let Err(e) = resultado {
            eimprimirln!("tirapasta: {caminho}: {e}");
            codigo = 1;
        }
    }
    codigo
}

fn remover_tudo(caminho: &str) -> Result<(), libupaon::Erro> {
    if arquivos::info(caminho)?.tipo == tipo::PASTA as u64 {
        for entrada in arquivos::listar(caminho)? {
            remover_tudo(&juntar(caminho, &entrada.nome))?;
        }
    }
    arquivos::remover(caminho)
}

pub fn apaga(args: &[&str]) -> i32 {
    let (letras, caminhos) = opcoes(args);
    let recursivo = letras.contains('r');
    let mut codigo = 0;
    for caminho in caminhos {
        let resultado = match arquivos::info(caminho) {
            Ok(i) if i.tipo == tipo::PASTA as u64 && !recursivo => Err(libupaon::Erro::EPasta),
            Ok(_) if recursivo => remover_tudo(caminho),
            Ok(_) => arquivos::remover(caminho),
            Err(e) => Err(e),
        };
        if let Err(e) = resultado {
            eimprimirln!("apaga: {caminho}: {e}");
            codigo = 1;
        }
    }
    codigo
}

pub fn novo(args: &[&str]) -> i32 {
    let mut codigo = 0;
    for caminho in args {
        let resultado = Arquivo::abrir(
            caminho,
            libupaon::abi::modo::ESCREVER | libupaon::abi::modo::CRIAR,
        );
        if let Err(e) = resultado {
            eimprimirln!("novo: {caminho}: {e}");
            codigo = 1;
        }
    }
    codigo
}

/// Se o destino é uma pasta, o arquivo vai para dentro dela.
fn destino_final(origem: &str, destino: &str) -> String {
    match arquivos::info(destino) {
        Ok(i) if i.tipo == tipo::PASTA as u64 => juntar(destino, nome_de(origem)),
        _ => String::from(destino),
    }
}

pub fn copia(args: &[&str]) -> i32 {
    let [origem, destino] = args else {
        eimprimirln!("Uso: copia <origem> <destino>");
        return 1;
    };
    let destino = destino_final(origem, destino);
    match copiar_arquivo(origem, &destino) {
        Ok(()) => 0,
        Err(e) => {
            eimprimirln!("copia: {e}");
            1
        }
    }
}

/// Copia o conteúdo e as permissões (sem a marca `COMO_DONO`, como o `cp`
/// do Unix): um programa copiado continua executável.
fn copiar_arquivo(origem: &str, destino: &str) -> Result<(), libupaon::Erro> {
    let dados = arquivos::ler_arquivo(origem)?;
    let novo = arquivos::info(destino).is_err();
    Arquivo::criar(destino)?.escrever(&dados)?;
    if novo && let Ok(info) = arquivos::info(origem) {
        let _ = arquivos::mudar_permissoes(destino, info.modo & 0o777);
    }
    Ok(())
}

pub fn mover(args: &[&str]) -> i32 {
    let [origem, destino] = args else {
        eimprimirln!("Uso: move <origem> <destino>");
        return 1;
    };
    let destino = destino_final(origem, destino);
    let resultado = match arquivos::renomear(origem, &destino) {
        // De um sistema de arquivos para outro (da memória para o disco,
        // por exemplo): copia e apaga o original. Só para arquivos.
        Err(libupaon::Erro::NaoSuportado) => {
            copiar_arquivo(origem, &destino).and_then(|_| arquivos::remover(origem))
        }
        outro => outro,
    };
    match resultado {
        Ok(()) => 0,
        Err(e) => {
            eimprimirln!("move: {e}");
            1
        }
    }
}

pub fn monta(args: &[&str]) -> i32 {
    match args {
        [] => match arquivos::ler_arquivo("/info/montagens") {
            Ok(texto) => {
                libupaon::imprimir!("{}", String::from_utf8_lossy(&texto));
                0
            }
            Err(e) => {
                eimprimirln!("monta: {e}");
                1
            }
        },
        [origem, pasta] => match arquivos::montar(origem, pasta) {
            Ok(()) => 0,
            Err(e) => {
                eimprimirln!("monta: {origem} em {pasta}: {e}");
                1
            }
        },
        _ => {
            eimprimirln!("Uso: monta [<disco ou rotulo=nome> <pasta>]");
            1
        }
    }
}

pub fn desmonta(args: &[&str]) -> i32 {
    let [pasta] = args else {
        eimprimirln!("Uso: desmonta <pasta>");
        return 1;
    };
    match arquivos::desmontar(pasta) {
        Ok(()) => 0,
        Err(e) => {
            eimprimirln!("desmonta: {pasta}: {e}");
            1
        }
    }
}

pub fn discos(_args: &[&str]) -> i32 {
    match arquivos::ler_arquivo("/info/discos") {
        Ok(texto) => {
            libupaon::imprimir!("{}", String::from_utf8_lossy(&texto));
            0
        }
        Err(e) => {
            eimprimirln!("discos: {e}");
            1
        }
    }
}

/// `permissoes <modo> arquivo...` (chmod): o modo em octal (`644`,
/// `4755`), ou `+x` e `-x` para ligar ou tirar a execução de todos.
pub fn permissoes(args: &[&str]) -> i32 {
    let [modo, caminhos @ ..] = args else {
        eimprimirln!("Uso: permissoes <modo> <arquivo>...  (modo: 644, 755, +x, -x)");
        return 1;
    };
    if caminhos.is_empty() {
        eimprimirln!("Uso: permissoes <modo> <arquivo>...  (modo: 644, 755, +x, -x)");
        return 1;
    }
    let mut codigo = 0;
    for caminho in caminhos {
        let novo = match *modo {
            "+x" | "-x" => match arquivos::info(caminho) {
                Ok(info) if *modo == "+x" => info.modo | 0o111,
                Ok(info) => info.modo & !0o111,
                Err(e) => {
                    eimprimirln!("permissoes: {caminho}: {e}");
                    codigo = 1;
                    continue;
                }
            },
            octal => match u32::from_str_radix(octal, 8) {
                Ok(n) if n <= 0o7777 => n,
                _ => {
                    eimprimirln!("permissoes: modo inválido: {octal}");
                    return 1;
                }
            },
        };
        if let Err(e) = arquivos::mudar_permissoes(caminho, novo) {
            eimprimirln!("permissoes: {caminho}: {e}");
            codigo = 1;
        }
    }
    codigo
}

/// `dono <usuário>[:<grupo>] arquivo...` (chown). Só a raiz.
pub fn dono(args: &[&str]) -> i32 {
    let [quem, caminhos @ ..] = args else {
        eimprimirln!("Uso: dono <usuário>[:<grupo>] <arquivo>...");
        return 1;
    };
    if caminhos.is_empty() {
        eimprimirln!("Uso: dono <usuário>[:<grupo>] <arquivo>...");
        return 1;
    }
    let contas = libcontas::Contas::ler().unwrap_or_default();
    let (usuario, grupo) = match quem.split_once(':') {
        Some((u, g)) => (u, Some(g)),
        None => (*quem, None),
    };
    let uid = if usuario.is_empty() {
        None
    } else {
        match contas
            .conta(usuario)
            .map(|c| c.uid)
            .or(usuario.parse().ok())
        {
            Some(uid) => Some(uid),
            None => {
                eimprimirln!("dono: a conta {usuario} não existe");
                return 1;
            }
        }
    };
    let gid = match grupo {
        None | Some("") => None,
        Some(g) => match contas.grupo(g).map(|g| g.gid).or(g.parse().ok()) {
            Some(gid) => Some(gid),
            None => {
                eimprimirln!("dono: o grupo {g} não existe");
                return 1;
            }
        },
    };
    let mut codigo = 0;
    for caminho in caminhos {
        if let Err(e) = arquivos::mudar_dono(caminho, uid, gid) {
            match e {
                libupaon::Erro::SemPermissao => {
                    eimprimirln!("dono: {caminho}: só a raiz muda o dono (use elevar dono ...)")
                }
                e => eimprimirln!("dono: {caminho}: {e}"),
            }
            codigo = 1;
        }
    }
    codigo
}
