//! Senhas com Argon2id, guardadas num texto do formato PHC:
//! `$argon2id$v=19$m=8192,t=2,p=1$<sal>$<hash>`, em base64 sem `=`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use argon2::{Algorithm, Argon2, Params, Version};
use base64ct::{Base64Unpadded, Encoding};
use libupaon::Erro;

use crate::{ARQUIVO_SENHAS, gravar_texto, ler_pares, ler_texto};

/// Memória (KiB), passadas e paralelismo das senhas novas. Pouco para um
/// computador, mas o Upaon também roda em relógios; e cada senha errada já
/// faz o `login` esperar.
const MEMORIA_KIB: u32 = 8192;
const PASSADAS: u32 = 2;
const TAMANHO_SAL: usize = 16;
const TAMANHO_HASH: usize = 32;

/// O hash de uma senha nova, com um sal sorteado.
pub fn gerar(senha: &str) -> String {
    let mut sal = [0u8; TAMANHO_SAL];
    libupaon::usuario::aleatorio(&mut sal);
    calcular(senha, &sal, MEMORIA_KIB, PASSADAS).unwrap_or_default()
}

fn calcular(senha: &str, sal: &[u8], memoria: u32, passadas: u32) -> Option<String> {
    let params = Params::new(memoria, passadas, 1, Some(TAMANHO_HASH)).ok()?;
    let mut hash = [0u8; TAMANHO_HASH];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(senha.as_bytes(), sal, &mut hash)
        .ok()?;
    Some(format!(
        "$argon2id$v=19$m={memoria},t={passadas},p=1${}${}",
        Base64Unpadded::encode_string(sal),
        Base64Unpadded::encode_string(&hash)
    ))
}

/// Confere uma senha com o hash guardado. `"!"` (conta sem login) nunca
/// confere.
pub fn conferir(senha: &str, guardado: &str) -> bool {
    let partes: Vec<&str> = guardado.split('$').collect();
    let ["", "argon2id", "v=19", params, sal, _] = partes.as_slice() else {
        return false;
    };
    let mut memoria = 0;
    let mut passadas = 0;
    for par in params.split(',') {
        match par.split_once('=') {
            Some(("m", n)) => memoria = n.parse().unwrap_or(0),
            Some(("t", n)) => passadas = n.parse().unwrap_or(0),
            _ => {}
        }
    }
    let Ok(sal) = Base64Unpadded::decode_vec(sal) else {
        return false;
    };
    let Some(calculado) = calcular(senha, &sal, memoria, passadas) else {
        return false;
    };
    // Compara tudo, sem parar na primeira diferença.
    calculado.len() == guardado.len()
        && calculado
            .bytes()
            .zip(guardado.bytes())
            .fold(0u8, |d, (a, b)| d | (a ^ b))
            == 0
}

/// As senhas guardadas: (conta, hash).
pub fn ler() -> Result<Vec<(String, String)>, Erro> {
    Ok(ler_pares(&ler_texto(ARQUIVO_SENHAS)?))
}

/// O hash guardado de uma conta.
pub fn da_conta(nome: &str) -> Result<Option<String>, Erro> {
    Ok(ler()?.into_iter().find(|(n, _)| n == nome).map(|(_, h)| h))
}

/// Troca (ou cria, ou com `None` tira) a senha de uma conta.
pub fn definir(nome: &str, hash: Option<&str>) -> Result<(), Erro> {
    let mut senhas = ler()?;
    senhas.retain(|(n, _)| n != nome);
    if let Some(hash) = hash {
        senhas.push((nome.to_string(), hash.to_string()));
    }
    let mut texto = String::from(
        "# Senhas do Upaon (hash Argon2id). Só a raiz lê. Mude com o comando senha.\n",
    );
    for (nome, hash) in senhas {
        texto += &format!("{nome} = \"{hash}\"\n");
    }
    gravar_texto(ARQUIVO_SENHAS, &texto)
}

/// Lê uma linha da entrada sem mostrar o que se digita. No console, usa o
/// modo sem eco; no `ponte shell`, manda ao `ponte` o pedido de esconder.
pub fn pedir(pergunta: &str, pendente: &mut Vec<u8>) -> Option<String> {
    let no_console = libupaon::arquivos::sem_eco(true).is_ok();
    if !no_console {
        libupaon::imprimir!("\x1b]upaon;eco=0\x07");
    }
    libupaon::imprimir!("{pergunta}");
    let linha = libupaon::ler_linha(pendente);
    if no_console {
        let _ = libupaon::arquivos::sem_eco(false);
    } else {
        libupaon::imprimir!("\x1b]upaon;eco=1\x07");
        libupaon::imprimirln!();
    }
    linha
}

/// A menor senha que o Upaon aceita.
pub const MENOR_SENHA: usize = 4;

/// Pede uma senha nova duas vezes. `None` se as duas não batem, se é curta
/// demais ou se a entrada acabou (a mensagem já saiu na tela).
pub fn pedir_nova(pendente: &mut Vec<u8>) -> Option<String> {
    let nova = pedir("senha nova: ", pendente)?;
    if nova.chars().count() < MENOR_SENHA {
        libupaon::eimprimirln!("A senha precisa de pelo menos {MENOR_SENHA} letras.");
        return None;
    }
    let repetida = pedir("repita a senha nova: ", pendente)?;
    if repetida != nova {
        libupaon::eimprimirln!("As duas senhas não são iguais.");
        return None;
    }
    Some(nova)
}
