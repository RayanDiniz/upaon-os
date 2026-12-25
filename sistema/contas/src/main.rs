//! `contas`: cria, remove e lista contas e grupos (Etapa 7).
//!
//! ```text
//! contas                         lista as contas e os grupos
//! contas criar <nome>            conta nova, com pasta pessoal e senha
//! contas remover <nome>          tira a conta (pergunta se apaga a pasta)
//! contas grupo <grupo> <nome>    põe a conta num grupo
//! ```
//!
//! Listar, qualquer um lista; mudar, só a raiz (`elevar contas criar
//! maria`).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libcontas::{Conta, Contas, Grupo, PASTA_USUARIOS, nome_valido, senhas};
use libupaon::abi::tipo;
use libupaon::arquivos;
use libupaon::{argumentos, eimprimirln, imprimir, imprimirln};

libupaon::programa!(principal);

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    let mut contas = match Contas::ler() {
        Ok(c) => c,
        Err(e) => {
            eimprimirln!(
                "contas: não consegui ler {}: {e}",
                libcontas::ARQUIVO_CONTAS
            );
            return 1;
        }
    };
    let muda = !matches!(args.as_slice(), [] | ["lista"]);
    if muda && libupaon::usuario::quem_sou().uid_efetivo != 0 {
        eimprimirln!("contas: só a raiz muda as contas (use elevar contas ...)");
        return 1;
    }
    let resposta = match args.as_slice() {
        [] | ["lista"] => {
            listar(&contas);
            Ok(())
        }
        ["criar", nome] => criar(&mut contas, nome),
        ["remover", nome] => remover(&mut contas, nome),
        ["grupo", grupo, nome] => por_no_grupo(&mut contas, grupo, nome),
        _ => {
            eimprimirln!("Uso: contas [lista]");
            eimprimirln!("     contas criar <nome>");
            eimprimirln!("     contas remover <nome>");
            eimprimirln!("     contas grupo <grupo> <nome>");
            return 1;
        }
    };
    match resposta {
        Ok(()) => 0,
        Err(e) => {
            eimprimirln!("contas: {e}");
            1
        }
    }
}

fn listar(contas: &Contas) {
    imprimirln!("{:<16} {:>6}  {:<24} pasta", "conta", "número", "grupos");
    for c in &contas.contas {
        imprimirln!(
            "{:<16} {:>6}  {:<24} {}",
            c.nome,
            c.uid,
            c.grupos.join(", "),
            c.pasta
        );
    }
    imprimir!("Grupos:");
    for g in &contas.grupos {
        imprimir!(" {} ({})", g.nome, g.gid);
    }
    imprimirln!();
}

fn criar(contas: &mut Contas, nome: &str) -> Result<(), String> {
    if !nome_valido(nome) {
        return Err(format!(
            "nome inválido: {nome} (letras minúsculas, números, - e _; começando com letra)"
        ));
    }
    if contas.conta(nome).is_some() || contas.grupo(nome).is_some() {
        return Err(format!("{nome} já existe"));
    }
    let numero = contas.proximo_numero();
    let pasta = format!("{PASTA_USUARIOS}/{nome}");
    imprimirln!("Senha da conta {nome}:");
    let mut pendente = Vec::new();
    let senha = senhas::pedir_nova(&mut pendente).ok_or("a conta não foi criada")?;
    contas.grupos.push(Grupo {
        nome: nome.into(),
        gid: numero,
    });
    contas.contas.push(Conta {
        nome: nome.into(),
        uid: numero,
        grupos: alloc::vec![nome.into()],
        pasta: pasta.clone(),
    });
    contas
        .gravar()
        .map_err(|e| format!("não consegui gravar: {e}"))?;
    senhas::definir(nome, Some(&senhas::gerar(&senha)))
        .map_err(|e| format!("não consegui gravar a senha: {e}"))?;
    match arquivos::criar_pasta(&pasta) {
        Ok(()) | Err(libupaon::Erro::JaExiste) => {
            let _ = arquivos::mudar_dono(&pasta, Some(numero), Some(numero));
            let _ = arquivos::mudar_permissoes(&pasta, 0o700);
        }
        Err(e) => eimprimirln!("contas: não consegui criar {pasta}: {e}"),
    }
    imprimirln!("Conta {nome} criada (número {numero}, pasta {pasta}).");
    Ok(())
}

fn remover(contas: &mut Contas, nome: &str) -> Result<(), String> {
    let conta = contas
        .conta(nome)
        .cloned()
        .ok_or_else(|| format!("a conta {nome} não existe"))?;
    if conta.uid == 0 {
        return Err("a conta raiz fica".into());
    }
    contas.contas.retain(|c| c.nome != nome);
    // O grupo com o nome da conta sai junto, se ninguém mais é dele.
    let usado = contas
        .contas
        .iter()
        .any(|c| c.grupos.iter().any(|g| g == nome));
    if !usado {
        contas.grupos.retain(|g| g.nome != nome);
    }
    contas
        .gravar()
        .map_err(|e| format!("não consegui gravar: {e}"))?;
    let _ = senhas::definir(nome, None);
    imprimirln!("Conta {nome} removida.");
    if arquivos::info(&conta.pasta).is_ok() {
        imprimir!("Apagar a pasta {} também? (s/n) ", conta.pasta);
        let mut pendente = Vec::new();
        let resposta = libupaon::ler_linha(&mut pendente).unwrap_or_default();
        if resposta.trim().eq_ignore_ascii_case("s") {
            apagar_tudo(&conta.pasta).map_err(|e| format!("{}: {e}", conta.pasta))?;
            imprimirln!("Pasta {} apagada.", conta.pasta);
        }
    }
    Ok(())
}

fn apagar_tudo(caminho: &str) -> Result<(), libupaon::Erro> {
    if arquivos::info(caminho)?.tipo == tipo::PASTA as u64 {
        for entrada in arquivos::listar(caminho)? {
            apagar_tudo(&format!("{caminho}/{}", entrada.nome))?;
        }
    }
    arquivos::remover(caminho)
}

fn por_no_grupo(contas: &mut Contas, grupo: &str, nome: &str) -> Result<(), String> {
    if contas.grupo(grupo).is_none() {
        return Err(format!("o grupo {grupo} não existe"));
    }
    let conta = contas
        .contas
        .iter_mut()
        .find(|c| c.nome == nome)
        .ok_or_else(|| format!("a conta {nome} não existe"))?;
    if conta.grupos.iter().any(|g| g == grupo) {
        return Err(format!("{nome} já está no grupo {grupo}"));
    }
    conta.grupos.push(grupo.into());
    contas
        .gravar()
        .map_err(|e| format!("não consegui gravar: {e}"))?;
    imprimirln!("{nome} agora está no grupo {grupo} (vale na próxima entrada).");
    Ok(())
}
