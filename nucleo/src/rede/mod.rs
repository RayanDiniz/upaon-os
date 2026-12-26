//! A rede do Upaon (Etapa 6): IPv4, ARP, ICMP, TCP, DHCP e DNS.
//!
//! A pilha TCP/IP é o `smoltcp`, feito para sistemas sem sistema
//! operacional por baixo. O Upaon dá a ele a placa (pela camada
//! `hal::rede`) e o relógio, e cuida do resto:
//!
//! - uma interface só, `rede0`, com endereço pelo DHCP ou fixo;
//! - as conexões TCP viram descritores (`arquivos::Aberto::Tcp`), então
//!   `ler`, `escrever` e `fechar` funcionam como num arquivo;
//! - `ping` e `resolver` (DNS) são chamadas de sistema;
//! - `/info/rede` e `/info/conexoes` mostram o estado.
//!
//! Ainda sem interrupções da placa: a cada tique do relógio (100 por
//! segundo), `sondar` entrega ao `smoltcp` o que chegou, manda o que
//! ficou para mandar e acorda os processos que esperam a rede. As chamadas
//! também sondam logo depois de mexer numa conexão, para o pacote sair na
//! hora.
//!
//! Quem espera a rede (`Evento::Rede`) é acordado quando algo muda e, por
//! garantia, a cada 50 ms, para conferir os prazos.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicU64, Ordering};

use smoltcp::iface::{Config, Interface, PollResult, SocketHandle, SocketSet};
use smoltcp::phy::{self, Device, DeviceCapabilities, Medium};
use smoltcp::socket::{dhcpv4, dns, icmp, tcp};
use smoltcp::time::{Duration, Instant};
use smoltcp::wire::{
    DnsQueryType, EthernetAddress, HardwareAddress, Icmpv4Packet, Icmpv4Repr, IpAddress, IpCidr,
    IpEndpoint, Ipv4Address, Ipv4Cidr,
};
use upaon_abi::erro;

use crate::hal::rede::{MAIOR_QUADRO, Placa};
use crate::proc::{self, Evento};
use crate::tempo;
use crate::trava::Trava;

pub use smoltcp::wire::{Ipv4Address as Ipv4, Ipv4Cidr as Cidr};

/// O nome da única interface, por enquanto.
pub const INTERFACE: &str = "rede0";

/// Tamanho dos espaços de cada conexão TCP, para receber e para mandar.
const ESPACO_TCP: usize = 16 * 1024;
/// O identificador dos pings que o Upaon manda.
const IDENTIFICADOR_PING: u16 = 0x5550;
/// Quantos sockets em escuta cada porta tem: dá para chegarem duas
/// conexões antes de o programa aceitar a primeira.
const FILA_ESCUTA: usize = 2;
/// Quanto tempo uma conexão fechada pode levar para terminar a conversa.
const PRAZO_FECHAR_MS: u64 = 30_000;

/// Como a interface pega o endereço.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    Desligada,
    Dhcp,
    Fixo,
}

impl Modo {
    fn nome(self) -> &'static str {
        match self {
            Modo::Desligada => "desligada",
            Modo::Dhcp => "dhcp",
            Modo::Fixo => "fixo",
        }
    }
}

/// O que `configurar` recebe.
pub enum Pedido {
    Desligar,
    Dhcp,
    Fixo {
        endereco: Ipv4Cidr,
        rota: Option<Ipv4Address>,
        dns: Option<Ipv4Address>,
    },
}

/// A placa vista pelo `smoltcp`, com a contagem de quadros.
struct Adaptador {
    placa: Box<dyn Placa>,
    recebidos: u64,
    enviados: u64,
}

struct Recebido {
    quadro: [u8; MAIOR_QUADRO],
    tamanho: usize,
}

struct Envio<'a>(&'a mut Adaptador);

impl phy::RxToken for Recebido {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.quadro[..self.tamanho])
    }
}

impl phy::TxToken for Envio<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, tamanho: usize, f: F) -> R {
        let mut quadro = [0u8; MAIOR_QUADRO];
        let tamanho = tamanho.min(MAIOR_QUADRO);
        let resposta = f(&mut quadro[..tamanho]);
        if self.0.placa.enviar(&quadro[..tamanho]) {
            self.0.enviados += 1;
        }
        resposta
    }
}

