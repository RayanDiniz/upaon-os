//! Chamadas de sistema: a porta de entrada dos programas no núcleo.
//!
//! A entrada de cada arquitetura (`svc` no ARM, `syscall` no x86_64) pega o
//! número e os argumentos dos registros e chama `tratar`. Os números e os
//! códigos de erro vêm do pacote `upaon-abi`, o mesmo que a `libupaon` usa;
//! a descrição de cada chamada está em `docs/09-processos.md`.
//!
//! Todo endereço que vem de um programa é conferido antes de usado: ele
//! precisa estar na metade baixa, mapeado para o programa e, se o núcleo for
//! escrever, gravável pelo programa. O núcleo copia os bytes pelo mapa
//! direto da memória física, nunca pelo endereço que o programa passou.
//!
//! As chamadas que podem esperar (`ler`, `escrever` num canal, `esperar`,
//! `dormir`) não guardam nada do heap na pilha enquanto esperam: se o
//! processo for encerrado esperando, a pilha some sem rodar destrutores.

mod memoria_do_programa;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::Write;

use upaon_abi::{InfoArquivo, chamada, erro, memoria::MAXIMO_ARGUMENTOS};

use crate::arquivos::{self, Aberto, caminho};
use crate::trava::Trava;
use crate::{arq, proc, tempo, texto};
use memoria_do_programa::{conferir, escrever_bytes, ler_bytes, ler_texto};

/// Pedaço de bytes que passa pela pilha do núcleo de cada vez.
const PEDACO: usize = 512;

/// Atende uma chamada de sistema e devolve a resposta para o programa.
pub fn tratar(numero: usize, argumentos: [u64; 6]) -> isize {
    let [a, b, c, d, e, _] = argumentos;
    let resposta = match numero {
        chamada::SAIR => proc::sair(a as i64),
        chamada::ESCREVER => escrever(a as usize, b, c as usize),
        chamada::LER => ler(a as usize, b, c as usize),
        chamada::MEU_PID => Ok(proc::atual() as isize),
        chamada::DORMIR => {
            let ms = a.min(u64::MAX / tempo::TIQUES_POR_SEGUNDO);
            // Arredonda para cima e soma um tique, porque o tique atual já
            // começou: dormir 50 ms nunca dura menos de 50 ms.
            let tiques = (ms * tempo::TIQUES_POR_SEGUNDO).div_ceil(1000) + 1;
            proc::dormir(tiques);
            Ok(0)
        }
        chamada::TEMPO => Ok((tempo::tiques() * 1000 / tempo::TIQUES_POR_SEGUNDO) as isize),
        chamada::INFO_SISTEMA => info_sistema(a, b as usize),
        chamada::CEDER => {
            proc::ceder();
            Ok(0)
        }
        chamada::ABRIR => abrir(a, b as usize, c as usize),
        chamada::FECHAR => fechar(a as usize),
        chamada::POSICIONAR => posicionar(a as usize, b as i64, c),
        chamada::INFO_ARQUIVO => info_arquivo(a, b as usize, c),
        chamada::LISTAR_PASTA => listar_pasta(a, b as usize, c, d as usize),
        chamada::CRIAR_PASTA => caminho_do_programa(a, b as usize)
            .and_then(|c| arquivos::criar_pasta(&c))
            .map(|_| 0),
        chamada::REMOVER => caminho_do_programa(a, b as usize)
            .and_then(|c| arquivos::remover(&c))
            .map(|_| 0),
        chamada::RENOMEAR => renomear(a, b as usize, c, d as usize),
        chamada::CRIAR_PROCESSO => criar_processo(a, b as usize, c, d as usize, e),
        chamada::ESPERAR => esperar(a as proc::Pid, b, c != 0),
        chamada::MATAR => matar(a as proc::Pid),
        chamada::CRIAR_CANAL => criar_canal(a),
        chamada::DUPLICAR => duplicar(a as usize, b as usize),
        chamada::MUDAR_PASTA => mudar_pasta(a, b as usize),
        chamada::PASTA_ATUAL => {
            let pasta = proc::pasta_atual();
            escrever_resposta(a, b as usize, pasta.as_bytes())
        }
        chamada::MAPEAR => mapear(a),
        chamada::DESLIGAR => {
            crate::logln!(
                "Desligando, a pedido do processo {}. Até logo.",
                proc::atual()
            );
            arquivos::descarregar_tudo();
            arq::desligar()
        }
        chamada::REINICIAR => {
            crate::logln!("Reiniciando, a pedido do processo {}.", proc::atual());
            arquivos::descarregar_tudo();
            arq::reiniciar()
        }
        chamada::MONTAR => montar(a, b as usize, c, d as usize),
        chamada::DESMONTAR => caminho_do_programa(a, b as usize)
            .and_then(|c| arquivos::desmontar(&c))
            .map(|_| 0),
        chamada::MODO_CONSOLE => {
            crate::console::modo_cru(if a != 0 { proc::atual() } else { 0 });
            Ok(0)
        }
        _ => Err(erro::CHAMADA_DESCONHECIDA),
    };
    resposta.unwrap_or_else(|codigo| codigo)
}

