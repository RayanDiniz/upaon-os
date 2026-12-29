//! `instalar`: instala o Upaon num disco vazio (Etapa 11, parte 4), pelo
//! Terminal. O trabalho fica na `libinstalar`, que o `instalador` (com
//! telas, Etapa 12d) também usa; o `instalar` mantém a conta de teste
//! `upaon` no disco, e o `instalador` cria a conta da pessoa.
//!
//! `instalar` sozinho lista os discos; `elevar instalar disco1` instala no
//! `disco1`, depois de pedir para digitar `apagar disco1`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec::Vec;

use libinstalar::{MIB_MINIMO, discos, inteiro};
use libupaon::{argumentos, eimprimirln, imprimir, imprimirln};

libupaon::programa!(principal);

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    match args.as_slice() {
        [] => {
            listar();
            imprimirln!();
            imprimirln!("Uso: elevar instalar <disco>   (por exemplo, elevar instalar disco1)");
            0
        }
        [disco] => match instalar(disco) {
            Ok(true) => 0,
            Ok(false) => 1,
            Err(e) => {
                eimprimirln!("instalar: {e}");
                1
            }
        },
        _ => {
            eimprimirln!("Uso: instalar [disco]");
            1
        }
    }
}

fn listar() {
    let lista = discos();
    if lista.is_empty() {
        imprimirln!("Nenhum disco achado.");
        return;
    }
    imprimirln!("Discos:");
    for d in lista.iter().filter(|d| inteiro(&d.nome)) {
        let mut nota = d.resto.clone();
        if d.mib < MIB_MINIMO {
            nota += " (pequeno demais para instalar)";
        }
        imprimirln!("  {}  {} MiB  {}", d.nome, d.mib, nota.trim());
        let prefixo = format!("{}p", d.nome);
        for p in lista.iter().filter(|p| p.nome.starts_with(&prefixo)) {
            imprimirln!("    {}  {} MiB  {}", p.nome, p.mib, p.resto);
        }
    }
}

fn instalar(nome: &str) -> Result<bool, alloc::string::String> {
    libinstalar::conferir(nome)?;
    let lista = discos();
    let mib = lista.iter().find(|d| d.nome == nome).map_or(0, |d| d.mib);
    let resto = lista
        .iter()
        .find(|d| d.nome == nome)
        .map(|d| d.resto.clone())
        .unwrap_or_default();

    // O que se perde.
    imprimirln!("O Upaon vai ser instalado no {nome} ({mib} MiB).");
    let particoes = libinstalar::o_que_se_perde(nome);
    if !particoes.is_empty() {
        imprimirln!("Ele tem estas partições, que vão ser apagadas:");
        for p in &particoes {
            imprimirln!("  {}  {} MiB  {}", p.nome, p.mib, p.resto);
        }
    } else if !resto.is_empty() {
        imprimirln!("Ele tem dados ({resto}), que vão ser apagados.");
    } else {
        imprimirln!("Tudo o que estiver nele vai ser apagado.");
    }
    imprimir!(
        "Para apagar o {nome} e instalar, digite \"apagar {nome}\" (ou Enter para desistir): "
    );
    let mut pendente = Vec::new();
    let resposta = libupaon::ler_linha(&mut pendente).unwrap_or_default();
    if resposta.trim() != format!("apagar {nome}") {
        imprimirln!("Nada foi apagado.");
        return Ok(false);
    }

    let total = libinstalar::passos(None);
    libinstalar::instalar(nome, None, None, &mut |n, texto| {
        imprimirln!("{n}/{total} {texto}...");
    })?;

    imprimirln!();
    imprimirln!("Pronto: o Upaon está instalado no {nome}.");
    imprimirln!(
        "Desligue (desligar), tire o pendrive ou a imagem e ligue de novo. No primeiro boot pelo disco, o sistema instala os pacotes e cria a geração 1."
    );
    Ok(true)
}