impl Device for Adaptador {
    type RxToken<'a> = Recebido;
    type TxToken<'a> = Envio<'a>;

    fn receive(&mut self, _agora: Instant) -> Option<(Recebido, Envio<'_>)> {
        if !self.placa.pode_enviar() {
            return None;
        }
        let mut quadro = [0u8; MAIOR_QUADRO];
        let tamanho = self.placa.receber(&mut quadro)?;
        self.recebidos += 1;
        Some((Recebido { quadro, tamanho }, Envio(self)))
    }

    fn transmit(&mut self, _agora: Instant) -> Option<Envio<'_>> {
        if self.placa.pode_enviar() {
            Some(Envio(self))
        } else {
            None
        }
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capacidades = DeviceCapabilities::default();
        capacidades.medium = Medium::Ethernet;
        capacidades.max_transmission_unit = MAIOR_QUADRO;
        capacidades
    }
}

/// Uma consulta de DNS em andamento.
struct Consulta {
    id: u64,
    pedido: dns::QueryHandle,
    prazo: u64,
}

struct Rede {
    iface: Interface,
    adaptador: Adaptador,
    sockets: SocketSet<'static>,
    mac: [u8; 6],
    modo: Modo,
    dhcp: Option<SocketHandle>,
    rota: Option<Ipv4Address>,
    servidor_dns: Option<Ipv4Address>,
    dns: SocketHandle,
    consultas: Vec<Consulta>,
    icmp: SocketHandle,
    /// As últimas respostas de ping: número e tique em que chegou.
    respostas_ping: VecDeque<(u16, Ipv4Address, u64)>,
    /// Conexões que o programa fechou e que ainda terminam a conversa.
    fechando: Vec<(SocketHandle, u64)>,
    proxima_porta: u16,
}

static REDE: Trava<Option<Box<Rede>>> = Trava::new(None);
static PROXIMA_CONSULTA: AtomicU64 = AtomicU64::new(1);
static PROXIMO_PING: AtomicU64 = AtomicU64::new(1);

fn agora() -> Instant {
    Instant::from_millis((tempo::tiques() * 1000 / tempo::TIQUES_POR_SEGUNDO) as i64)
}

fn ms_agora() -> u64 {
    tempo::tiques() * 1000 / tempo::TIQUES_POR_SEGUNDO
}

/// Diz se já há uma placa de rede ligada.
pub fn tem_placa() -> bool {
    REDE.pegar().is_some()
}

/// Liga a pilha de rede na placa. A interface começa sem endereço: quem
/// configura é o `farol`, pelo `/config/rede.toml`.
pub fn iniciar(placa: Box<dyn Placa>, tipo: &str) {
    let mac = placa.mac();
    let mut adaptador = Adaptador {
        placa,
        recebidos: 0,
        enviados: 0,
    };
    let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    // Semente dos números de sequência do TCP e das portas do DHCP: o MAC
    // e o relógio bastam para duas máquinas não começarem iguais.
    config.random_seed = u64::from_le_bytes([mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], 0, 0])
        ^ tempo::tiques().wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let iface = Interface::new(config, &mut adaptador, agora());
    let mut sockets = SocketSet::new(Vec::new());
    let dns = sockets.add(dns::Socket::new(&[], vec![None, None, None, None]));
    let mut ping = icmp::Socket::new(
        icmp::PacketBuffer::new(vec![icmp::PacketMetadata::EMPTY; 8], vec![0; 1024]),
        icmp::PacketBuffer::new(vec![icmp::PacketMetadata::EMPTY; 8], vec![0; 1024]),
    );
    let _ = ping.bind(icmp::Endpoint::Ident(IDENTIFICADOR_PING));
    let icmp = sockets.add(ping);
    crate::logln!("Rede {INTERFACE}: {tipo}, MAC {}", texto_mac(&mac));
    *REDE.pegar() = Some(Box::new(Rede {
        iface,
        adaptador,
        sockets,
        mac,
        modo: Modo::Desligada,
        dhcp: None,
        rota: None,
        servidor_dns: None,
        dns,
        consultas: Vec::new(),
        icmp,
        respostas_ping: VecDeque::new(),
        fechando: Vec::new(),
        proxima_porta: 49152 + (tempo::tiques() % 1000) as u16,
    }));
}

