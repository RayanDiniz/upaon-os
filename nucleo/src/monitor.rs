//! Monitor do núcleo: o primeiro prompt do Upaon. Lê uma linha e executa
//! comandos simples. Desde a Etapa 3 ele roda programas do initrd em modo
//! usuário (`rodar`) e espera que terminem. Desde a Etapa 4 quem abre o
//! prompt é o `farol` com o shell `mare`; o monitor só roda com `monitor`
//! na linha de comando (a segunda entrada do menu de boot, usada pelos
//! testes) ou se o `farol` não existir. Ele é o processo 0.

use alloc::vec::Vec;

use crate::{arq, entrada, imprimir, logln, memoria, proc, tela, tempo, testes};

const PROMPT: &str = "upaon> ";
const TAMANHO_LINHA: usize = 128;

const AJUDA: &str = "\
Comandos do monitor:
  ajuda        mostra esta lista
  ver          versão, arquitetura, aparelho e tela
  mem          memória física e heap do núcleo
  testes       roda os testes do núcleo
  programas    lista os programas do sistema
  rodar <p>... roda os programas ao mesmo tempo e espera (Ctrl+C encerra)
  processos    lista os processos
  tempo        há quanto tempo está ligado
  eco <texto>  repete o texto
  limpar       limpa a tela
  reiniciar    reinicia o aparelho
  desligar     desliga o aparelho
  erro         provoca um erro, para ver a tela de erro
  erro memoria provoca um acesso a memória não mapeada";

struct Linha {
    bytes: [u8; TAMANHO_LINHA],
    tamanho: usize,
    ultimo_foi_cr: bool,
}

/// Mostra o prompt e atende comandos para sempre.
pub fn rodar() -> ! {
    logln!("Digite \"ajuda\" para ver os comandos.");
    imprimir!("{PROMPT}");
    let mut linha = Linha {
        bytes: [0; TAMANHO_LINHA],
        tamanho: 0,
        ultimo_foi_cr: false,
    };
    loop {
        while let Some(byte) = entrada::tirar() {
            tecla(&mut linha, byte);
        }
        arq::esperar_interrupcao();
    }
}

fn tecla(linha: &mut Linha, byte: u8) {
    let era_cr = linha.ultimo_foi_cr;
    linha.ultimo_foi_cr = byte == b'\r';
    match byte {
        b'\n' if era_cr => {} // "\r\n" conta como um Enter só
        b'\r' | b'\n' => {
            logln!();
            let tamanho = linha.tamanho;
            linha.tamanho = 0;
            if let Ok(texto) = core::str::from_utf8(&linha.bytes[..tamanho]) {
                executar(texto.trim());
            }
            imprimir!("{PROMPT}");
        }
        // Backspace ou Delete
        0x08 | 0x7F if linha.tamanho > 0 => {
            linha.tamanho -= 1;
            imprimir!("\u{8} \u{8}");
        }
        0x20..=0x7E if linha.tamanho < TAMANHO_LINHA => {
            linha.bytes[linha.tamanho] = byte;
            linha.tamanho += 1;
            imprimir!("{}", byte as char);
        }
        _ => {}
    }
}

