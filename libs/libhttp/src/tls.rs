//! O TLS 1.3 do HTTPS, com a API "sem buffer" do `rustls` (a que funciona
//! sem `std`): o `rustls` diz o que precisa (mandar, receber, entregar
//! dados), e aqui isso vira leituras e escritas na conexão TCP.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;

use libupaon::arquivos::{self, Arquivo};
use rustls::client::UnbufferedClientConnection;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, UnbufferedStatus};
use rustls::{CertificateError, ClientConfig, RootCertStore};

/// Pasta com certificados raiz a mais (`.pem`).
const PASTA_CERTIFICADOS: &str = "/config/certificados";

fn sortear(destino: &mut [u8]) -> Result<(), getrandom::Error> {
    libupaon::usuario::aleatorio(destino);
    Ok(())
}
getrandom::register_custom_getrandom!(sortear);

/// A hora para conferir a validade dos certificados: o relógio do aparelho.
#[derive(Debug)]
struct Relogio;

impl rustls::time_provider::TimeProvider for Relogio {
    fn current_time(&self) -> Option<UnixTime> {
        libupaon::relogio().map(|s| UnixTime::since_unix_epoch(Duration::from_secs(s)))
    }
}

/// Decodifica base64 (o de dentro de um `.pem`), ignorando espaços.
fn base64(texto: &str) -> Option<Vec<u8>> {
    let valor = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut saida = Vec::new();
    let mut acumulado = 0u32;
    let mut bits = 0;
    for c in texto.bytes() {
        if c.is_ascii_whitespace() || c == b'=' {
            continue;
        }
        acumulado = acumulado << 6 | valor(c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            saida.push((acumulado >> bits) as u8);
        }
    }
    Some(saida)
}

/// Os certificados de um `.pem`.
fn ler_pem(texto: &str) -> Vec<Vec<u8>> {
    let mut certificados = Vec::new();
    let mut resto = texto;
    while let Some(i) = resto.find("-----BEGIN CERTIFICATE-----") {
        resto = &resto[i + 27..];
        let Some(fim) = resto.find("-----END CERTIFICATE-----") else {
            break;
        };
        if let Some(der) = base64(&resto[..fim]) {
            certificados.push(der);
        }
        resto = &resto[fim..];
    }
    certificados
}

fn configuracao() -> Result<Arc<ClientConfig>, String> {
    let mut raizes = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    for entrada in arquivos::listar(PASTA_CERTIFICADOS).unwrap_or_default() {
        if !entrada.nome.ends_with(".pem") {
            continue;
        }
        let caminho = format!("{PASTA_CERTIFICADOS}/{}", entrada.nome);
        if let Ok(bytes) = arquivos::ler_arquivo(&caminho) {
            for der in ler_pem(&String::from_utf8_lossy(&bytes)) {
                let _ = raizes.add(CertificateDer::from(der));
            }
        }
    }
    let config = ClientConfig::builder_with_details(
        Arc::new(rustls_rustcrypto::provider()),
        Arc::new(Relogio),
    )
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|e| format!("TLS: {e}"))?
    .with_root_certificates(raizes)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Um erro do TLS em palavras.
fn explicar(erro: rustls::Error, servidor: &str) -> String {
    match erro {
        rustls::Error::InvalidCertificate(c) => match c {
            CertificateError::Expired | CertificateError::ExpiredContext { .. } => format!(
                "o certificado de {servidor} venceu (ou a data do aparelho está errada: veja o comando data)"
            ),
            CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => format!(
                "o certificado de {servidor} ainda não vale (ou a data do aparelho está errada: veja o comando data)"
            ),
            CertificateError::UnknownIssuer => {
                format!("o certificado de {servidor} não é de uma autoridade confiável")
            }
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
                format!("o certificado não é de {servidor}")
            }
            outro => format!(
                "certificado de {servidor} recusado: {}",
                rustls::Error::InvalidCertificate(outro)
            ),
        },
        rustls::Error::FailedToGetCurrentTime => {
            "o aparelho não tem relógio, e sem a data não dá para conferir o certificado".into()
        }
        outro => format!("TLS com {servidor}: {outro}"),
    }
}

enum Proximo {
    /// O `rustls` precisa de mais bytes do servidor.
    Receber,
    /// O aperto de mão terminou e não há nada mais a fazer agora.
    Pronto,
    Fechado,
}

pub struct Segura {
    conexao: UnbufferedClientConnection,
    tcp: Arquivo,
    servidor: String,
    entrada: Vec<u8>,
    usado: usize,
    saida: Vec<u8>,
    texto: VecDeque<u8>,
    fechado: bool,
}

