//! Rede: endereços IPv4, conexões TCP, ping, DNS e a configuração da
//! interface.
//!
//! Uma conexão é um `Arquivo`: `ler` espera chegar algo (0 é o outro lado
//! fechou), `escrever` manda, e a conexão fecha quando o `Arquivo` sai de
//! cena.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use upaon_abi::chamada;

use crate::arquivos::{self, Arquivo};
use crate::{Erro, bruto, resultado};

/// Um endereço IPv4.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Ipv4(pub [u8; 4]);

impl Ipv4 {
    pub const NENHUM: Ipv4 = Ipv4([0; 4]);

    /// Como o núcleo recebe: o primeiro byte no mais alto.
    pub fn numero(self) -> u32 {
        u32::from_be_bytes(self.0)
    }

    pub fn de_numero(numero: u32) -> Self {
        Ipv4(numero.to_be_bytes())
    }

    /// Diz se `outro` está na mesma rede, com máscara de `prefixo` bits.
    pub fn mesma_rede(self, outro: Ipv4, prefixo: u8) -> bool {
        let mascara = if prefixo == 0 {
            0
        } else {
            u32::MAX << (32 - prefixo.min(32) as u32)
        };
        self.numero() & mascara == outro.numero() & mascara
    }
}

impl fmt::Display for Ipv4 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}

impl FromStr for Ipv4 {
    type Err = ();

    fn from_str(texto: &str) -> Result<Self, ()> {
        let mut bytes = [0u8; 4];
        let mut partes = texto.split('.');
        for byte in bytes.iter_mut() {
            let parte = partes.next().ok_or(())?;
            if parte.is_empty() || parte.len() > 3 || !parte.bytes().all(|b| b.is_ascii_digit()) {
                return Err(());
            }
            *byte = parte.parse().map_err(|_| ())?;
        }
        if partes.next().is_some() {
            return Err(());
        }
        Ok(Ipv4(bytes))
    }
}

/// Lê `10.0.2.15/24`. Sem a barra, a máscara é /24.
pub fn ler_endereco_com_mascara(texto: &str) -> Option<(Ipv4, u8)> {
    let (ip, prefixo) = match texto.split_once('/') {
        Some((ip, prefixo)) => (ip, prefixo.parse().ok().filter(|p| *p <= 32)?),
        None => (texto, 24),
    };
    Some((ip.parse().ok()?, prefixo))
}

/// Pede o endereço da interface ao DHCP. O endereço chega depois, quando o
/// servidor responder: confira com `interfaces`.
pub fn configurar_dhcp(interface: &str) -> Result<(), Erro> {
    configurar(interface, 1, 0, 0)
}

/// Põe um endereço fixo na interface.
pub fn configurar_fixo(
    interface: &str,
    endereco: Ipv4,
    prefixo: u8,
    rota: Option<Ipv4>,
    dns: Option<Ipv4>,
) -> Result<(), Erro> {
    let numero = |ip: Option<Ipv4>| ip.unwrap_or(Ipv4::NENHUM).numero() as usize;
    configurar(
        interface,
        2,
        endereco.numero() as usize | (prefixo as usize) << 32,
        numero(rota) | numero(dns) << 32,
    )
}

/// Tira o endereço da interface.
pub fn desligar(interface: &str) -> Result<(), Erro> {
    configurar(interface, 0, 0, 0)
}

fn configurar(
    interface: &str,
    modo: usize,
    endereco: usize,
    rota_e_dns: usize,
) -> Result<(), Erro> {
    // SEGURANÇA: o núcleo só lê o nome.
    resultado(unsafe {
        bruto::chamada5(
            chamada::CONFIGURAR_REDE,
            interface.as_ptr() as usize,
            interface.len(),
            modo,
            endereco,
            rota_e_dns,
        )
    })
    .map(|_| ())
}

