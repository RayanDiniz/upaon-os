//! HTTP/1.0 e HTTPS para os programas do Upaon: o `baixar` e o `upa`.
//!
//! O HTTPS usa o TLS 1.3 do `rustls`, com a criptografia dos crates
//! RustCrypto (`rustls-rustcrypto`), os certificados raiz da Mozilla
//! (`webpki-roots`) embutidos no programa, e também os de
//! `/config/certificados/*.pem` (o administrador pode juntar uma
//! autoridade própria; a imagem de desenvolvimento junta a do teste). A
//! validade dos certificados é conferida com o relógio do aparelho.

#![no_std]

extern crate alloc;

mod tls;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libupaon::Erro;
use libupaon::arquivos::Arquivo;
use libupaon::rede::{self, Ipv4};

/// O maior cabeçalho de resposta aceito.
const MAIOR_CABECALHO: usize = 16 * 1024;
/// Quantos redirecionamentos seguir.
pub const MAXIMO_REDIRECIONAMENTOS: usize = 4;

/// Um endereço `http://` ou `https://servidor[:porta]/caminho`.
#[derive(Clone, Debug)]
pub struct Url {
    pub seguro: bool,
    pub servidor: String,
    pub porta: u16,
    pub caminho: String,
}

impl Url {
    pub fn ler(texto: &str) -> Result<Url, String> {
        let (seguro, resto) = if let Some(r) = texto.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = texto.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(format!(
                "endereço inválido: {texto} (comece com http:// ou https://)"
            ));
        };
        let (servidor_porta, caminho) = match resto.find('/') {
            Some(i) => (&resto[..i], &resto[i..]),
            None => (resto, "/"),
        };
        let (servidor, porta) = match servidor_porta.rsplit_once(':') {
            Some((servidor, porta)) => (
                servidor,
                porta
                    .parse()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or_else(|| format!("porta inválida: {porta}"))?,
            ),
            None => (servidor_porta, if seguro { 443 } else { 80 }),
        };
        if servidor.is_empty() {
            return Err(format!("endereço sem servidor: {texto}"));
        }
        Ok(Url {
            seguro,
            servidor: servidor.into(),
            porta,
            caminho: caminho.into(),
        })
    }

    /// Um endereço que veio num redirecionamento, relativo a este.
    pub fn juntar(&self, local: &str) -> Result<Url, String> {
        if local.starts_with('/') {
            Ok(Url {
                caminho: local.into(),
                ..self.clone()
            })
        } else {
            Url::ler(local)
        }
    }
}

impl core::fmt::Display for Url {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let esquema = if self.seguro { "https" } else { "http" };
        let padrao = if self.seguro { 443 } else { 80 };
        if self.porta == padrao {
            write!(f, "{esquema}://{}{}", self.servidor, self.caminho)
        } else {
            write!(
                f,
                "{esquema}://{}:{}{}",
                self.servidor, self.porta, self.caminho
            )
        }
    }
}

/// Uma conexão aberta, com ou sem TLS.
pub enum Conexao {
    Aberta(Arquivo),
    Segura(Box<tls::Segura>),
}

impl Conexao {
    /// Lê o que chegou. `Ok(0)` é o fim.
    pub fn ler(&mut self, espaco: &mut [u8]) -> Result<usize, String> {
        match self {
            Conexao::Aberta(a) => a.ler(espaco).map_err(|e| format!("a conexão caiu: {e}")),
            Conexao::Segura(s) => s.ler(espaco),
        }
    }

    pub fn escrever(&mut self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Conexao::Aberta(a) => a
                .escrever(bytes)
                .map_err(|e| format!("a conexão caiu: {e}")),
            Conexao::Segura(s) => s.escrever(bytes),
        }
    }
}

/// O endereço IP de um servidor (um IP escrito ou um nome no DNS).
pub fn resolver(servidor: &str) -> Result<Ipv4, String> {
    if let Ok(ip) = servidor.parse::<Ipv4>() {
        return Ok(ip);
    }
    rede::resolver(servidor).map_err(|e| match e {
        Erro::NaoEncontrado => format!("o nome {servidor} não existe"),
        Erro::SemRede => "sem rede: o aparelho não tem endereço".into(),
        e => format!("não achei {servidor}: {e}"),
    })
}

/// Abre a conexão (com o TLS, no `https`).
pub fn conectar(url: &Url) -> Result<Conexao, String> {
    let ip = resolver(&url.servidor)?;
    let tcp = rede::conectar(ip, url.porta).map_err(|e| match e {
        Erro::Recusado => format!("{}:{} recusou a conexão", url.servidor, url.porta),
        Erro::TempoEsgotado => format!("{}:{} não respondeu", url.servidor, url.porta),
        e => format!("{}: {e}", url.servidor),
    })?;
    if url.seguro {
        Ok(Conexao::Segura(Box::new(tls::Segura::abrir(
            tcp,
            &url.servidor,
        )?)))
    } else {
        Ok(Conexao::Aberta(tcp))
    }
}

