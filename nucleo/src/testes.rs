//! Testes do núcleo, rodados dentro do próprio Upaon pelo comando
//! `testes` do monitor. O `cargo xtask testar` roda esse comando no QEMU,
//! nas duas arquiteturas.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::alloc::Layout;

use upaon_abi::memoria::INICIO_PROGRAMA;

use crate::logln;
use crate::memoria::{self, JANELA_HEAP, JANELA_TESTES, TAMANHO_PAGINA, Tipo, fisica};
use crate::proc::{self, initrd};

type Resultado = Result<(), &'static str>;
type Teste = (&'static str, fn() -> Resultado);

fn conferir(condicao: bool, motivo: &'static str) -> Resultado {
    if condicao { Ok(()) } else { Err(motivo) }
}

const TESTES: &[Teste] = &[
    ("páginas físicas: reservar e devolver", paginas_fisicas),
    (
        "páginas físicas: blocos seguidos e alinhados",
        paginas_seguidas,
    ),
    (
        "tabelas de páginas: mapear, traduzir e desfazer",
        tabelas_de_paginas,
    ),
    ("heap: Box, Vec e String", heap_basico),
    ("heap: cresce além do tamanho inicial", heap_cresce),
    ("heap: reaproveita o que foi liberado", heap_reaproveita),
    ("heap: alinhamento de 4 KiB", heap_alinhamento),
    ("initrd: lê o tar e acha os programas", initrd_programas),
    ("initrd: para num cabeçalho estragado", initrd_estragado),
    ("programas: recusa o que não é ELF", elf_invalido),
    (
        "programas: cada execução num lugar sorteado (ASLR)",
        elf_aslr,
    ),
    ("relógio: datas para segundos e de volta", relogio_datas),
    ("sorteio: ChaCha20 bate com a RFC 8439", sorteio_chacha20),
    (
        "USB: lê o descritor do tablet (HID)",
        crate::drivers::hid::teste_descritor,
    ),
    (
        "processos: cada um tem a própria metade baixa",
        espacos_separados,
    ),
    (
        "processos: criar e recolher devolve a memória",
        criar_e_recolher,
    ),
];

/// Roda todos os testes e escreve o resultado de cada um.
pub fn rodar() {
    let mut falharam = 0;
    for (nome, teste) in TESTES {
        match teste() {
            Ok(()) => logln!("  ok      {nome}"),
            Err(motivo) => {
                falharam += 1;
                logln!("  FALHOU  {nome}: {motivo}");
            }
        }
    }
    logln!(
        "Testes do núcleo: {} passaram, {falharam} falharam",
        TESTES.len() - falharam
    );
}

fn paginas_fisicas() -> Resultado {
    let (_, antes) = fisica::contagem();
    let mut paginas = [0u64; 64];
    for pagina in paginas.iter_mut() {
        *pagina = fisica::alocar(1).ok_or("sem páginas livres")?;
    }
    conferir(
        fisica::contagem().1 == antes - 64,
        "a contagem de livres não caiu 64",
    )?;
    paginas.sort_unstable();
    conferir(
        paginas.windows(2).all(|par| par[0] != par[1]),
        "a mesma página saiu duas vezes",
    )?;
    conferir(paginas[0] != 0, "a página física 0 foi entregue")?;
    // Escreve e lê cada página pelo mapa direto.
    for (i, &pagina) in paginas.iter().enumerate() {
        let ponteiro = memoria::fisico_para_virtual(pagina) as *mut u64;
        // SEGURANÇA: a página acabou de ser reservada para este teste.
        unsafe { ponteiro.write_volatile(i as u64 ^ 0x5A5A) };
    }
    for (i, &pagina) in paginas.iter().enumerate() {
        let ponteiro = memoria::fisico_para_virtual(pagina) as *const u64;
        // SEGURANÇA: a mesma de cima.
        let valor = unsafe { ponteiro.read_volatile() };
        conferir(
            valor == i as u64 ^ 0x5A5A,
            "o valor escrito na página mudou",
        )?;
    }
    for pagina in paginas {
        fisica::liberar(pagina, 1);
    }
    conferir(fisica::contagem().1 == antes, "as páginas não voltaram")
}

fn paginas_seguidas() -> Resultado {
    let bloco = fisica::alocar_alinhado(16, 16).ok_or("sem 16 páginas seguidas")?;
    let resultado = conferir(
        bloco.is_multiple_of(16 * TAMANHO_PAGINA),
        "o bloco não veio alinhado em 64 KiB",
    );
    fisica::liberar(bloco, 16);
    resultado
}

fn tabelas_de_paginas() -> Resultado {
    let fisico = fisica::alocar_zerada(1).ok_or("sem páginas livres")?;
    let virtual_ = JANELA_TESTES;
    memoria::mapear(virtual_, fisico, TAMANHO_PAGINA, Tipo::Dados).map_err(|_| "não mapeou")?;
    conferir(
        memoria::traduzir(virtual_ + 8) == Some(fisico + 8),
        "tradução errada",
    )?;
    conferir(
        memoria::mapear(virtual_, fisico, TAMANHO_PAGINA, Tipo::Dados)
            == Err(memoria::Erro::JaMapeado),
        "aceitou mapear o mesmo endereço duas vezes",
    )?;
    // SEGURANÇA: a página acabou de ser mapeada neste endereço.
    unsafe { (virtual_ as *mut u64).write_volatile(0xC0FFEE) };
    // SEGURANÇA: a mesma página, vista pelo mapa direto.
    let pelo_mapa_direto =
        unsafe { (memoria::fisico_para_virtual(fisico) as *const u64).read_volatile() };
    conferir(
        pelo_mapa_direto == 0xC0FFEE,
        "os dois endereços não mostram a mesma página",
    )?;
    conferir(
        memoria::desmapear(virtual_) == Some(fisico),
        "não desfez o mapa",
    )?;
    conferir(
        memoria::traduzir(virtual_).is_none(),
        "o endereço continuou mapeado",
    )?;
    fisica::liberar(fisico, 1);
    Ok(())
}

fn heap_basico() -> Resultado {
    let caixa = Box::new(42u64);
    conferir(*caixa == 42, "Box guardou o valor errado")?;
    let mut lista = Vec::new();
    for i in 0..1000u32 {
        lista.push(i);
    }
    conferir(lista.iter().sum::<u32>() == 499_500, "Vec perdeu valores")?;
    let texto: String = format!("Upaon {}", crate::VERSAO);
    conferir(texto.starts_with("Upaon "), "String errada")
}

fn heap_cresce() -> Resultado {
    let (_, tamanho_antes) = crate::memoria::heap::uso();
    // 4 MiB, bem mais que os 256 KiB iniciais do heap.
    let mut grande = vec![0u8; 4 * 1024 * 1024];
    for (i, byte) in grande.iter_mut().enumerate().step_by(4096) {
        *byte = (i / 4096) as u8;
    }
    let ok = grande
        .iter()
        .enumerate()
        .step_by(4096)
        .all(|(i, &b)| b == (i / 4096) as u8);
    let (_, tamanho_depois) = crate::memoria::heap::uso();
    drop(grande);
    conferir(ok, "o bloco grande perdeu valores")?;
    conferir(
        tamanho_depois >= tamanho_antes.max(4 * 1024 * 1024),
        "o heap não cresceu",
    )
}

fn heap_reaproveita() -> Resultado {
    let (antes, _) = crate::memoria::heap::uso();
    for i in 0..1000 {
        let bloco: Vec<u64> = Vec::with_capacity(128 + i % 64);
        core::hint::black_box(&bloco);
    }
    let (depois, _) = crate::memoria::heap::uso();
    conferir(depois == antes, "o heap não devolveu a memória liberada")
}

fn heap_alinhamento() -> Resultado {
    let layout = Layout::from_size_align(100, 4096).map_err(|_| "layout inválido")?;
    // SEGURANÇA: o bloco é devolvido logo abaixo, com o mesmo layout.
    let bloco = unsafe { alloc::alloc::alloc(layout) };
    conferir(!bloco.is_null(), "sem memória")?;
    let alinhado = (bloco as usize).is_multiple_of(4096);
    // SEGURANÇA: o bloco veio de `alloc` com este layout.
    unsafe { alloc::alloc::dealloc(bloco, layout) };
    conferir(alinhado, "o bloco não veio alinhado")
}

/// Monta um `tar` de um arquivo só, como o xtask monta o initrd.
fn tar_de_um(caminho: &str, dados: &[u8]) -> Vec<u8> {
    let mut tar = vec![0u8; 512];
    tar[..caminho.len()].copy_from_slice(caminho.as_bytes());
    let tamanho = format!("{:011o}", dados.len());
    tar[124..135].copy_from_slice(tamanho.as_bytes());
    tar[156] = b'0';
    tar[257..263].copy_from_slice(b"ustar\0");
    tar[148..156].fill(b' ');
    let soma: usize = tar.iter().map(|&b| b as usize).sum();
    tar[148..155].copy_from_slice(format!("{soma:06o}\0").as_bytes());
    tar.extend_from_slice(dados);
    tar.resize(tar.len().next_multiple_of(512) + 1024, 0);
    tar
}

fn initrd_programas() -> Resultado {
    let ola = initrd::achar("bin/ola").ok_or("o programa ola não está no initrd")?;
    conferir(ola.dados.starts_with(b"\x7fELF"), "o ola não é um ELF")?;
    conferir(initrd::achar("bin/contar").is_some(), "falta o contar")?;
    let tar = tar_de_um("pasta/oi", b"Upaon");
    let lidos: Vec<_> = initrd::Arquivos::de(&tar).collect();
    conferir(lidos.len() == 1, "o tar de teste não deu um arquivo")?;
    conferir(
        lidos[0].nome() == "oi" && lidos[0].dados == b"Upaon",
        "nome ou conteúdo errado",
    )
}

fn initrd_estragado() -> Resultado {
    let mut tar = tar_de_um("oi", b"Upaon");
    tar[0] = b'X'; // muda o nome sem acertar a soma de conferência
    conferir(
        initrd::Arquivos::de(&tar).next().is_none(),
        "aceitou um cabeçalho com a soma errada",
    )
}

fn partida_de_teste() -> proc::Partida<'static> {
    proc::Partida {
        nome: "lixo",
        argumentos: b"lixo\0",
        descritores: [None, None, None],
        pasta: "/",
        credenciais: proc::Credenciais::RAIZ,
    }
}