impl Segura {
    /// Abre o TLS sobre a conexão TCP e faz o aperto de mão (confere o
    /// certificado de `servidor`).
    pub fn abrir(tcp: Arquivo, servidor: &str) -> Result<Segura, String> {
        let nome = ServerName::try_from(servidor.to_string())
            .map_err(|_| format!("nome de servidor inválido: {servidor}"))?;
        let conexao = UnbufferedClientConnection::new(configuracao()?, nome)
            .map_err(|e| explicar(e, servidor))?;
        let mut s = Segura {
            conexao,
            tcp,
            servidor: servidor.into(),
            entrada: alloc::vec![0; 16 * 1024 + 512],
            usado: 0,
            saida: alloc::vec![0; 16 * 1024 + 512],
            texto: VecDeque::new(),
            fechado: false,
        };
        loop {
            match s.passo(&mut None)? {
                Proximo::Receber => s.receber()?,
                Proximo::Pronto => return Ok(s),
                Proximo::Fechado => {
                    return Err(format!(
                        "{servidor} fechou a conexão no aperto de mão do TLS"
                    ));
                }
            }
        }
    }

    fn receber(&mut self) -> Result<(), String> {
        if self.usado == self.entrada.len() {
            self.entrada.resize(self.entrada.len() * 2, 0);
        }
        let n = self
            .tcp
            .ler(&mut self.entrada[self.usado..])
            .map_err(|e| format!("a conexão caiu: {e}"))?;
        if n == 0 {
            self.fechado = true;
        }
        self.usado += n;
        Ok(())
    }

    fn mandar(&mut self, ate: usize) -> Result<(), String> {
        self.tcp
            .escrever(&self.saida[..ate])
            .map_err(|e| format!("a conexão caiu: {e}"))
    }

    /// Faz o `rustls` andar até precisar de algo de fora. Com `enviar`,
    /// cifra e manda os dados assim que der.
    fn passo(&mut self, enviar: &mut Option<&[u8]>) -> Result<Proximo, String> {
        loop {
            let mut saida_usada = 0;
            let mut transmitir = false;
            let UnbufferedStatus { discard, state } = self
                .conexao
                .process_tls_records(&mut self.entrada[..self.usado]);
            let estado = state.map_err(|e| explicar(e, &self.servidor))?;
            let proximo = match estado {
                ConnectionState::ReadTraffic(mut leitura) => {
                    while let Some(registro) = leitura.next_record() {
                        let registro = registro.map_err(|e| explicar(e, &self.servidor))?;
                        self.texto.extend(registro.payload);
                    }
                    None
                }
                ConnectionState::EncodeTlsData(mut codificar) => {
                    loop {
                        match codificar.encode(&mut self.saida[saida_usada..]) {
                            Ok(n) => {
                                saida_usada += n;
                                break;
                            }
                            Err(EncodeError::InsufficientSize(falta)) => {
                                let novo = saida_usada + falta.required_size;
                                self.saida.resize(novo.max(self.saida.len() * 2), 0);
                            }
                            Err(e) => return Err(format!("TLS: {e:?}")),
                        }
                    }
                    transmitir = true;
                    None
                }
                ConnectionState::TransmitTlsData(t) => {
                    t.done();
                    None
                }
                ConnectionState::BlockedHandshake => Some(Proximo::Receber),
                ConnectionState::WriteTraffic(mut escrita) => {
                    if let Some(dados) = enviar.take() {
                        for pedaco in dados.chunks(8 * 1024) {
                            let n = loop {
                                match escrita.encrypt(pedaco, &mut self.saida) {
                                    Ok(n) => break n,
                                    Err(EncryptError::InsufficientSize(falta)) => {
                                        self.saida.resize(falta.required_size, 0);
                                    }
                                    Err(e) => return Err(format!("TLS: {e:?}")),
                                }
                            };
                            self.tcp
                                .escrever(&self.saida[..n])
                                .map_err(|e| format!("a conexão caiu: {e}"))?;
                        }
                    }
                    Some(Proximo::Pronto)
                }
                ConnectionState::PeerClosed | ConnectionState::Closed => Some(Proximo::Fechado),
                _ => return Err("TLS: estado inesperado".into()),
            };
            if discard != 0 {
                self.entrada.copy_within(discard..self.usado, 0);
                self.usado -= discard;
            }
            if transmitir {
                // Os registros codificados vão juntos, antes do próximo
                // passo (o `rustls` pede a transmissão em seguida).
                self.mandar(saida_usada)?;
            }
            if let Some(p) = proximo {
                return Ok(p);
            }
        }
    }

    /// Lê dados já decifrados. `Ok(0)` é o fim.
    pub fn ler(&mut self, espaco: &mut [u8]) -> Result<usize, String> {
        loop {
            if !self.texto.is_empty() {
                let n = espaco.len().min(self.texto.len());
                for (i, b) in self.texto.drain(..n).enumerate() {
                    espaco[i] = b;
                }
                return Ok(n);
            }
            if self.fechado {
                return Ok(0);
            }
            match self.passo(&mut None)? {
                Proximo::Receber | Proximo::Pronto => {
                    if self.texto.is_empty() {
                        self.receber()?;
                    }
                }
                Proximo::Fechado => self.fechado = true,
            }
        }
    }

    pub fn escrever(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut enviar = Some(bytes);
        while enviar.is_some() {
            match self.passo(&mut enviar)? {
                Proximo::Receber => self.receber()?,
                Proximo::Pronto => {}
                Proximo::Fechado => return Err(format!("{} fechou a conexão", self.servidor)),
            }
            if self.fechado && enviar.is_some() {
                return Err(format!("{} fechou a conexão", self.servidor));
            }
        }
        Ok(())
    }
}
