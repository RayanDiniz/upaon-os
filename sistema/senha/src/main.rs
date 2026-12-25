//! `senha`: troca a senha (Etapa 7).
//!
//! `senha` troca a própria senha, pedindo a atual. `senha <conta>` troca a
//! de outra conta e só funciona como raiz (`elevar senha maria`). O
//! programa é da raiz e tem a marca `COMO_DONO`, para poder gravar em
//! `/config/senhas`, que só a raiz lê.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use libcontas::{Contas, senhas};
use libupaon::{argumentos, eimprimirln, imprimirln};

libupaon::programa!(principal);

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    let eu = libupaon::usuario::quem_sou();
    if eu.uid_efetivo != 0 {
        eimprimirln!(
            "senha: o programa senha precisa ser da raiz e ter a marca de rodar como dono"
        );
        return 1;
    }
    let contas = Contas::ler().unwrap_or_default();
    let nome: String = match args.as_slice() {
        [] => match contas.conta_por_uid(eu.uid) {
            Some(c) => c.nome.clone(),
            None => {
                eimprimirln!("senha: o usuário {} não tem conta", eu.uid);
                return 1;
            }
        },
        [outra] if eu.uid == 0 => (*outra).into(),
        [_] => {
            eimprimirln!(
                "senha: só a raiz troca a senha de outra conta (use elevar senha <conta>)"
            );
            return 1;
        }
        _ => {
            eimprimirln!("Uso: senha [conta]");
            return 1;
        }
    };
    if contas.conta(&nome).is_none() {
        eimprimirln!("senha: a conta {nome} não existe");
        return 1;
    }
    let mut pendente = Vec::new();
    // Quem troca a própria senha confirma a atual (a raiz não precisa).
    if eu.uid != 0 {
        let Some(atual) = senhas::pedir("senha atual: ", &mut pendente) else {
            return 1;
        };
        let certa = matches!(senhas::da_conta(&nome), Ok(Some(h)) if senhas::conferir(&atual, &h));
        if !certa {
            libupaon::dormir(1000);
            eimprimirln!("senha: a senha atual está errada");
            return 1;
        }
    }
    match senhas::pedir_nova(&mut pendente) {
        Some(nova) => match senhas::definir(&nome, Some(&senhas::gerar(&nova))) {
            Ok(()) => {
                imprimirln!("Senha de {nome} trocada.");
                0
            }
            Err(e) => {
                eimprimirln!("senha: não consegui gravar: {e}");
                1
            }
        },
        None => 1,
    }
}