fn elf_invalido() -> Resultado {
    let (_, antes) = fisica::contagem();
    let lixo = [0x7fu8, b'E', b'L', b'F', 1, 1, 1, 0];
    conferir(
        matches!(
            proc::criar_de(&lixo, partida_de_teste()),
            Err(proc::ErroCriar::Elf(proc::elf::Erro::NaoEElf))
        ),
        "aceitou um ELF de 32 bits pela metade",
    )?;
    conferir(
        proc::criar_de(b"isto nao e um programa", partida_de_teste()).is_err(),
        "aceitou texto como programa",
    )?;
    conferir(
        fisica::contagem().1 == antes,
        "a tentativa deixou páginas presas",
    )
}

fn elf_aslr() -> Resultado {
    let ola = initrd::achar("bin/ola").ok_or("o programa ola não está no initrd")?;
    let mut entradas = Vec::new();
    for _ in 0..3 {
        let mut tabela = memoria::nova_tabela_processo().map_err(|_| "sem memória")?;
        let carregado = proc::elf::carregar(ola.dados, &mut tabela);
        tabela.liberar_processo();
        entradas.push(carregado.map_err(|_| "não carregou o ola")?);
    }
    conferir(
        entradas.iter().all(|e| *e >= INICIO_PROGRAMA),
        "o ola ficou abaixo do começo dos programas",
    )?;
    conferir(
        entradas
            .windows(2)
            .all(|par| par[0].abs_diff(par[1]) % 4096 == 0),
        "os deslocamentos não são de páginas inteiras",
    )?;
    // Três vezes no mesmo lugar só acontece se o sorteio não funciona.
    conferir(
        !(entradas[0] == entradas[1] && entradas[1] == entradas[2]),
        "o ola foi para o mesmo lugar três vezes",
    )
}

