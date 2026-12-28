//! Comandos do sistema: ver, mem, ligado, limpa, desligar e reiniciar.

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

/// `usb` (lsusb): os aparelhos USB ligados, com a porta (a do controlador
/// e a de cada hub no caminho), a velocidade, o id e o que cada um é.
pub fn usb(_args: &[&str]) -> i32 {
    mostrar_arquivo("usb", "/info/usb")
}

pub fn data(_args: &[&str]) -> i32 {
    match libupaon::relogio() {
        Some(s) => {
            let (a, m, d, h, mi, se) = libupaon::data(s);
            libupaon::imprimirln!("{a:04}-{m:02}-{d:02} {h:02}:{mi:02}:{se:02} UTC");
            0
        }
        None => {
            libupaon::eimprimirln!("data: o aparelho não tem relógio");
            1
        }
    }
}

pub fn ligado(_args: &[&str]) -> i32 {
    let segundos = tempo() / 1000;
    imprimirln!(
        "Ligado há {}h {}min {}s",
        segundos / 3600,
        segundos / 60 % 60,
        segundos % 60
    );
    0
}

pub fn limpa(_args: &[&str]) -> i32 {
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

/// `quem`: o usuário e os grupos do processo (como o `whoami` e o `id`).
pub fn quem(_args: &[&str]) -> i32 {
    let eu = libupaon::usuario::quem_sou();
    let contas = libcontas::Contas::ler().unwrap_or_default();
    let mut grupos = alloc::vec![contas.nome_do_grupo(eu.gid)];
    for gid in &eu.grupos[..eu.quantos_grupos as usize] {
        grupos.push(contas.nome_do_grupo(*gid));
    }
    imprimirln!(
        "{} (número {}), grupos: {}",
        contas.nome_do_usuario(eu.uid),
        eu.uid,
        grupos.join(", ")
    );
    if eu.uid_efetivo != eu.uid {
        imprimirln!(
            "usuário efetivo: {}",
            contas.nome_do_usuario(eu.uid_efetivo)
        );
    }
    0
}
