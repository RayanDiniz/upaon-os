//! Testes do núcleo, rodados dentro do próprio Upaon pelo comando
//! `testes` do monitor. O `cargo xtask testar` roda esse comando no QEMU,
//! nas duas arquiteturas.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::alloc::Layout;

use crate::logln;
use crate::memoria::{self, JANELA_TESTES, TAMANHO_PAGINA, Tipo, fisica};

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
