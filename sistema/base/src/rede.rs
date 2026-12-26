//! Comandos de rede: rede, ping, dns, baixar e conexoes.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libupaon::arquivos::{self, Arquivo};
use libupaon::rede::{self, Ipv4};
use libupaon::{Erro, dormir, eimprimirln, imprimirln, tempo};

/// Quanto `rede dhcp` espera o servidor responder.
const ESPERA_DHCP_MS: u64 = 10_000;
/// Quanto cada ping espera a resposta.
const ESPERA_PING_MS: u64 = 2_000;

pub fn rede(args: &[&str]) -> i32 {
    match args {
        [] => mostrar_interfaces(),
        ["dhcp", interface] => dhcp(interface),
        ["fixo", interface, endereco, rota] => fixo(interface, endereco, rota, None),
        ["fixo", interface, endereco, rota, dns] => fixo(interface, endereco, rota, Some(dns)),
        ["desliga", interface] => match rede::desligar(interface) {
            Ok(()) => {
                imprimirln!("{interface}: sem endereço");
                0
            }
            Err(e) => falhou_interface(interface, e),
        },
        _ => {
            eimprimirln!("Uso: rede");
            eimprimirln!("     rede dhcp <interface>");
            eimprimirln!("     rede fixo <interface> <ip/máscara> <rota> [dns]");
            eimprimirln!("     rede desliga <interface>");
            1
        }
    }
}

fn falhou_interface(interface: &str, e: Erro) -> i32 {
    match e {
        Erro::NaoEncontrado => eimprimirln!("rede: {interface} não existe (veja \"rede\")"),
        Erro::SemRede => eimprimirln!("rede: o aparelho não tem placa de rede"),
        e => eimprimirln!("rede: {interface}: {e}"),
    }
    1
}

fn mostrar_interfaces() -> i32 {
    let interfaces = rede::interfaces();
    if interfaces.is_empty() {
        imprimirln!("Nenhuma placa de rede.");
        return 0;
    }
    for i in interfaces {
        let endereco = match i.endereco {
            Some((ip, prefixo)) => format!("{ip}/{prefixo}"),
            None if i.modo == "dhcp" => "esperando o DHCP".to_string(),
            None => "sem endereço".to_string(),
        };
        imprimirln!("{}: {} ({})", i.nome, endereco, i.modo);
        let nenhum = || "nenhum".to_string();
        imprimirln!(
            "  rota {}, DNS {}",
            i.rota.map(|r| r.to_string()).unwrap_or_else(nenhum),
            i.dns.map(|d| d.to_string()).unwrap_or_else(nenhum)
        );
        imprimirln!(
            "  MAC {}, {} quadros recebidos e {} enviados",
            i.mac,
            i.recebidos,
            i.enviados
        );
    }
    0
}

fn dhcp(interface: &str) -> i32 {
    if let Err(e) = rede::configurar_dhcp(interface) {
        return falhou_interface(interface, e);
    }
    let inicio = tempo();
    while tempo() - inicio < ESPERA_DHCP_MS {
        let endereco = rede::interfaces()
            .into_iter()
            .find(|i| i.nome == interface)
            .and_then(|i| i.endereco);
        if let Some((ip, prefixo)) = endereco {
            imprimirln!("{interface}: {ip}/{prefixo} pelo DHCP");
            return 0;
        }
        dormir(200);
    }
    eimprimirln!(
        "rede: o DHCP não respondeu em {} segundos; a interface continua pedindo",
        ESPERA_DHCP_MS / 1000
    );
    1
}

fn fixo(interface: &str, endereco: &str, rota: &str, dns: Option<&str>) -> i32 {
    let Some((ip, prefixo)) = rede::ler_endereco_com_mascara(endereco) else {
        eimprimirln!("rede: endereço inválido: {endereco} (exemplo: 10.0.2.15/24)");
        return 1;
    };
    let Ok(rota) = rota.parse::<Ipv4>() else {
        eimprimirln!("rede: rota inválida: {rota}");
        return 1;
    };
    // Sem DNS, usa a rota, que em casa costuma ser o roteador.
    let dns = match dns {
        Some(dns) => match dns.parse::<Ipv4>() {
            Ok(dns) => dns,
            Err(()) => {
                eimprimirln!("rede: DNS inválido: {dns}");
                return 1;
            }
        },
        None => rota,
    };
    match rede::configurar_fixo(interface, ip, prefixo, Some(rota), Some(dns)) {
        Ok(()) => {
            imprimirln!("{interface}: {ip}/{prefixo}, rota {rota}, DNS {dns}");
            0
        }
        Err(e) => falhou_interface(interface, e),
    }
}

/// Acha o IPv4 de um nome, com a mensagem de erro do comando.
fn resolver(comando: &str, nome: &str) -> Option<Ipv4> {
    match rede::resolver(nome) {
        Ok(ip) => Some(ip),
        Err(Erro::NaoEncontrado) => {
            eimprimirln!("{comando}: o nome {nome} não existe");
            None
        }
        Err(Erro::TempoEsgotado) => {
            eimprimirln!("{comando}: o servidor de DNS não respondeu para {nome}");
            None
        }
        Err(Erro::ArgumentoInvalido) => {
            eimprimirln!("{comando}: nome inválido: {nome}");
            None
        }
        Err(e) => {
            eimprimirln!("{comando}: {nome}: {e}");
            None
        }
    }
}