fn texto_mac(mac: &[u8; 6]) -> String {
    let mut texto = String::new();
    for (i, byte) in mac.iter().enumerate() {
        let _ = write!(texto, "{}{byte:02x}", if i > 0 { ":" } else { "" });
    }
    texto
}

/// Faz `f` com a rede, ou dá `SEM_REDE` se não há placa.
fn com_rede<R>(f: impl FnOnce(&mut Rede) -> Result<R, isize>) -> Result<R, isize> {
    let mut guarda = REDE.pegar();
    let rede = guarda.as_mut().ok_or(erro::SEM_REDE)?;
    f(rede)
}

/// Chamada a cada tique do relógio.
pub fn sondar() {
    let mudou = {
        let mut guarda = REDE.pegar();
        let Some(rede) = guarda.as_mut() else {
            return;
        };
        rede.sondar()
    };
    if mudou || tempo::tiques().is_multiple_of(5) {
        proc::acordar(Evento::Rede);
    }
}

impl Rede {
    /// Roda a pilha uma vez. Diz se algo mudou para quem espera.
    fn sondar(&mut self) -> bool {
        let mut mudou = self
            .iface
            .poll(agora(), &mut self.adaptador, &mut self.sockets)
            == PollResult::SocketStateChanged;
        mudou |= self.cuidar_do_dhcp();
        mudou |= self.colher_pings();
        let ms = ms_agora();
        // Consultas de DNS de processos que não esperaram até o fim.
        let mut i = 0;
        while i < self.consultas.len() {
            if ms > self.consultas[i].prazo + 2000 {
                let consulta = self.consultas.swap_remove(i);
                self.sockets
                    .get_mut::<dns::Socket>(self.dns)
                    .cancel_query(consulta.pedido);
            } else {
                i += 1;
            }
        }
        // Conexões fechadas que já terminaram a conversa.
        let sockets = &mut self.sockets;
        self.fechando.retain(|&(handle, prazo)| {
            let socket = sockets.get_mut::<tcp::Socket>(handle);
            if socket.state() == tcp::State::Closed {
                sockets.remove(handle);
                false
            } else {
                if ms > prazo {
                    socket.abort();
                }
                true
            }
        });
        mudou
    }

    fn cuidar_do_dhcp(&mut self) -> bool {
        let Some(handle) = self.dhcp else {
            return false;
        };
        let evento = match self.sockets.get_mut::<dhcpv4::Socket>(handle).poll() {
            None => return false,
            Some(dhcpv4::Event::Configured(config)) => Some((
                config.address,
                config.router,
                config.dns_servers.first().copied(),
            )),
            Some(dhcpv4::Event::Deconfigured) => None,
        };
        match evento {
            Some((endereco, rota, dns)) => {
                self.aplicar(Some(endereco), rota, dns);
                crate::console::registrar_fmt(format_args!(
                    "Rede {INTERFACE}: endereço {endereco} pelo DHCP{}{}\n",
                    rota.map(|r| format!(", rota {r}")).unwrap_or_default(),
                    dns.map(|d| format!(", DNS {d}")).unwrap_or_default(),
                ));
            }
            None => {
                self.aplicar(None, None, None);
                crate::console::registrar_fmt(format_args!(
                    "Rede {INTERFACE}: o DHCP perdeu o endereço\n"
                ));
            }
        }
        true
    }

    fn aplicar(
        &mut self,
        endereco: Option<Ipv4Cidr>,
        rota: Option<Ipv4Address>,
        dns: Option<Ipv4Address>,
    ) {
        self.iface.update_ip_addrs(|enderecos| {
            enderecos.clear();
            if let Some(endereco) = endereco {
                let _ = enderecos.push(IpCidr::Ipv4(endereco));
            }
        });
        self.iface.routes_mut().remove_default_ipv4_route();
        if let Some(rota) = rota {
            let _ = self.iface.routes_mut().add_default_ipv4_route(rota);
        }
        self.rota = rota;
        self.servidor_dns = dns;
        let servidores: Vec<IpAddress> = dns.map(IpAddress::Ipv4).into_iter().collect();
        self.sockets
            .get_mut::<dns::Socket>(self.dns)
            .update_servers(&servidores);
    }