/// Abre uma conexão TCP com `ip:porta`.
pub fn conectar(ip: Ipv4, porta: u16) -> Result<Arquivo, Erro> {
    // SEGURANÇA: chamada sem ponteiros.
    let descritor = resultado(unsafe {
        bruto::chamada2(chamada::CONECTAR, ip.numero() as usize, porta as usize)
    })?;
    Ok(arquivo(descritor))
}

/// Espera conexões TCP na `porta`.
pub fn escutar(porta: u16) -> Result<Arquivo, Erro> {
    // SEGURANÇA: chamada sem ponteiros.
    let descritor = resultado(unsafe { bruto::chamada1(chamada::ESCUTAR, porta as usize) })?;
    Ok(arquivo(descritor))
}

/// Espera chegar uma conexão na porta de `escutar` e devolve a conexão e
/// quem conectou.
pub fn aceitar(escuta: &Arquivo) -> Result<(Arquivo, Ipv4, u16), Erro> {
    let mut origem = [0u32; 2];
    // SEGURANÇA: o núcleo escreve 8 bytes em `origem`.
    let descritor = resultado(unsafe {
        bruto::chamada2(
            chamada::ACEITAR,
            escuta.descritor(),
            origem.as_mut_ptr() as usize,
        )
    })?;
    Ok((
        arquivo(descritor),
        Ipv4::de_numero(origem[0]),
        origem[1] as u16,
    ))
}

fn arquivo(descritor: usize) -> Arquivo {
    core::mem::ManuallyDrop::into_inner(Arquivo::do_descritor(descritor))
}

/// Manda um ping e devolve em quantos milissegundos a resposta chegou.
pub fn ping(ip: Ipv4, espera_ms: u64) -> Result<u64, Erro> {
    // SEGURANÇA: chamada sem ponteiros.
    resultado(unsafe { bruto::chamada2(chamada::PING, ip.numero() as usize, espera_ms as usize) })
        .map(|ms| ms as u64)
}

/// Procura o IPv4 de um nome no DNS. Um IPv4 escrito volta direto.
pub fn resolver(nome: &str) -> Result<Ipv4, Erro> {
    // SEGURANÇA: o núcleo só lê o nome.
    let numero = resultado(unsafe {
        bruto::chamada2(chamada::RESOLVER, nome.as_ptr() as usize, nome.len())
    })?;
    Ok(Ipv4::de_numero(numero as u32))
}

/// Uma interface de rede, como `/info/rede` mostra.
pub struct Interface {
    pub nome: String,
    pub mac: String,
    /// `dhcp`, `fixo` ou `desligada`.
    pub modo: String,
    pub endereco: Option<(Ipv4, u8)>,
    pub rota: Option<Ipv4>,
    pub dns: Option<Ipv4>,
    pub recebidos: u64,
    pub enviados: u64,
}

/// As interfaces de rede do aparelho.
pub fn interfaces() -> Vec<Interface> {
    let Ok(bytes) = arquivos::ler_arquivo("/info/rede") else {
        return Vec::new();
    };
    let texto = String::from_utf8_lossy(&bytes);
    let mut lista = Vec::new();
    for linha in texto.lines() {
        let mut campos = linha.split_whitespace();
        let Some(nome) = campos.next() else {
            continue;
        };
        let mut interface = Interface {
            nome: nome.into(),
            mac: String::new(),
            modo: String::new(),
            endereco: None,
            rota: None,
            dns: None,
            recebidos: 0,
            enviados: 0,
        };
        for campo in campos {
            let Some((chave, valor)) = campo.split_once('=') else {
                continue;
            };
            match chave {
                "mac" => interface.mac = valor.into(),
                "modo" => interface.modo = valor.into(),
                "ip" => interface.endereco = ler_endereco_com_mascara(valor),
                "rota" => interface.rota = valor.parse().ok(),
                "dns" => interface.dns = valor.parse().ok(),
                "recebidos" => interface.recebidos = valor.parse().unwrap_or(0),
                "enviados" => interface.enviados = valor.parse().unwrap_or(0),
                _ => {}
            }
        }
        lista.push(interface);
    }
    lista
}