fn executar(comando: &str) {
    let (nome, resto) = comando.split_once(' ').unwrap_or((comando, ""));
    match nome {
        "" => {}
        "ajuda" => logln!("{AJUDA}"),
        "ver" => {
            logln!("Upaon {}", crate::VERSAO);
            logln!("  arquitetura: {}", arq::NOME);
            if let Some(carregador) = crate::carregador() {
                logln!("  carregador: {carregador}");
            }
            let hardware = arq::hardware();
            logln!("  máquina: {} (lida {})", hardware.maquina, hardware.origem);
            logln!("  processadores: {}", hardware.processadores);
            match tela::resolucao() {
                Some((l, a)) => logln!("  tela: {l}x{a}"),
                None => logln!("  tela: nenhuma (só serial)"),
            }
        }
        "mem" => {
            let r = memoria::resumo();
            logln!(
                "Memória física: {} MiB, {} MiB livres",
                r.total >> 20,
                r.livre >> 20
            );
            logln!(
                "Heap do núcleo: {} KiB em uso de {} KiB",
                r.heap_usado >> 10,
                r.heap_tamanho >> 10
            );
        }
        "testes" => testes::rodar(),
        "programas" => {
            for arquivo in proc::initrd::arquivos() {
                logln!(
                    "  {:<12} {} KiB",
                    arquivo.nome(),
                    arquivo.dados.len().div_ceil(1024)
                );
            }
        }
        "rodar" => rodar_programas(resto),
        "processos" => {
            for p in proc::listar() {
                logln!("  {:>4}  {:<12} {}", p.pid, p.nome, p.estado);
            }
        }
        "erro" => provocar_erro(resto.trim()),
        "tempo" => {
            let segundos = tempo::tiques() / tempo::TIQUES_POR_SEGUNDO;
            logln!("Ligado há {}min {}s", segundos / 60, segundos % 60);
        }
        "eco" => logln!("{}", resto.trim()),
        "limpar" => tela::limpar(),
        "reiniciar" => {
            logln!("Reiniciando...");
            arq::reiniciar();
        }
        "desligar" => {
            logln!("Desligando. Até logo.");
            arq::desligar();
        }
        outro => logln!("Comando desconhecido: {outro}. Digite \"ajuda\"."),
    }
}

/// Ctrl+C no terminal.
const CTRL_C: u8 = 0x03;

/// Cria um processo para cada programa e espera todos terminarem. Enquanto
/// espera, o monitor passa a vez e só confere se chegou um Ctrl+C.
fn rodar_programas(nomes: &str) {
    let mut pendentes: Vec<proc::Pid> = Vec::new();
    // Sem interrupções enquanto cria: todos começam juntos, depois das
    // linhas "Processo N" aparecerem.
    let interrupcoes = arq::desligar_interrupcoes_salvando();
    for nome in nomes.split_whitespace() {
        match proc::criar(nome) {
            Ok(pid) => {
                logln!("Processo {pid}: {nome}");
                pendentes.push(pid);
            }
            Err(erro) => logln!("Não consegui rodar {nome}: {erro}."),
        }
    }
    arq::restaurar_interrupcoes(interrupcoes);
    if nomes.trim().is_empty() {
        logln!("Diga qual programa rodar, por exemplo: rodar ola. A lista sai em \"programas\".");
    }
    let mut digitado = Vec::new();
    while !pendentes.is_empty() {
        // Recolhe os filhos que terminaram (inclusive órfãos adotados pelo
        // núcleo, que não estão na lista).
        while let Some(fim) = proc::recolher(0) {
            pendentes.retain(|&pid| pid != fim.pid);
            match fim.motivo {
                Some(motivo) => logln!(
                    "Processo {} ({}) foi encerrado pelo núcleo: {motivo}",
                    fim.pid,
                    fim.nome
                ),
                None => logln!(
                    "Processo {} ({}) terminou com código {}",
                    fim.pid,
                    fim.nome,
                    fim.codigo
                ),
            }
        }
        while let Some(byte) = entrada::tirar() {
            if byte == CTRL_C {
                for &pid in &pendentes {
                    proc::matar(pid, "Ctrl+C no monitor");
                }
            } else {
                // O que for digitado enquanto espera fica para o próximo comando.
                digitado.push(byte);
            }
        }
        if !pendentes.is_empty() && !proc::ceder() {
            // Ninguém mais pronto (os programas estão dormindo): espera o
            // próximo tique.
            arq::esperar_interrupcao();
        }
    }
    entrada::devolver(&digitado);
}

/// Erros de propósito, para testar a tela de erro.
fn provocar_erro(tipo: &str) {
    match tipo {
        "" => panic!("erro proposital pedido no monitor"),
        "memoria" => {
            // A metade baixa do espaço de endereços está vazia: ler aqui
            // gera uma falha de página (x86_64) ou de tradução (ARM).
            let endereco = 0x1000 as *const u64;
            // SEGURANÇA: não é seguro, e é esse o ponto: o processador
            // gera uma exceção, que vira a tela de erro.
            let valor = unsafe { core::ptr::read_volatile(endereco) };
            logln!("A leitura não falhou (valor {valor:#x}), e devia.");
        }
        outro => logln!("Tipo de erro desconhecido: {outro}. Use \"erro\" ou \"erro memoria\"."),
    }
}