type Resposta = Result<isize, isize>;

/// Lê um caminho do programa e junta com a pasta atual.
fn caminho_do_programa(endereco: u64, tamanho: usize) -> Result<String, isize> {
    let texto = ler_texto(endereco, tamanho, caminho::MAXIMO)?;
    caminho::normalizar(&proc::pasta_atual(), &texto)
}

/// Escreve `bytes` no espaço do programa, ou `ESPACO_PEQUENO`.
fn escrever_resposta(endereco: u64, tamanho: usize, bytes: &[u8]) -> Resposta {
    if bytes.len() > tamanho {
        return Err(erro::ESPACO_PEQUENO);
    }
    escrever_bytes(endereco, bytes)?;
    Ok(bytes.len() as isize)
}

fn escrever(descritor: usize, endereco: u64, tamanho: usize) -> Resposta {
    proc::descritor(descritor).ok_or(erro::DESCRITOR_INVALIDO)?;
    // Confere o pedido inteiro antes de escrever qualquer parte.
    conferir(endereco, tamanho, false)?;
    let mut feito = 0;
    while feito < tamanho {
        let n = PEDACO.min(tamanho - feito);
        let mut pedaco = [0u8; PEDACO];
        ler_bytes(endereco + feito as u64, &mut pedaco[..n])?;
        let mut dentro = 0;
        while dentro < n {
            match arquivos::aberto::escrever(descritor, &pedaco[dentro..n]) {
                Ok(k) => dentro += k,
                Err(e) if feito + dentro == 0 => return Err(e),
                Err(_) => return Ok((feito + dentro) as isize),
            }
        }
        feito += n;
    }
    Ok(feito as isize)
}

fn ler(descritor: usize, endereco: u64, tamanho: usize) -> Resposta {
    proc::descritor(descritor).ok_or(erro::DESCRITOR_INVALIDO)?;
    conferir(endereco, tamanho, true)?;
    let mut pedaco = [0u8; PEDACO];
    let n = PEDACO.min(tamanho);
    let lidos = arquivos::aberto::ler(descritor, &mut pedaco[..n])?;
    escrever_bytes(endereco, &pedaco[..lidos])?;
    Ok(lidos as isize)
}

/// `info_sistema(endereco, tamanho)`: escreve "Upaon <versão> (<arq>)",
/// cortando no tamanho dado.
fn info_sistema(endereco: u64, tamanho: usize) -> Resposta {
    let mut info = texto::TextoFixo::<64>::new();
    let _ = write!(info, "Upaon {} ({})", crate::VERSAO, arq::NOME);
    let bytes = info.como_str().as_bytes();
    let n = bytes.len().min(tamanho);
    escrever_bytes(endereco, &bytes[..n])?;
    Ok(n as isize)
}

fn abrir(endereco: u64, tamanho: usize, modo: usize) -> Resposta {
    let caminho = caminho_do_programa(endereco, tamanho)?;
    let descritor = arquivos::abrir(&caminho, modo)?;
    Ok(proc::instalar_descritor(descritor) as isize)
}

fn fechar(descritor: usize) -> Resposta {
    match proc::trocar_descritor(descritor, None) {
        Ok(Some(antigo)) => {
            // Fechado fora da trava do agendador (pode acordar alguém).
            drop(antigo);
            Ok(0)
        }
        _ => Err(erro::DESCRITOR_INVALIDO),
    }
}

fn posicionar(descritor: usize, deslocamento: i64, de_onde: u64) -> Resposta {
    let descritor = proc::descritor(descritor).ok_or(erro::DESCRITOR_INVALIDO)?;
    let nova = descritor.pegar().posicionar(deslocamento, de_onde)?;
    Ok(nova as isize)
}

fn info_arquivo(endereco: u64, tamanho: usize, destino: u64) -> Resposta {
    let caminho = caminho_do_programa(endereco, tamanho)?;
    let (tipo, tamanho) = arquivos::info(&caminho)?;
    let info = InfoArquivo {
        tipo: tipo as u64,
        tamanho,
    };
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&info.tipo.to_le_bytes());
    bytes[8..].copy_from_slice(&info.tamanho.to_le_bytes());
    escrever_bytes(destino, &bytes)?;
    Ok(0)
}

fn listar_pasta(endereco: u64, tamanho: usize, destino: u64, espaco: usize) -> Resposta {
    let caminho = caminho_do_programa(endereco, tamanho)?;
    let mut saida = Vec::new();
    for (tipo, nome) in arquivos::listar(&caminho)? {
        saida.push(tipo);
        saida.extend_from_slice(nome.as_bytes());
        saida.push(0);
    }
    escrever_resposta(destino, espaco, &saida)
}

fn renomear(de: u64, tamanho_de: usize, para: u64, tamanho_para: usize) -> Resposta {
    let de = caminho_do_programa(de, tamanho_de)?;
    let para = caminho_do_programa(para, tamanho_para)?;
    arquivos::renomear(&de, &para)?;
    Ok(0)
}