pub fn ping(args: &[&str]) -> i32 {
    let (vezes, destino) = match args {
        [destino] => (4, *destino),
        ["-c", n, destino] => match n.parse::<u32>() {
            Ok(n) if n > 0 => (n, *destino),
            _ => {
                eimprimirln!("ping: -c precisa de um número maior que zero");
                return 1;
            }
        },
        _ => {
            eimprimirln!("Uso: ping [-c vezes] <endereço ou nome>");
            return 1;
        }
    };
    let Some(ip) = resolver("ping", destino) else {
        return 1;
    };
    if destino == ip.to_string() {
        imprimirln!("ping {ip}");
    } else {
        imprimirln!("ping {destino} ({ip})");
    }
    let mut respondidos = 0;
    for n in 1..=vezes {
        let inicio = tempo();
        match rede::ping(ip, ESPERA_PING_MS) {
            Ok(ms) => {
                respondidos += 1;
                if ms == 0 {
                    imprimirln!("resposta de {ip}: número {n}, menos de 10 ms");
                } else {
                    imprimirln!("resposta de {ip}: número {n}, {ms} ms");
                }
            }
            Err(Erro::TempoEsgotado) => imprimirln!("sem resposta: número {n}"),
            Err(e) => {
                eimprimirln!("ping: {e}");
                return 1;
            }
        }
        let passou = tempo() - inicio;
        if n < vezes && passou < 1000 {
            dormir(1000 - passou);
        }
    }
    let perda = (vezes - respondidos) * 100 / vezes;
    imprimirln!("{vezes} enviados, {respondidos} respondidos, {perda}% de perda");
    if respondidos > 0 { 0 } else { 1 }
}

pub fn dns(args: &[&str]) -> i32 {
    let [nome] = args else {
        eimprimirln!("Uso: dns <nome>");
        return 1;
    };
    match resolver("dns", nome) {
        Some(ip) => {
            imprimirln!("{nome}: {ip}");
            0
        }
        None => 1,
    }
}

pub fn conexoes(_args: &[&str]) -> i32 {
    let texto = match arquivos::ler_arquivo("/info/conexoes") {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) => {
            eimprimirln!("conexoes: {e}");
            return 1;
        }
    };
    let linhas: Vec<Vec<&str>> = texto
        .lines()
        .map(|l| l.split_whitespace().collect())
        .filter(|c: &Vec<&str>| c.len() == 4)
        .collect();
    if linhas.is_empty() {
        imprimirln!("Nenhuma conexão.");
        return 0;
    }
    imprimirln!("{:<5} {:<22} {:<22} estado", "tipo", "local", "remoto");
    for campos in linhas {
        imprimirln!(
            "{:<5} {:<22} {:<22} {}",
            campos[0],
            campos[1],
            campos[2],
            campos[3]
        );
    }
    0
}

/// O nome do arquivo quando não se dá um: o fim do caminho.
fn nome_do_caminho(caminho: &str) -> String {
    let caminho = caminho.split(['?', '#']).next().unwrap_or("");
    match caminho.rsplit('/').next() {
        Some(nome) if !nome.is_empty() => nome.to_string(),
        _ => "index.html".to_string(),
    }
}

pub fn baixar(args: &[&str]) -> i32 {
    let (endereco, destino) = match args {
        [endereco] => (*endereco, None),
        [endereco, destino] => (*endereco, Some(*destino)),
        _ => {
            eimprimirln!("Uso: baixar <http://... ou https://...> [arquivo]");
            return 1;
        }
    };
    let url = match libhttp::Url::ler(endereco) {
        Ok(url) => url,
        Err(e) => {
            eimprimirln!("baixar: {e}");
            return 1;
        }
    };
    let aberto = libhttp::abrir(&url, "Upaon-baixar", |nova| {
        imprimirln!("Indo para {nova}");
    });
    let (url, mut conexao, resposta) = match aberto {
        Ok(trio) => trio,
        Err(e) => {
            eimprimirln!("baixar: {e}");
            return 1;
        }
    };
    if resposta.codigo != 200 {
        eimprimirln!(
            "baixar: o servidor respondeu {} {}",
            resposta.codigo,
            resposta.frase
        );
        return 1;
    }
    let destino = destino
        .map(String::from)
        .unwrap_or_else(|| nome_do_caminho(&url.caminho));
    let arquivo = match Arquivo::criar(&destino) {
        Ok(a) => a,
        Err(e) => {
            eimprimirln!("baixar: {destino}: {e}");
            return 1;
        }
    };
    let mut total = resposta.resto.len() as u64;
    if let Err(e) = arquivo.escrever(&resposta.resto) {
        eimprimirln!("baixar: {destino}: {e}");
        return 1;
    }
    let mut espaco = [0u8; 4096];
    loop {
        let n = match conexao.ler(&mut espaco) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                eimprimirln!("baixar: {e}");
                return 1;
            }
        };
        if let Err(e) = arquivo.escrever(&espaco[..n]) {
            eimprimirln!("baixar: {destino}: {e}");
            return 1;
        }
        total += n as u64;
    }
    if let Some(esperado) = resposta.tamanho
        && total < esperado
    {
        eimprimirln!("baixar: a conexão caiu com {total} de {esperado} bytes");
        return 1;
    }
    let seguro = if url.seguro { ", por HTTPS" } else { "" };
    imprimirln!("Baixado: {destino} ({total} bytes{seguro})");
    0
}