/// A resposta de um servidor, até o fim do cabeçalho.
pub struct Resposta {
    pub codigo: u32,
    pub frase: String,
    pub tamanho: Option<u64>,
    pub local: Option<String>,
    /// O começo do corpo, que veio junto com o cabeçalho.
    pub resto: Vec<u8>,
}

/// Faz um `GET` e lê o cabeçalho da resposta.
pub fn pedir(url: &Url, agente: &str) -> Result<(Conexao, Resposta), String> {
    let mut conexao = conectar(url)?;
    let pedido = format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: {agente}\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        url.caminho, url.servidor
    );
    conexao.escrever(pedido.as_bytes())?;
    let mut recebido = Vec::new();
    let mut espaco = [0u8; 2048];
    let fim = loop {
        if let Some(i) = recebido.windows(4).position(|j| j == b"\r\n\r\n") {
            break i;
        }
        if recebido.len() > MAIOR_CABECALHO {
            return Err("o cabeçalho da resposta é grande demais".into());
        }
        let n = conexao.ler(&mut espaco)?;
        if n == 0 {
            return Err("o servidor fechou a conexão sem responder".into());
        }
        recebido.extend_from_slice(&espaco[..n]);
    };
    let cabecalho = String::from_utf8_lossy(&recebido[..fim]).into_owned();
    let mut linhas = cabecalho.split("\r\n");
    let primeira = linhas.next().unwrap_or("");
    let mut partes = primeira.splitn(3, ' ');
    let versao = partes.next().unwrap_or("");
    let codigo: u32 = partes
        .next()
        .and_then(|c| c.parse().ok())
        .filter(|_| versao.starts_with("HTTP/"))
        .ok_or_else(|| "a resposta não é HTTP".to_string())?;
    let frase = partes.next().unwrap_or("").to_string();
    let mut tamanho = None;
    let mut local = None;
    for linha in linhas {
        let Some((nome, valor)) = linha.split_once(':') else {
            continue;
        };
        let valor = valor.trim();
        if nome.eq_ignore_ascii_case("content-length") {
            tamanho = valor.parse().ok();
        } else if nome.eq_ignore_ascii_case("location") {
            local = Some(valor.to_string());
        }
    }
    let resto = recebido[fim + 4..].to_vec();
    Ok((
        conexao,
        Resposta {
            codigo,
            frase,
            tamanho,
            local,
            resto,
        },
    ))
}

/// Faz o `GET` seguindo os redirecionamentos. `ao_redirecionar` recebe cada
/// endereço novo. Devolve o endereço final, a conexão e a resposta (que pode
/// não ser 200).
pub fn abrir(
    url: &Url,
    agente: &str,
    mut ao_redirecionar: impl FnMut(&Url),
) -> Result<(Url, Conexao, Resposta), String> {
    let mut url = url.clone();
    for _ in 0..=MAXIMO_REDIRECIONAMENTOS {
        let (conexao, resposta) = pedir(&url, agente)?;
        if !matches!(resposta.codigo, 301 | 302 | 303 | 307 | 308) {
            return Ok((url, conexao, resposta));
        }
        let local = resposta
            .local
            .ok_or("o servidor mandou ir para outro lugar sem dizer onde")?;
        let nova = url
            .juntar(&local)
            .map_err(|e| format!("o servidor mandou para {local}: {e}"))?;
        if url.seguro && !nova.seguro {
            return Err(format!(
                "o servidor mandou sair do HTTPS para {nova}; não vou"
            ));
        }
        url = nova;
        ao_redirecionar(&url);
    }
    Err("redirecionamentos demais".into())
}

/// Baixa o corpo inteiro para a memória (até `limite` bytes).
pub fn baixar(endereco: &str, agente: &str, limite: usize) -> Result<Vec<u8>, String> {
    let url = Url::ler(endereco)?;
    let (url, mut conexao, resposta) = abrir(&url, agente, |_| {})?;
    if resposta.codigo != 200 {
        return Err(format!(
            "{url}: o servidor respondeu {} {}",
            resposta.codigo, resposta.frase
        ));
    }
    let mut corpo = resposta.resto;
    let mut espaco = alloc::vec![0u8; 16 * 1024];
    loop {
        let n = conexao.ler(&mut espaco)?;
        if n == 0 {
            break;
        }
        if corpo.len() + n > limite {
            return Err(format!("{url}: a resposta passa de {} KiB", limite / 1024));
        }
        corpo.extend_from_slice(&espaco[..n]);
    }
    if let Some(t) = resposta.tamanho
        && t != corpo.len() as u64
    {
        return Err(format!(
            "{url}: a resposta veio cortada ({} de {t} bytes)",
            corpo.len()
        ));
    }
    Ok(corpo)
}