fn espacos_separados() -> Resultado {
    let (_, antes) = fisica::contagem();
    let mut um = memoria::nova_tabela_processo().map_err(|_| "sem memória")?;
    let outro = memoria::nova_tabela_processo().map_err(|_| "sem memória")?;
    let pagina = fisica::alocar_zerada(1).ok_or("sem páginas livres")?;
    um.mapear_pagina(INICIO_PROGRAMA, pagina, Tipo::UsuarioDados)
        .map_err(|_| "não mapeou")?;
    let resultado = (|| {
        conferir(
            um.traduzir_usuario(INICIO_PROGRAMA + 8) == Some((pagina + 8, true)),
            "tradução errada no processo",
        )?;
        conferir(
            outro.traduzir_usuario(INICIO_PROGRAMA).is_none(),
            "o outro processo vê a página",
        )?;
        conferir(
            memoria::traduzir(INICIO_PROGRAMA).is_none(),
            "o núcleo vê a página do processo",
        )?;
        conferir(
            um.traduzir_usuario(JANELA_HEAP).is_none(),
            "o processo acessa o heap do núcleo",
        )?;
        if crate::arq::mmu::METADE_ALTA_NA_MESMA_RAIZ {
            conferir(
                um.traduzir(JANELA_HEAP) == memoria::traduzir(JANELA_HEAP),
                "a metade alta do processo não é a do núcleo",
            )?;
        }
        Ok(())
    })();
    um.liberar_processo();
    outro.liberar_processo();
    resultado?;
    conferir(
        fisica::contagem().1 == antes,
        "as tabelas dos processos não voltaram",
    )
}

