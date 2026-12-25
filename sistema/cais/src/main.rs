//! `cais`: o lado do aparelho do `ponte shell`. É onde a ponte chega.
//!
//! Serviço do `farol` (`/config/farol/cais.toml`). Escuta a porta TCP 5555
//! e, a cada conexão, roda um `mare` com a entrada, a saída e os erros
//! ligados na conexão. Do outro lado, no computador, o `ponte shell` manda
//! o que se digita e mostra o que volta.
//!
//! Os usuários e as senhas só chegam na Etapa 7. Até lá, o `cais` só aceita
//! conexões da rede interna do QEMU (10.0.2.0/24), onde quem conecta é o
//! próprio computador que roda o QEMU; as outras são recusadas e anotadas
//! em `/estado/diario/cais.log`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;

use libupaon::abi::modo;
use libupaon::arquivos::Arquivo;
use libupaon::rede::{self, Ipv4};
use libupaon::{Erro, eimprimirln, processo};

libupaon::programa!(principal);

const PORTA: u16 = 5555;
const SHELL: &str = "/sistema/atual/bin/mare";
const ARQUIVO_DIARIO: &str = "/estado/diario/cais.log";
/// A rede interna do QEMU, a única aceita até a Etapa 7.
const REDE_ACEITA: (Ipv4, u8) = (Ipv4([10, 0, 2, 0]), 24);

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
        // Recolhe os shells que já terminaram.
        while let Ok(Some(_)) = processo::esperar(0, true) {}
        if !ip.mesma_rede(REDE_ACEITA.0, REDE_ACEITA.1) {
            anotar(&format!(
                "recusei a conexão de {ip}:{porta} (fora da rede do QEMU)"
            ));
            let _ = conexao.escrever(
                "O Upaon só aceita o ponte shell da rede interna do QEMU até a Etapa 7, quando chegam as senhas.\n"
                    .as_bytes(),
            );
            continue;
        }
        let d = conexao.descritor() as i64;
        match processo::criar(SHELL, &["mare"], [d, d, d]) {
            Ok(pid) => anotar(&format!("shell {pid} para {ip}:{porta}")),
            Err(e) => {
                anotar(&format!("o shell não abriu para {ip}:{porta}: {e}"));
                let _ = conexao.escrever(format!("cais: o shell não abriu: {e}\n").as_bytes());
            }
        }
        // A conexão fecha quando o shell terminar: ele fica com a cópia dele.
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