    fn colher_pings(&mut self) -> bool {
        let mut mudou = false;
        let socket = self.sockets.get_mut::<icmp::Socket>(self.icmp);
        while let Ok((dados, origem)) = socket.recv() {
            let Ok(pacote) = Icmpv4Packet::new_checked(dados) else {
                continue;
            };
            let Ok(Icmpv4Repr::EchoReply { ident, seq_no, .. }) =
                Icmpv4Repr::parse(&pacote, &Default::default())
            else {
                continue;
            };
            let IpAddress::Ipv4(origem) = origem;
            if ident == IDENTIFICADOR_PING {
                if self.respostas_ping.len() >= 32 {
                    self.respostas_ping.pop_front();
                }
                self.respostas_ping
                    .push_back((seq_no, origem, tempo::tiques()));
                mudou = true;
            }
        }
        mudou
    }

    fn endereco(&self) -> Option<Ipv4Cidr> {
        self.iface
            .ip_addrs()
            .iter()
            .map(|IpCidr::Ipv4(e)| *e)
            .next()
    }

    fn porta_livre(&mut self) -> u16 {
        let porta = self.proxima_porta;
        self.proxima_porta = if porta >= 65000 { 49152 } else { porta + 1 };
        porta
    }

    fn socket_tcp() -> tcp::Socket<'static> {
        let mut socket = tcp::Socket::new(
            tcp::SocketBuffer::new(vec![0; ESPACO_TCP]),
            tcp::SocketBuffer::new(vec![0; ESPACO_TCP]),
        );
        // Sem resposta por 60 segundos, a conexão cai.
        socket.set_timeout(Some(Duration::from_secs(60)));
        socket
    }
}

/// Muda como a interface pega o endereço.
pub fn configurar(pedido: Pedido) -> Result<(), isize> {
    com_rede(|rede| {
        if let Some(handle) = rede.dhcp.take() {
            rede.sockets.remove(handle);
        }
        match pedido {
            Pedido::Desligar => {
                rede.aplicar(None, None, None);
                rede.modo = Modo::Desligada;
            }
            Pedido::Dhcp => {
                rede.aplicar(None, None, None);
                rede.dhcp = Some(rede.sockets.add(dhcpv4::Socket::new()));
                rede.modo = Modo::Dhcp;
            }
            Pedido::Fixo {
                endereco,
                rota,
                dns,
            } => {
                rede.aplicar(Some(endereco), rota, dns);
                rede.modo = Modo::Fixo;
            }
        }
        rede.sondar();
        crate::console::registrar_fmt(format_args!(
            "Rede {INTERFACE}: modo {}\n",
            rede.modo.nome()
        ));
        Ok(())
    })
}

/// O texto de `/info/rede`: uma linha por interface, com `chave=valor`.
pub fn info() -> String {
    let guarda = REDE.pegar();
    let Some(rede) = guarda.as_ref() else {
        return String::new();
    };
    let traco = || String::from("-");
    format!(
        "{INTERFACE} mac={} modo={} ip={} rota={} dns={} recebidos={} enviados={}\n",
        texto_mac(&rede.mac),
        rede.modo.nome(),
        rede.endereco()
            .map(|e| format!("{e}"))
            .unwrap_or_else(traco),
        rede.rota.map(|r| format!("{r}")).unwrap_or_else(traco),
        rede.servidor_dns
            .map(|d| format!("{d}"))
            .unwrap_or_else(traco),
        rede.adaptador.recebidos,
        rede.adaptador.enviados,
    )
}

fn nome_estado(estado: tcp::State) -> &'static str {
    match estado {
        tcp::State::Closed => "fechada",
        tcp::State::Listen => "escutando",
        tcp::State::SynSent => "conectando",
        tcp::State::SynReceived => "aceitando",
        tcp::State::Established => "estabelecida",
        tcp::State::FinWait1 | tcp::State::FinWait2 | tcp::State::Closing => "fechando",
        tcp::State::CloseWait => "fechada-do-outro-lado",
        tcp::State::LastAck => "fechando",
        tcp::State::TimeWait => "terminando",
    }
}