fn criar_e_recolher() -> Resultado {
    let uma_vez = || -> Result<(), &'static str> {
        // Sem interrupções, para o processo não chegar a rodar.
        let interrupcoes = crate::arq::desligar_interrupcoes_salvando();
        let criado = proc::criar("ola");
        let matou = criado.as_ref().is_ok_and(|&pid| proc::matar(pid, "teste"));
        crate::arq::restaurar_interrupcoes(interrupcoes);
        let pid = criado.map_err(|_| "não criou o processo")?;
        conferir(matou, "não encerrou o processo")?;
        let fim = proc::recolher(pid).ok_or("não recolheu o processo")?;
        conferir(
            fim.codigo == proc::CODIGO_ENCERRADO,
            "código de saída errado",
        )
    };
    // A primeira vez pode fazer o heap crescer; a conta vale na segunda.
    uma_vez()?;
    let (_, antes) = fisica::contagem();
    uma_vez()?;
    conferir(
        fisica::contagem().1 == antes,
        "o processo deixou páginas presas",
    )
}

fn relogio_datas() -> Resultado {
    use crate::tempo::{data, segundos_desde_1970};
    conferir(
        segundos_desde_1970(1970, 1, 1, 0, 0, 0) == Some(0),
        "1970 não é zero",
    )?;
    let natal = segundos_desde_1970(2026, 12, 25, 22, 10, 5).ok_or("data recusada")?;
    conferir(natal == 1_798_236_605, "25/12/2026 errado")?;
    conferir(data(natal) == (2026, 12, 25, 22, 10, 5), "a volta não bate")?;
    // 29 de fevereiro num ano bissexto.
    let bissexto = segundos_desde_1970(2028, 2, 29, 12, 0, 0).ok_or("data recusada")?;
    conferir(
        data(bissexto) == (2028, 2, 29, 12, 0, 0),
        "29/2/2028 errado",
    )
}

fn sorteio_chacha20() -> Resultado {
    // RFC 8439, apêndice A.1, vetor 1: chave e nonce zero, contador 0.
    let bloco = crate::sorteio::bloco_chacha20(&[0; 8], 0);
    let esperado = [
        0x76, 0xb8, 0xe0, 0xad, 0xa0, 0xf1, 0x3d, 0x90, 0x40, 0x5d, 0x6a, 0xe5, 0x53, 0x86, 0xbd,
        0x28,
    ];
    conferir(bloco[..16] == esperado, "o bloco do ChaCha20 não bate")?;
    let (mut a, mut b) = ([0u8; 64], [0u8; 64]);
    crate::sorteio::encher(&mut a);
    crate::sorteio::encher(&mut b);
    conferir(
        a != [0u8; 64] && a != b,
        "o sorteio repetiu ou deu só zeros",
    )
}
