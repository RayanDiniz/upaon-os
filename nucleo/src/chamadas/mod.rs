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
//! As chamadas que podem esperar (`ler`, `escrever` num canal ou numa
//! conexão, `esperar`, `dormir`, as de rede) não guardam nada do heap na pilha enquanto esperam: se o
//! processo for encerrado esperando, a pilha some sem rodar destrutores.

mod memoria_do_programa;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use upaon_abi::{InfoArquivo, chamada, erro, memoria::MAXIMO_ARGUMENTOS};

use crate::arquivos::{self, Aberto, caminho};
use crate::trava::Trava;
use crate::{arq, proc, rede, tempo, texto};
use memoria_do_programa::{conferir, escrever_bytes, ler_bytes, ler_texto};

/// Pedaço de bytes que passa pela pilha do núcleo de cada vez.
const PEDACO: usize = 512;
/// Pedaço de `ler` e `escrever` em arquivos e discos.
const PEDACO_GRANDE: usize = 64 * 1024;

fn nunca_espera(descritor: usize) -> bool {
    proc::descritor(descritor).is_some_and(|d| d.pegar().nunca_espera())
}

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
        chamada::CRIAR_PROCESSO => ler_descritores(e)
            .and_then(|numeros| criar_processo(a, b as usize, c, d as usize, numeros, None)),
        chamada::CRIAR_COMO => criar_como(a, b as usize, c, d as usize, e),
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
        chamada::DESLIGAR | chamada::REINICIAR if !pode_desligar() => Err(erro::SEM_PERMISSAO),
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
        chamada::MODO_CONSOLE => modo_console(a, b as usize),
        chamada::CONFIGURAR_REDE => configurar_rede(a, b as usize, c, d, e),
        // Etapa 15: um app de fora só usa a internet com o sim da pessoa.
        chamada::CONECTAR | chamada::ESCUTAR | chamada::PING | chamada::RESOLVER
            if !proc::credenciais().pode(upaon_abi::acesso::REDE) =>
        {
            Err(erro::SEM_PERMISSAO)
        }
        chamada::CONECTAR => conectar(a, b),
        chamada::ESCUTAR => escutar(a),
        chamada::ACEITAR => aceitar(a as usize, b),
        chamada::PING => ping(a, b),
        chamada::RESOLVER => resolver(a, b as usize),
        chamada::QUEM_SOU => quem_sou(a),
        chamada::TROCAR_USUARIO => trocar_usuario(a, b, c, d as usize),
        chamada::MUDAR_PERMISSOES => caminho_do_programa(a, b as usize)
            .and_then(|caminho| {
                let modo = u32::try_from(c).map_err(|_| erro::ARGUMENTO_INVALIDO)?;
                arquivos::mudar_permissoes(&caminho, modo)
            })
            .map(|_| 0),
        chamada::MUDAR_DONO => caminho_do_programa(a, b as usize)
            .and_then(|caminho| {
                let numero = |n: u64| u32::try_from(n).map_err(|_| erro::ARGUMENTO_INVALIDO);
                arquivos::mudar_dono(&caminho, numero(c)?, numero(d)?)
            })
            .map(|_| 0),
        chamada::ALEATORIO => aleatorio(a, b as usize),
        chamada::LIGAR => ligar(a, b as usize, c, d as usize),
        chamada::RELOGIO => Ok(crate::tempo::agora() as isize),
        chamada::ABRIR_TELA => abrir_tela(a),
        chamada::TROCAR_QUADRO => crate::tela::trocar_quadro(
            proc::atual(),
            a as usize,
            b as usize,
            c as usize,
            d as usize,
        )
        .map(|_| 0),
        chamada::LER_EVENTOS => ler_eventos(a, b as usize, c),
        chamada::MODOS_TELA => modos_tela(a, b as usize),
        chamada::MUDAR_TELA => {
            if !proc::credenciais().raiz() {
                Err(erro::SEM_PERMISSAO)
            } else {
                crate::tela::mudar(proc::atual(), a as usize, b as usize).map(|_| 0)
            }
        }
        chamada::ENERGIA => energia(a as usize, b as usize),
        chamada::DAR_ACESSOS => dar_acessos(a as proc::Pid, b),
        chamada::SAIDAS_TELA => saidas_tela(a, b as usize),
        chamada::ARRUMAR_TELA => {
            if !proc::credenciais().raiz() {
                Err(erro::SEM_PERMISSAO)
            } else {
                arrumar_tela(a, b as usize)
            }
        }
        chamada::COMPARTILHAR => compartilhar(a, b as usize, c, d),
        chamada::DESMAPEAR => {
            if proc::desmapear_emprestada(a) {
                Ok(0)
            } else {
                Err(erro::ARGUMENTO_INVALIDO)
            }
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
    // Arquivos e discos não esperam: vão em pedaços grandes, do heap. O
    // resto (console, rede, canais) pode esperar, e o pedaço fica na pilha
    // (ver `arquivos::aberto::ler`).
    let mut grande = Vec::new();
    if tamanho > PEDACO && nunca_espera(descritor) {
        grande = vec![0u8; tamanho.min(PEDACO_GRANDE)];
    }
    let mut pequeno = [0u8; PEDACO];
    let pedaco: &mut [u8] = if grande.is_empty() {
        &mut pequeno
    } else {
        &mut grande
    };
    let mut feito = 0;
    while feito < tamanho {
        let n = pedaco.len().min(tamanho - feito);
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
    if tamanho > PEDACO && nunca_espera(descritor) {
        let mut pedaco = vec![0u8; tamanho.min(PEDACO_GRANDE)];
        let lidos = arquivos::aberto::ler(descritor, &mut pedaco)?;
        escrever_bytes(endereco, &pedaco[..lidos])?;
        return Ok(lidos as isize);
    }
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
    arquivos::info(&caminho)?;
    let meta = arquivos::metadados(&caminho)?;
    let info = InfoArquivo {
        tipo: meta.tipo as u64,
        tamanho: meta.tamanho,
        modo: meta.modo,
        dono: meta.dono,
        grupo: meta.grupo,
        _reservado: 0,
    };
    let mut bytes = [0u8; core::mem::size_of::<InfoArquivo>()];
    bytes[..8].copy_from_slice(&info.tipo.to_le_bytes());
    bytes[8..16].copy_from_slice(&info.tamanho.to_le_bytes());
    bytes[16..20].copy_from_slice(&info.modo.to_le_bytes());
    bytes[20..24].copy_from_slice(&info.dono.to_le_bytes());
    bytes[24..28].copy_from_slice(&info.grupo.to_le_bytes());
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

/// Os três descritores de `criar_processo` (-1 = o mesmo número deste
/// processo; sem a lista, todos -1).
fn ler_descritores(descritores: u64) -> Result<[i64; 3], isize> {
    let mut numeros = [-1i64; 3];
    if descritores != 0 {
        let mut bytes = [0u8; 24];
        ler_bytes(descritores, &mut bytes)?;
        for (i, numero) in numeros.iter_mut().enumerate() {
            *numero = i64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().expect("8 bytes"));
        }
    }
    Ok(numeros)
}

/// `criar_como`: só a raiz roda um programa com outro usuário.
fn criar_como(
    endereco: u64,
    tamanho: usize,
    argumentos: u64,
    tamanho_argumentos: usize,
    pedido: u64,
) -> Resposta {
    if !proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    let mut bytes = [0u8; core::mem::size_of::<upaon_abi::PedidoCriar>()];
    ler_bytes(pedido, &mut bytes)?;
    // SEGURANÇA: `PedidoCriar` é `repr(C)` só com inteiros; qualquer
    // sequência de bytes é um valor válido.
    let pedido: upaon_abi::PedidoCriar =
        unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const _) };
    let quantos = pedido.quantos_grupos as usize;
    if quantos > upaon_abi::usuario::MAXIMO_GRUPOS {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let credenciais = proc::Credenciais {
        uid: pedido.uid,
        efetivo: pedido.uid,
        gid: pedido.gid,
        grupos: pedido.grupos,
        quantos_grupos: quantos,
        acessos: proc::credenciais().acessos,
    };
    criar_processo(
        endereco,
        tamanho,
        argumentos,
        tamanho_argumentos,
        pedido.descritores,
        Some((credenciais, pedido.acessos)),
    )
}