/// O texto de `/info/conexoes`: `tcp local remoto estado`, uma por linha.
pub fn conexoes() -> String {
    let guarda = REDE.pegar();
    let Some(rede) = guarda.as_ref() else {
        return String::new();
    };
    let mut texto = String::new();
    let mut escutando: Vec<u16> = Vec::new();
    for (_, socket) in rede.sockets.iter() {
        let smoltcp::socket::Socket::Tcp(socket) = socket else {
            continue;
        };
        let estado = socket.state();
        if estado == tcp::State::Closed {
            continue;
        }
        if estado == tcp::State::Listen {
            // Cada porta tem mais de um socket em escuta: mostra uma vez.
            let porta = socket.listen_endpoint().port;
            if !escutando.contains(&porta) {
                escutando.push(porta);
                let _ = writeln!(texto, "tcp *:{porta} - escutando");
            }
            continue;
        }
        let ponta = |p: Option<IpEndpoint>| p.map(|p| format!("{p}")).unwrap_or_else(|| "-".into());
        let _ = writeln!(
            texto,
            "tcp {} {} {}",
            ponta(socket.local_endpoint()),
            ponta(socket.remote_endpoint()),
            nome_estado(estado)
        );
    }
    texto
}

// ---- TCP ----

/// Uma conexão TCP aberta por um programa. Fechar o descritor fecha a
/// conexão.
pub struct Conexao(SocketHandle);

/// Uma porta em escuta. Fechar o descritor para de escutar.
pub struct Escuta {
    porta: u16,
    sockets: [SocketHandle; FILA_ESCUTA],
}

/// O resultado de tentar sem esperar.
pub enum Tentativa<T> {
    Feito(T),
    Esperar,
    Erro(isize),
}

