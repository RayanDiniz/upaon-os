//! Comandos do sistema: ver, mem, uptime, clear, desligar e reiniciar.

use libupaon::arquivos;
use libupaon::{eimprimirln, imprimir, imprimirln, tempo};

fn mostrar_arquivo(comando: &str, caminho: &str) -> i32 {
    match arquivos::ler_arquivo(caminho) {
        Ok(dados) => {
            imprimir!("{}", alloc::string::String::from_utf8_lossy(&dados));
            0
        }
        Err(e) => {
            eimprimirln!("{comando}: {e}");
            1
        }
    }
}

pub fn ver(_args: &[&str]) -> i32 {
    mostrar_arquivo("ver", "/info/nucleo")
}

pub fn mem(_args: &[&str]) -> i32 {
    mostrar_arquivo("mem", "/info/memoria")
}

pub fn uptime(_args: &[&str]) -> i32 {
    let segundos = tempo() / 1000;
    imprimirln!(
        "Ligado há {}h {}min {}s",
        segundos / 3600,
        segundos / 60 % 60,
        segundos % 60
    );
    0
}

pub fn clear(_args: &[&str]) -> i32 {
    // Avanço de página: o console do núcleo limpa a tela.
    imprimir!("\u{c}");
    0
}

pub fn desligar(_args: &[&str]) -> i32 {
    imprimirln!("Desligando. Até logo.");
    let erro = libupaon::desligar();
    eimprimirln!("desligar: {erro}");
    1
}

pub fn reiniciar(_args: &[&str]) -> i32 {
    imprimirln!("Reiniciando...");
    let erro = libupaon::reiniciar();
    eimprimirln!("reiniciar: {erro}");
    1
}