/// `dar_acessos`: só a raiz, e só para os próprios filhos.
fn dar_acessos(pid: proc::Pid, acessos: u64) -> Resposta {
    if !proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    let acessos = u32::try_from(acessos).map_err(|_| erro::ARGUMENTO_INVALIDO)?;
    if proc::dar_acessos(pid, acessos) {
        Ok(0)
    } else {
        Err(erro::PROCESSO_INVALIDO)
    }
}

fn criar_processo(
    endereco: u64,
    tamanho: usize,
    argumentos: u64,
    tamanho_argumentos: usize,
    numeros: [i64; 3],
    como: Option<(proc::Credenciais, u32)>,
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
    let mut herdados: [Option<arquivos::Descritor>; 3] = [None, None, None];
    for (i, numero) in numeros.iter().enumerate() {
        herdados[i] = if *numero < 0 {
            proc::descritor(i)
        } else {
            Some(proc::descritor(*numero as usize).ok_or(erro::DESCRITOR_INVALIDO)?)
        };
    }
    let (programa, meta) = arquivos::ler_programa(&caminho)?;
    let (mut credenciais, acessos_do_app) = como.unwrap_or_else(|| (proc::credenciais(), 0));
    // Um app de fora (Etapa 15) só tem os acessos que quem o cria pede
    // (pelo `criar_como`, o `vitral` pede os que a pessoa deu); pelo
    // `criar_processo`, nenhum. Os outros programas herdam os de quem os
    // cria, e nenhum processo passa dos acessos de quem o criou.
    if meta.modo & upaon_abi::permissao::APP != 0 {
        credenciais.acessos &= acessos_do_app;
    }
    // Um programa da raiz marcado com `COMO_DONO` (o `elevar`) roda com o
    // usuário efetivo raiz; o `uid` continua o de quem chamou.
    if meta.modo & upaon_abi::permissao::COMO_DONO != 0 && meta.dono == 0 {
        credenciais.efetivo = 0;
    }
    let pasta = proc::pasta_atual();
    let partida = proc::Partida {
        nome,
        argumentos: &args,
        descritores: herdados,
        pasta: &pasta,
        credenciais,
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
    // Só a raiz encerra processos de outro usuário.
    let c = proc::credenciais();
    match proc::usuario_de(pid) {
        Some(dono) if !c.raiz() && dono != c.uid => return Err(erro::SEM_PERMISSAO),
        None => return Err(erro::PROCESSO_INVALIDO),
        _ => {}
    }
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

fn ligar(de: u64, tamanho_de: usize, para: u64, tamanho_para: usize) -> Resposta {
    let de = caminho_do_programa(de, tamanho_de)?;
    let para = caminho_do_programa(para, tamanho_para)?;
    arquivos::ligar(&de, &para).map(|_| 0)
}

fn montar(origem: u64, tamanho_origem: usize, pasta: u64, tamanho_pasta: usize) -> Resposta {
    let origem = ler_texto(origem, tamanho_origem, caminho::MAXIMO)?;
    // Uma pasta de origem (ligação) pode ser relativa à pasta atual.
    let origem = if origem.starts_with('/') || origem.starts_with('.') {
        caminho::normalizar(&proc::pasta_atual(), &origem)?
    } else {
        origem
    };
    let pasta = caminho_do_programa(pasta, tamanho_pasta)?;
    arquivos::montar(&origem, &pasta).map(|_| 0)
}

fn mudar_pasta(endereco: u64, tamanho: usize) -> Resposta {
    let caminho = caminho_do_programa(endereco, tamanho)?;
    match arquivos::info(&caminho)? {
        (upaon_abi::tipo::PASTA, _) => {
            arquivos::conferir(&caminho, arquivos::EXECUTAR)?;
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

// ---- Tela e eventos (Etapa 10) ----

fn abrir_tela(destino: u64) -> Resposta {
    if !proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    conferir(
        destino,
        core::mem::size_of::<upaon_abi::InfoTela>() as usize,
        true,
    )?;
    let (paginas, mut info) = crate::tela::abrir(proc::atual())?;
    let endereco = proc::mapear_emprestadas(&paginas, None).ok_or(erro::SEM_MEMORIA)?;
    info.endereco += endereco;
    let mut bytes = [0u8; core::mem::size_of::<upaon_abi::InfoTela>()];
    bytes[..8].copy_from_slice(&info.endereco.to_le_bytes());
    bytes[8..12].copy_from_slice(&info.largura.to_le_bytes());
    bytes[12..16].copy_from_slice(&info.altura.to_le_bytes());
    bytes[16..20].copy_from_slice(&info.passo.to_le_bytes());
    bytes[20] = info.deslocamento_r;
    bytes[21] = info.deslocamento_g;
    bytes[22] = info.deslocamento_b;
    escrever_bytes(destino, &bytes)?;
    Ok(0)
}

/// As resoluções da tela, para as configurações (qualquer processo pode
/// ler).
fn modos_tela(destino: u64, quantos: usize) -> Resposta {
    let (lista, na_hora) = crate::tela::modos();
    let quantos = quantos.min(lista.len()).min(256);
    if quantos > 0 {
        conferir(destino, quantos * 8, true)?;
        let mut bytes = alloc::vec::Vec::with_capacity(quantos * 8);
        for &(l, a) in &lista[..quantos] {
            bytes.extend_from_slice(&l.to_le_bytes());
            bytes.extend_from_slice(&a.to_le_bytes());
        }
        escrever_bytes(destino, &bytes)?;
    }
    let bit = if na_hora { upaon_abi::MODOS_NA_HORA } else { 0 };
    Ok((quantos | bit) as isize)
}

fn energia(pedido: usize, valor: usize) -> Resposta {
    use upaon_abi::energia as pedidos;
    match pedido {
        pedidos::BATERIA => match crate::energia::bateria() {
            Some((carga, carregando)) => {
                let bit = if carregando { pedidos::CARREGANDO } else { 0 };
                Ok((carga as usize | bit) as isize)
            }
            None => Err(erro::NAO_SUPORTADO),
        },
        _ if !proc::credenciais().raiz() => Err(erro::SEM_PERMISSAO),
        pedidos::PEGAR_BOTAO => crate::energia::pegar_botao(proc::atual()).map(|_| 0),
        pedidos::TELA => crate::energia::tela(proc::atual(), valor != 0).map(|_| 0),
        _ => Err(erro::ARGUMENTO_INVALIDO),
    }
}

fn saidas_tela(destino: u64, quantas: usize) -> Resposta {
    let saidas = crate::tela::saidas();
    let quantas = quantas.min(saidas.len());
    let tamanho = core::mem::size_of::<upaon_abi::SaidaTela>();
    if quantas > 0 {
        conferir(destino, quantas * tamanho, true)?;
        let mut bytes = alloc::vec::Vec::with_capacity(quantas * tamanho);
        for s in &saidas[..quantas] {
            for valor in [
                s.x,
                s.y,
                s.largura,
                s.altura,
                s.preferida_largura,
                s.preferida_altura,
                s.detectada,
                s.reservado,
            ] {
                bytes.extend_from_slice(&valor.to_le_bytes());
            }
        }
        escrever_bytes(destino, &bytes)?;
    }
    Ok(quantas as isize)
}

fn arrumar_tela(origem: u64, quantas: usize) -> Resposta {
    if quantas == 0 || quantas > crate::drivers::virtio_gpu::MAIS_SAIDAS {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut bytes = [0u8; 8 * crate::drivers::virtio_gpu::MAIS_SAIDAS];
    let bytes = &mut bytes[..quantas * 8];
    conferir(origem, bytes.len(), false)?;
    ler_bytes(origem, bytes)?;
    let palavra = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    let tamanhos: alloc::vec::Vec<Option<(u32, u32)>> = (0..quantas)
        .map(|i| {
            let (l, a) = (palavra(2 * i), palavra(2 * i + 1));
            (l > 0 && a > 0).then_some((l, a))
        })
        .collect();
    crate::tela::arrumar(proc::atual(), &tamanhos).map(|_| 0)
}

/// O maior pedido de `ler_eventos`.
const MAIS_EVENTOS: usize = 64;

fn ler_eventos(destino: u64, quantos: usize, espera_ms: u64) -> Resposta {
    if !proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    let quantos = quantos.min(MAIS_EVENTOS);
    if quantos == 0 {
        return Ok(0);
    }
    conferir(destino, quantos * 8, true)?;
    if !crate::eventos::pegar_dono(proc::atual()) {
        return Err(erro::JA_EXISTE);
    }
    let prazo = ms().saturating_add(espera_ms);
    let mut eventos = [upaon_abi::EventoBruto::default(); MAIS_EVENTOS];
    let n = loop {
        let n = crate::eventos::tirar(&mut eventos[..quantos]);
        if n > 0 || ms() >= prazo {
            break n;
        }
        // Acorda com um evento ou, no máximo, a cada tique (para o prazo).
        let interrupcoes = arq::desligar_interrupcoes_salvando();
        proc::dormir(1);
        arq::restaurar_interrupcoes(interrupcoes);
    };
    let mut bytes = [0u8; MAIS_EVENTOS * 8];
    for (i, e) in eventos[..n].iter().enumerate() {
        bytes[i * 8..i * 8 + 2].copy_from_slice(&e.tipo.to_le_bytes());
        bytes[i * 8 + 2..i * 8 + 4].copy_from_slice(&e.codigo.to_le_bytes());
        bytes[i * 8 + 4..i * 8 + 8].copy_from_slice(&e.valor.to_le_bytes());
    }
    escrever_bytes(destino, &bytes[..n * 8])?;
    Ok(n as isize)
}

fn compartilhar(nome: u64, tamanho_nome: usize, tamanho: u64, convidado: u64) -> Resposta {
    let nome = ler_texto(
        nome,
        tamanho_nome,
        crate::memoria::compartilhada::MAIOR_NOME,
    )?;
    let convidado = u32::try_from(convidado).ok();
    let efetivo = proc::credenciais().efetivo;
    let memoria =
        crate::memoria::compartilhada::achar_ou_criar(&nome, tamanho, efetivo, convidado)?;
    let paginas = memoria.paginas.clone();
    let endereco = proc::mapear_emprestadas(&paginas, Some(memoria)).ok_or(erro::SEM_MEMORIA)?;
    Ok(endereco as isize)
}

// ---- Rede ----

/// Quanto `conectar` espera o outro lado responder.
const PRAZO_CONECTAR_MS: u64 = 10_000;
/// Quanto `resolver` espera o servidor de DNS.
const PRAZO_DNS_MS: u64 = 5_000;
/// O maior nome que `resolver` aceita.
const MAIOR_NOME: usize = 253;

fn ms() -> u64 {
    tempo::tiques() * 1000 / tempo::TIQUES_POR_SEGUNDO
}

fn ipv4(numero: u64) -> Result<rede::Ipv4, isize> {
    let numero = u32::try_from(numero).map_err(|_| erro::ARGUMENTO_INVALIDO)?;
    Ok(rede::Ipv4::from_bits(numero))
}

/// Espera a rede até `tentar` dar uma resposta ou passar o `prazo` (em ms
/// desde que ligou). `tentar` não pode deixar nada do heap na pilha.
fn esperar_rede<T>(
    prazo: Option<u64>,
    mut tentar: impl FnMut() -> rede::Tentativa<T>,
) -> Result<T, isize> {
    loop {
        match tentar() {
            rede::Tentativa::Feito(valor) => return Ok(valor),
            rede::Tentativa::Erro(e) => return Err(e),
            rede::Tentativa::Esperar => {}
        }
        if prazo.is_some_and(|p| ms() > p) {
            return Err(erro::TEMPO_ESGOTADO);
        }
        proc::bloquear(proc::Evento::Rede);
    }
}

fn configurar_rede(
    nome: u64,
    tamanho_nome: usize,
    modo: u64,
    endereco: u64,
    rota_e_dns: u64,
) -> Resposta {
    let (rota, dns) = (rota_e_dns & 0xffff_ffff, rota_e_dns >> 32);
    let nome = ler_texto(nome, tamanho_nome, 16)?;
    if !proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    if nome != rede::INTERFACE {
        return Err(erro::NAO_ENCONTRADO);
    }
    let opcional = |numero: u64| -> Result<Option<rede::Ipv4>, isize> {
        Ok(Some(ipv4(numero)?).filter(|ip| !ip.is_unspecified()))
    };
    let pedido = match modo {
        0 => rede::Pedido::Desligar,
        1 => rede::Pedido::Dhcp,
        2 => {
            let prefixo = (endereco >> 32) as u8;
            if endereco >> 40 != 0 || prefixo > 32 {
                return Err(erro::ARGUMENTO_INVALIDO);
            }
            let ip = ipv4(endereco & 0xffff_ffff)?;
            if ip.is_unspecified() {
                return Err(erro::ARGUMENTO_INVALIDO);
            }
            rede::Pedido::Fixo {
                endereco: rede::Cidr::new(ip, prefixo),
                rota: opcional(rota)?,
                dns: opcional(dns)?,
            }
        }
        _ => return Err(erro::ARGUMENTO_INVALIDO),
    };
    rede::configurar(pedido).map(|_| 0)
}

fn conectar(ip: u64, porta: u64) -> Resposta {
    let ip = ipv4(ip)?;
    let porta = u16::try_from(porta).map_err(|_| erro::ARGUMENTO_INVALIDO)?;
    let conexao = rede::conectar(ip, porta)?;
    // O descritor existe antes de esperar: se o processo for encerrado
    // esperando, fechar os descritores fecha a conexão.
    let numero = proc::instalar_descritor(Arc::new(Trava::new(Aberto::Tcp(conexao))));
    let pronta = esperar_rede(Some(ms() + PRAZO_CONECTAR_MS), || {
        let Some(descritor) = proc::descritor(numero) else {
            return rede::Tentativa::Erro(erro::DESCRITOR_INVALIDO);
        };
        match &*descritor.pegar() {
            Aberto::Tcp(conexao) => conexao.conectada(),
            _ => rede::Tentativa::Erro(erro::DESCRITOR_INVALIDO),
        }
    });
    match pronta {
        Ok(()) => Ok(numero as isize),
        Err(e) => {
            let _ = fechar(numero);
            Err(e)
        }
    }
}

fn escutar(porta: u64) -> Resposta {
    let porta = u16::try_from(porta).map_err(|_| erro::ARGUMENTO_INVALIDO)?;
    // As portas abaixo de 1024 são dos serviços do sistema, como no Unix.
    if porta < 1024 && !proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    let escuta = rede::escutar(porta)?;
    Ok(proc::instalar_descritor(Arc::new(Trava::new(Aberto::Escuta(escuta)))) as isize)
}

fn aceitar(numero: usize, origem: u64) -> Resposta {
    if origem != 0 {
        conferir(origem, 8, true)?;
    }
    let (conexao, ip, porta) = esperar_rede(None, || {
        let Some(descritor) = proc::descritor(numero) else {
            return rede::Tentativa::Erro(erro::DESCRITOR_INVALIDO);
        };
        match &mut *descritor.pegar() {
            Aberto::Escuta(escuta) => escuta.aceitar(),
            _ => rede::Tentativa::Erro(erro::DESCRITOR_INVALIDO),
        }
    })?;
    if origem != 0 {
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&ip.to_bits().to_le_bytes());
        bytes[4..].copy_from_slice(&(porta as u32).to_le_bytes());
        escrever_bytes(origem, &bytes)?;
    }
    Ok(proc::instalar_descritor(Arc::new(Trava::new(Aberto::Tcp(conexao)))) as isize)
}

fn ping(ip: u64, espera_ms: u64) -> Resposta {
    let ip = ipv4(ip)?;
    let espera_ms = espera_ms.clamp(10, 60_000);
    let (numero, saida) = rede::enviar_ping(ip)?;
    let chegada = esperar_rede(Some(ms() + espera_ms), || {
        match rede::resposta_ping(numero, ip) {
            Ok(Some(tique)) => rede::Tentativa::Feito(tique),
            Ok(None) => rede::Tentativa::Esperar,
            Err(e) => rede::Tentativa::Erro(e),
        }
    })?;
    Ok((chegada.saturating_sub(saida) * 1000 / tempo::TIQUES_POR_SEGUNDO) as isize)
}

fn resolver(nome: u64, tamanho: usize) -> Resposta {
    let nome = ler_texto(nome, tamanho, MAIOR_NOME)?;
    if let Ok(ip) = nome.parse::<rede::Ipv4>() {
        return Ok(ip.to_bits() as isize);
    }
    if nome.is_empty() {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let id = rede::consultar_dns(&nome, PRAZO_DNS_MS)?;
    // O nome (heap) sai da pilha antes de esperar.
    drop(nome);
    let ip = esperar_rede(None, || rede::resultado_dns(id))?;
    Ok(ip.to_bits() as isize)
}

// ---- Usuários (Etapa 7) ----

/// Desligar e reiniciar: a raiz e o grupo `admin`.
fn pode_desligar() -> bool {
    let c = proc::credenciais();
    c.raiz() || c.no_grupo(upaon_abi::usuario::GRUPO_ADMIN)
}

fn modo_console(modo: u64, descritor: usize) -> Resposta {
    let d = proc::descritor(descritor).ok_or(erro::DESCRITOR_INVALIDO)?;
    let e_console = matches!(&*d.pegar(), Aberto::Console);
    drop(d);
    if !e_console {
        return Err(erro::NAO_SUPORTADO);
    }
    let pid = proc::atual();
    match modo {
        0 => crate::console::modo_normal(pid),
        1 => crate::console::modo_cru(pid),
        2 => crate::console::modo_sem_eco(pid),
        _ => return Err(erro::ARGUMENTO_INVALIDO),
    }
    Ok(0)
}

fn quem_sou(destino: u64) -> Resposta {
    let c = proc::credenciais();
    let mut bytes = [0u8; core::mem::size_of::<upaon_abi::Identidade>()];
    let campos = [c.uid, c.efetivo, c.gid, c.quantos_grupos as u32];
    for (i, valor) in campos.iter().chain(c.grupos.iter()).enumerate() {
        bytes[4 * i..4 * i + 4].copy_from_slice(&valor.to_le_bytes());
    }
    escrever_bytes(destino, &bytes)?;
    Ok(0)
}

fn trocar_usuario(uid: u64, gid: u64, grupos: u64, quantos: usize) -> Resposta {
    let atual = proc::credenciais();
    if !atual.raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    let numero = |n: u64| u32::try_from(n).map_err(|_| erro::ARGUMENTO_INVALIDO);
    if quantos > upaon_abi::usuario::MAXIMO_GRUPOS {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut lista = [0u32; upaon_abi::usuario::MAXIMO_GRUPOS];
    if quantos > 0 {
        let mut bytes = [0u8; 4 * upaon_abi::usuario::MAXIMO_GRUPOS];
        ler_bytes(grupos, &mut bytes[..4 * quantos])?;
        for (i, grupo) in lista.iter_mut().take(quantos).enumerate() {
            *grupo = u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().expect("4 bytes"));
        }
    }
    let uid = numero(uid)?;
    proc::trocar_credenciais(proc::Credenciais {
        uid,
        efetivo: uid,
        gid: numero(gid)?,
        grupos: lista,
        quantos_grupos: quantos,
        // Trocar de usuário não devolve acessos.
        acessos: proc::credenciais().acessos,
    });
    Ok(0)
}

/// Sorteio simples: um misturador (o do SplitMix64) alimentado pelo
/// contador do processador, pelo relógio e por um estado que nunca se
/// repete. Basta para o sal das senhas; chaves de criptografia vão
/// precisar de uma fonte de verdade (Etapa 9).
fn aleatorio(destino: u64, tamanho: usize) -> Resposta {
    if tamanho > 256 {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    let mut bytes = [0u8; 256];
    crate::sorteio::encher(&mut bytes[..tamanho]);
    escrever_bytes(destino, &bytes[..tamanho])?;
    Ok(tamanho as isize)
}