/// Começa uma conexão com `ip:porta`. A conexão ainda não está pronta:
/// confira com `conectada`.
pub fn conectar(ip: Ipv4Address, porta: u16) -> Result<Conexao, isize> {
    com_rede(|rede| {
        if rede.endereco().is_none() {
            return Err(erro::SEM_REDE);
        }
        if porta == 0 || ip.is_unspecified() || ip.is_broadcast() || ip.is_multicast() {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        let mut socket = Rede::socket_tcp();
        let local = rede.porta_livre();
        socket
            .connect(rede.iface.context(), (IpAddress::Ipv4(ip), porta), local)
            .map_err(|_| erro::ARGUMENTO_INVALIDO)?;
        let handle = rede.sockets.add(socket);
        rede.sondar();
        Ok(Conexao(handle))
    })
}

impl Conexao {
    /// Diz se a conexão já está pronta (`Feito`), se ainda falta
    /// (`Esperar`) ou se o outro lado recusou (`Erro`).
    pub fn conectada(&self) -> Tentativa<()> {
        match com_rede(|rede| Ok(rede.sockets.get::<tcp::Socket>(self.0).state())) {
            Ok(tcp::State::SynSent | tcp::State::SynReceived) => Tentativa::Esperar,
            Ok(tcp::State::Closed) => Tentativa::Erro(erro::RECUSADO),
            Ok(_) => Tentativa::Feito(()),
            Err(e) => Tentativa::Erro(e),
        }
    }

    pub fn ler(&self, espaco: &mut [u8]) -> Tentativa<usize> {
        let resposta = com_rede(|rede| {
            let socket = rede.sockets.get_mut::<tcp::Socket>(self.0);
            let resposta = if socket.can_recv() {
                match socket.recv_slice(espaco) {
                    Ok(n) => Tentativa::Feito(n),
                    Err(_) => Tentativa::Feito(0),
                }
            } else if !socket.may_recv() {
                // O outro lado fechou: fim.
                Tentativa::Feito(0)
            } else {
                Tentativa::Esperar
            };
            if let Tentativa::Feito(n) = resposta
                && n > 0
            {
                // Avisa logo que abriu espaço para receber mais.
                rede.sondar();
            }
            Ok(resposta)
        });
        resposta.unwrap_or_else(Tentativa::Erro)
    }

    pub fn escrever(&self, bytes: &[u8]) -> Tentativa<usize> {
        let resposta = com_rede(|rede| {
            let socket = rede.sockets.get_mut::<tcp::Socket>(self.0);
            let resposta = if !socket.may_send() {
                Tentativa::Erro(erro::CANAL_FECHADO)
            } else if socket.can_send() {
                match socket.send_slice(bytes) {
                    Ok(0) => Tentativa::Esperar,
                    Ok(n) => Tentativa::Feito(n),
                    Err(_) => Tentativa::Erro(erro::CANAL_FECHADO),
                }
            } else {
                Tentativa::Esperar
            };
            if let Tentativa::Feito(_) = resposta {
                rede.sondar();
            }
            Ok(resposta)
        });
        resposta.unwrap_or_else(Tentativa::Erro)
    }
}

impl Drop for Conexao {
    fn drop(&mut self) {
        let _ = com_rede(|rede| {
            rede.sockets.get_mut::<tcp::Socket>(self.0).close();
            rede.fechando.push((self.0, ms_agora() + PRAZO_FECHAR_MS));
            rede.sondar();
            Ok(())
        });
    }
}

/// Começa a escutar a `porta`.
pub fn escutar(porta: u16) -> Result<Escuta, isize> {
    com_rede(|rede| {
        if porta == 0 {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        for (_, socket) in rede.sockets.iter() {
            if let smoltcp::socket::Socket::Tcp(socket) = socket
                && socket.state() == tcp::State::Listen
                && socket.listen_endpoint().port == porta
            {
                return Err(erro::JA_EXISTE);
            }
        }
        let mut handles = [None; FILA_ESCUTA];
        for handle in handles.iter_mut() {
            let mut socket = Rede::socket_tcp();
            socket.listen(porta).map_err(|_| erro::ARGUMENTO_INVALIDO)?;
            *handle = Some(rede.sockets.add(socket));
        }
        Ok(Escuta {
            porta,
            sockets: handles.map(|h| h.expect("criado acima")),
        })
    })
}

impl Escuta {
    /// Pega uma conexão que chegou, se houver, com o endereço de quem
    /// conectou. No lugar dela, outro socket passa a escutar a porta.
    pub fn aceitar(&mut self) -> Tentativa<(Conexao, Ipv4Address, u16)> {
        let resposta = com_rede(|rede| {
            for vaga in self.sockets.iter_mut() {
                let socket = rede.sockets.get_mut::<tcp::Socket>(*vaga);
                match socket.state() {
                    tcp::State::Listen | tcp::State::SynReceived => continue,
                    tcp::State::Closed => {
                        // A conexão caiu antes de ser aceita: escuta de novo.
                        let _ = socket.listen(self.porta);
                        continue;
                    }
                    _ => {}
                }
                let remoto = socket.remote_endpoint();
                let mut novo = Rede::socket_tcp();
                novo.listen(self.porta)
                    .map_err(|_| erro::ARGUMENTO_INVALIDO)?;
                let aceito = core::mem::replace(vaga, rede.sockets.add(novo));
                let (ip, porta) = match remoto {
                    Some(IpEndpoint {
                        addr: IpAddress::Ipv4(ip),
                        port,
                    }) => (ip, port),
                    None => (Ipv4Address::UNSPECIFIED, 0),
                };
                return Ok(Tentativa::Feito((Conexao(aceito), ip, porta)));
            }
            Ok(Tentativa::Esperar)
        });
        resposta.unwrap_or_else(Tentativa::Erro)
    }
}

impl Drop for Escuta {
    fn drop(&mut self) {
        let _ = com_rede(|rede| {
            for handle in self.sockets {
                rede.sockets.get_mut::<tcp::Socket>(handle).abort();
                rede.fechando.push((handle, ms_agora() + PRAZO_FECHAR_MS));
            }
            rede.sondar();
            Ok(())
        });
    }
}

// ---- ping ----

/// Manda um ping (eco ICMP) para `ip` e devolve o número dele e o tique em
/// que saiu.
pub fn enviar_ping(ip: Ipv4Address) -> Result<(u16, u64), isize> {
    com_rede(|rede| {
        if rede.endereco().is_none() {
            return Err(erro::SEM_REDE);
        }
        let numero = PROXIMO_PING.fetch_add(1, Ordering::Relaxed) as u16;
        let dados = *b"Upaon ping 0123456789abcdef";
        let pedido = Icmpv4Repr::EchoRequest {
            ident: IDENTIFICADOR_PING,
            seq_no: numero,
            data: &dados,
        };
        let socket = rede.sockets.get_mut::<icmp::Socket>(rede.icmp);
        let espaco = socket
            .send(pedido.buffer_len(), IpAddress::Ipv4(ip))
            .map_err(|_| erro::SEM_MEMORIA)?;
        pedido.emit(
            &mut Icmpv4Packet::new_unchecked(espaco),
            &Default::default(),
        );
        let saida = tempo::tiques();
        rede.sondar();
        Ok((numero, saida))
    })
}

/// O tique em que chegou a resposta do ping `numero` vinda de `ip`, se já
/// chegou.
pub fn resposta_ping(numero: u16, ip: Ipv4Address) -> Result<Option<u64>, isize> {
    com_rede(|rede| {
        rede.sondar();
        Ok(rede
            .respostas_ping
            .iter()
            .find(|(n, origem, _)| *n == numero && *origem == ip)
            .map(|(_, _, tique)| *tique))
    })
}

// ---- DNS ----

/// Começa a procurar o endereço IPv4 de `nome`. Devolve o número da
/// consulta, para `resultado_dns`.
pub fn consultar_dns(nome: &str, prazo_ms: u64) -> Result<u64, isize> {
    com_rede(|rede| {
        if rede.servidor_dns.is_none() || rede.endereco().is_none() {
            return Err(erro::SEM_REDE);
        }
        let socket = rede.sockets.get_mut::<dns::Socket>(rede.dns);
        let pedido = socket
            .start_query(rede.iface.context(), nome, DnsQueryType::A)
            .map_err(|e| match e {
                dns::StartQueryError::NoFreeSlot => erro::SEM_MEMORIA,
                _ => erro::ARGUMENTO_INVALIDO,
            })?;
        let id = PROXIMA_CONSULTA.fetch_add(1, Ordering::Relaxed);
        rede.consultas.push(Consulta {
            id,
            pedido,
            prazo: ms_agora() + prazo_ms,
        });
        rede.sondar();
        Ok(id)
    })
}

/// O resultado da consulta `id`: o endereço, `Esperar` se ainda não veio,
/// `NAO_ENCONTRADO` se o nome não existe e `TEMPO_ESGOTADO` se passou do
/// prazo.
pub fn resultado_dns(id: u64) -> Tentativa<Ipv4Address> {
    let resposta = com_rede(|rede| {
        let Some(i) = rede.consultas.iter().position(|c| c.id == id) else {
            return Ok(Tentativa::Erro(erro::TEMPO_ESGOTADO));
        };
        let socket = rede.sockets.get_mut::<dns::Socket>(rede.dns);
        let pedido = rede.consultas[i].pedido;
        match socket.get_query_result(pedido) {
            Ok(enderecos) => {
                rede.consultas.swap_remove(i);
                Ok(
                    match enderecos.iter().map(|IpAddress::Ipv4(ip)| *ip).next() {
                        Some(ip) => Tentativa::Feito(ip),
                        None => Tentativa::Erro(erro::NAO_ENCONTRADO),
                    },
                )
            }
            Err(dns::GetQueryResultError::Pending) => {
                if ms_agora() > rede.consultas[i].prazo {
                    socket.cancel_query(pedido);
                    rede.consultas.swap_remove(i);
                    Ok(Tentativa::Erro(erro::TEMPO_ESGOTADO))
                } else {
                    Ok(Tentativa::Esperar)
                }
            }
            Err(dns::GetQueryResultError::Failed) => {
                rede.consultas.swap_remove(i);
                Ok(Tentativa::Erro(erro::NAO_ENCONTRADO))
            }
        }
    });
    resposta.unwrap_or_else(Tentativa::Erro)
}