fn criar_processo(
    endereco: u64,
    tamanho: usize,
    argumentos: u64,
    tamanho_argumentos: usize,
    descritores: u64,
) -> Resposta {
    let caminho = caminho_do_programa(endereco, tamanho)?;
    if tamanho_argumentos > MAXIMO_ARGUMENTOS {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut args = alloc::vec![0u8; tamanho_argumentos];
    ler_bytes(argumentos, &mut args)?;
    let nome = caminho::separar(&caminho).1;
    if args.is_empty() {
        args.extend_from_slice(nome.as_bytes());
        args.push(0);
    }
    // Entrada, saída e erros do processo novo.
    let mut numeros = [-1i64; 3];
    if descritores != 0 {
        let mut bytes = [0u8; 24];
        ler_bytes(descritores, &mut bytes)?;
        for (i, numero) in numeros.iter_mut().enumerate() {
            *numero = i64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().expect("8 bytes"));
        }
    }
    let mut herdados: [Option<arquivos::Descritor>; 3] = [None, None, None];
    for (i, numero) in numeros.iter().enumerate() {
        herdados[i] = if *numero < 0 {
            proc::descritor(i)
        } else {
            Some(proc::descritor(*numero as usize).ok_or(erro::DESCRITOR_INVALIDO)?)
        };
    }
    let programa = arquivos::ler_programa(&caminho)?;
    let pasta = proc::pasta_atual();
    let partida = proc::Partida {
        nome,
        argumentos: &args,
        descritores: herdados,
        pasta: &pasta,
    };
    match proc::criar_de(programa.bytes(), partida) {
        Ok(pid) => Ok(pid as isize),
        Err(proc::ErroCriar::NaoEncontrado) => Err(erro::NAO_ENCONTRADO),
        Err(proc::ErroCriar::Elf(_)) => Err(erro::NAO_EXECUTAVEL),
        Err(proc::ErroCriar::SemMemoria) => Err(erro::SEM_MEMORIA),
    }
}

fn esperar(pid: proc::Pid, destino: u64, sem_bloquear: bool) -> Resposta {
    conferir(destino, 8, true)?;
    let fim = if sem_bloquear {
        match proc::recolher(pid) {
            Some(fim) => fim,
            None if proc::tem_filho(pid) => return Ok(0),
            None => return Err(erro::PROCESSO_INVALIDO),
        }
    } else {
        proc::esperar(pid).ok_or(erro::PROCESSO_INVALIDO)?
    };
    escrever_bytes(destino, &fim.codigo.to_le_bytes())?;
    Ok(fim.pid as isize)
}

fn matar(pid: proc::Pid) -> Resposta {
    let mut motivo = texto::TextoFixo::<64>::new();
    let _ = write!(motivo, "encerrado pelo processo {}", proc::atual());
    if proc::matar(pid, motivo.como_str()) {
        Ok(0)
    } else {
        Err(erro::PROCESSO_INVALIDO)
    }
}

fn criar_canal(destino: u64) -> Resposta {
    conferir(destino, 16, true)?;
    let (leitura, escrita) = arquivos::canal::criar();
    let leitura = proc::instalar_descritor(Arc::new(Trava::new(Aberto::Leitura(leitura))));
    let escrita = proc::instalar_descritor(Arc::new(Trava::new(Aberto::Escrita(escrita))));
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&(leitura as i64).to_le_bytes());
    bytes[8..].copy_from_slice(&(escrita as i64).to_le_bytes());
    escrever_bytes(destino, &bytes)?;
    Ok(0)
}

fn duplicar(de: usize, para: usize) -> Resposta {
    let descritor = proc::descritor(de).ok_or(erro::DESCRITOR_INVALIDO)?;
    let antigo =
        proc::trocar_descritor(para, Some(descritor)).map_err(|_| erro::DESCRITOR_INVALIDO)?;
    drop(antigo);
    Ok(para as isize)
}

fn montar(origem: u64, tamanho_origem: usize, pasta: u64, tamanho_pasta: usize) -> Resposta {
    let origem = ler_texto(origem, tamanho_origem, caminho::MAXIMO)?;
    let pasta = caminho_do_programa(pasta, tamanho_pasta)?;
    arquivos::montar(&origem, &pasta).map(|_| 0)
}

fn mudar_pasta(endereco: u64, tamanho: usize) -> Resposta {
    let caminho = caminho_do_programa(endereco, tamanho)?;
    match arquivos::info(&caminho)? {
        (upaon_abi::tipo::PASTA, _) => {
            proc::mudar_pasta(caminho);
            Ok(0)
        }
        _ => Err(erro::NAO_E_PASTA),
    }
}

fn mapear(tamanho: u64) -> Resposta {
    const MAXIMO: u64 = 1 << 30;
    if tamanho == 0 || tamanho > MAXIMO {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    proc::mapear(tamanho)
        .map(|endereco| endereco as isize)
        .ok_or(erro::SEM_MEMORIA)
}
