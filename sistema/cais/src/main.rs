//! `cais`: o lado do aparelho do `ponte shell`. É onde a ponte chega.
//!
//! Serviço do `farol` (`/config/farol/cais.toml`). Escuta a porta TCP 5555
//! e, a cada conexão, roda um `login` com a entrada, a saída e os erros
//! ligados na conexão: quem conecta entra com usuário e senha, e o `login`
//! abre o `mare` da conta. Do outro lado, no computador, o `ponte shell`
//! manda o que se digita e mostra o que volta.
//!
//! Desde a Etapa 7, com senhas, o `cais` aceita conexões de qualquer rede.
//! Cada conexão fica anotada em `/estado/diario/cais.log`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;

use libupaon::abi::modo;
use libupaon::arquivos::Arquivo;
use libupaon::rede;
use libupaon::{Erro, eimprimirln, processo};

libupaon::programa!(principal);

const PORTA: u16 = 5555;
const LOGIN: &str = "/sistema/atual/bin/login";
const ARQUIVO_DIARIO: &str = "/estado/diario/cais.log";

fn principal() -> i32 {
    let escuta = match rede::escutar(PORTA) {
        Ok(escuta) => escuta,
        Err(Erro::SemRede) => {
            // Sem placa de rede não há o que fazer, e não é falha.
            anotar("sem placa de rede: o ponte shell não funciona neste aparelho");
            return 0;
        }
        Err(e) => {
            anotar(&format!("não consegui escutar a porta {PORTA}: {e}"));
            eimprimirln!("cais: não consegui escutar a porta {PORTA}: {e}");
            return 1;
        }
    };
    anotar(&format!("escutando a porta {PORTA}"));
    loop {
        let (conexao, ip, porta) = match rede::aceitar(&escuta) {
            Ok(trio) => trio,
            Err(e) => {
                anotar(&format!("aceitar falhou: {e}"));
                return 1;
            }
        };
        // Recolhe os logins que já terminaram.
        while let Ok(Some(_)) = processo::esperar(0, true) {}
        let d = conexao.descritor() as i64;
        match processo::criar(LOGIN, &["login"], [d, d, d]) {
            Ok(pid) => anotar(&format!("login {pid} para {ip}:{porta}")),
            Err(e) => {
                anotar(&format!("o login não abriu para {ip}:{porta}: {e}"));
                let _ = conexao.escrever(format!("cais: o login não abriu: {e}\n").as_bytes());
            }
        }
        // A conexão fecha quando o login (e o shell) terminar: ele fica com
        // a cópia dele.
        drop(conexao);
    }
}

fn anotar(texto: &str) {
    let ms = libupaon::tempo();
    let linha = format!("[{:>5}.{:03}] {texto}\n", ms / 1000, ms % 1000);
    if let Ok(arquivo) = Arquivo::abrir(
        ARQUIVO_DIARIO,
        modo::ESCREVER | modo::CRIAR | modo::ACRESCENTAR,
    ) {
        let _ = arquivo.escrever(linha.as_bytes());
    }
}
