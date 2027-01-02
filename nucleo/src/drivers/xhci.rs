//! Controlador USB xHCI (Etapa 11): o USB de todo PC de hoje, do QEMU
//! (`qemu-xhci`) e do VirtualBox (controlador USB 3.0).
//!
//! O xHCI conversa por anéis na memória, feitos de blocos de 16 bytes
//! (TRB): um anel de comandos para o controlador, um anel de eventos onde
//! ele responde e um anel para cada ponto de transferência (endpoint) de
//! cada dispositivo. Cada TRB tem o bit de ciclo, que troca a cada volta no
//! anel: é por ele que cada lado sabe o que é novo.
//!
//! Ao ligar, o Upaon pede o controlador ao firmware, reinicia o controlador,
//! monta os anéis e, para cada porta com algo ligado: reinicia a porta,
//! pede um lugar (slot) para o dispositivo, dá um endereço, lê os
//! descritores e procura uma interface HID. Teclado e mouse usam o
//! protocolo de boot (relatórios de formato fixo); telas de toque e tablets
//! usam o próprio formato, lido do descritor de relatório (`hid.rs`). O
//! ponto de interrupção de entrada fica com relatórios pedidos, e a cada
//! tique do relógio o Upaon olha o anel de eventos (sem interrupções, por
//! enquanto).
//!
//! Hubs USB (Etapa 12c): um hub ganha os campos de hub no contexto do
//! slot, e cada porta dele com algo ligado é reiniciada e vira um
//! dispositivo novo, com a "route string" (a porta em cada nível) e, para
//! um teclado ou mouse de velocidade baixa ou plena atrás de um hub de alta
//! velocidade, o "transaction translator" do hub. Pendrives e discos USB
//! (classe de armazenamento, só bulk) ficam com os dois pontos bulk ligados
//! e vão para o `usb_armazenamento`, que fala SCSI com eles.
//!
//! Placas de rede USB (Etapa 12c): o celular ancorado (RNDIS ou CDC-NCM)
//! e os adaptadores de rede USB que falam os padrões CDC-ECM ou CDC-NCM. O
//! `xhci` liga os pontos bulk e deixa pedidos de recepção no ponto de
//! entrada, como no HID; os quadros que chegam ficam numa fila, e o
//! `usb_rede` fala o resto do protocolo.
//!
//! Aparelhos ligados e tirados com o sistema rodando (Etapa 12c): o
//! controlador avisa no anel de eventos quando uma porta dele muda; as
//! portas dos hubs, o Upaon pergunta a cada segundo. O trabalho de ligar e
//! tirar fica para o núcleo ocioso (`trabalhar`), fora do tique. A lista
//! dos aparelhos fica em `/info/usb` (o comando `usb`).

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use super::hid;
use super::pci::Funcao;
use crate::memoria::{self, TAMANHO_PAGINA, fisica};
use crate::trava::Trava;

/// Classe PCI 0C (barramento serial), subclasse 03 (USB), interface 30 (xHCI).
const CLASSE_XHCI: u32 = 0x0C_03_30;

// Tipos de TRB.
const TRB_NORMAL: u32 = 1;
const TRB_SETUP: u32 = 2;
const TRB_DADOS: u32 = 3;
const TRB_STATUS: u32 = 4;
const TRB_LIGACAO: u32 = 6;
const TRB_LIGAR_SLOT: u32 = 9;
const TRB_ENDERECO: u32 = 11;
const TRB_CONFIGURAR_PONTO: u32 = 12;
const TRB_AVALIAR: u32 = 13;
const TRB_REINICIAR_PONTO: u32 = 14;
const TRB_POSICAO_DA_FILA: u32 = 16;
const TRB_DESLIGAR_SLOT: u32 = 10;
const EVENTO_PORTA: u32 = 34;
const EVENTO_TRANSFERENCIA: u32 = 32;
const EVENTO_COMANDO: u32 = 33;

const SUCESSO: u32 = 1;
const PARADO: u32 = 6;
const PACOTE_CURTO: u32 = 13;
/// Até quantos níveis de hub o xHCI enxerga (a "route string" tem 5).
const NIVEIS_DE_HUB: u8 = 5;

/// TRBs por anel (uma página); o último é a ligação de volta ao começo.
const TRBS: usize = 256;
/// Relatórios pedidos ao mesmo tempo em cada ponto de interrupção.
const PEDIDOS: usize = 8;
const TAMANHO_RELATORIO: u64 = 64;

pub fn reconhece(funcao: &Funcao) -> bool {
    funcao.ler32(0x08) >> 8 == CLASSE_XHCI
}

fn ler(endereco: usize) -> u32 {
    // SEGURANÇA: registro do controlador, mapeado como dispositivo.
    unsafe { read_volatile(endereco as *const u32) }
}

fn escrever(endereco: usize, valor: u32) {
    // SEGURANÇA: a mesma de `ler`.
    unsafe { write_volatile(endereco as *mut u32, valor) }
}

fn escrever64(endereco: usize, valor: u64) {
    escrever(endereco, valor as u32);
    escrever(endereco + 4, (valor >> 32) as u32);
}

fn virtual_(fisico: u64) -> *mut u32 {
    memoria::fisico_para_virtual(fisico) as *mut u32
}

fn pagina() -> Result<u64, &'static str> {
    fisica::alocar_zerada(1).ok_or("sem memória para o USB")
}

/// Espera um pouco, sem relógio (o USB liga antes das interrupções).
fn pausa(voltas: u32) {
    for _ in 0..voltas {
        core::hint::spin_loop();
    }
}

/// Um anel que o Upaon enche (comandos ou transferências).
struct Anel {
    fisico: u64,
    indice: usize,
    ciclo: bool,
}

impl Anel {
    fn novo() -> Result<Self, &'static str> {
        let fisico = pagina()?;
        // O último TRB liga de volta ao começo e troca o ciclo.
        let ligacao = virtual_(fisico + 16 * (TRBS as u64 - 1));
        // SEGURANÇA: a página é nova e só deste anel.
        unsafe {
            write_volatile(ligacao, fisico as u32);
            write_volatile(ligacao.add(1), (fisico >> 32) as u32);
            write_volatile(ligacao.add(3), TRB_LIGACAO << 10 | 1 << 1);
        }
        Ok(Anel {
            fisico,
            indice: 0,
            ciclo: true,
        })
    }

    /// Põe um TRB no anel e devolve o endereço físico dele.
    fn colocar(&mut self, parametro: u64, estado: u32, controle: u32) -> u64 {
        let endereco = self.fisico + 16 * self.indice as u64;
        let trb = virtual_(endereco);
        // SEGURANÇA: o TRB é deste anel; o bit de ciclo vai por último, e só
        // então o controlador o considera.
        unsafe {
            write_volatile(trb, parametro as u32);
            write_volatile(trb.add(1), (parametro >> 32) as u32);
            write_volatile(trb.add(2), estado);
            fence(Ordering::SeqCst);
            write_volatile(trb.add(3), controle | self.ciclo as u32);
        }
        self.indice += 1;
        if self.indice == TRBS - 1 {
            let ligacao = virtual_(self.fisico + 16 * (TRBS as u64 - 1));
            // SEGURANÇA: a ligação é deste anel; o ciclo dela acompanha o anel.
            unsafe {
                let controle = read_volatile(ligacao.add(3)) & !1;
                write_volatile(ligacao.add(3), controle | self.ciclo as u32);
            }
            self.indice = 0;
            self.ciclo = !self.ciclo;
        }
        endereco
    }
}

/// Um evento lido do anel de eventos.
#[derive(Clone, Copy)]
struct Evento {
    parametro: u64,
    estado: u32,
    controle: u32,
}

impl Evento {
    fn tipo(&self) -> u32 {
        (self.controle >> 10) & 0x3F
    }
    fn codigo(&self) -> u32 {
        self.estado >> 24
    }
    fn slot(&self) -> u8 {
        (self.controle >> 24) as u8
    }
    fn ponto(&self) -> u8 {
        ((self.controle >> 16) & 0x1F) as u8
    }
}

/// Um ponto de interrupção de entrada de um dispositivo HID.
struct Entrada {
    slot: u8,
    /// O índice do ponto no contexto (DCI), que vai na campainha.
    ponto: u8,
    anel: Anel,
    /// `PEDIDOS` espaços de relatório, um para cada pedido.
    relatorios: u64,
    proximo: usize,
    tipo: hid::Tipo,
}

impl Entrada {
    /// Pede mais um relatório ao dispositivo.
    fn pedir(&mut self, tamanho: u32) {
        let espaco = self.relatorios + (self.proximo % PEDIDOS) as u64 * TAMANHO_RELATORIO;
        self.proximo += 1;
        // Normal, com aviso de pacote curto (bit 2) e de fim (bit 5).
        self.anel
            .colocar(espaco, tamanho, TRB_NORMAL << 10 | 1 << 2 | 1 << 5);
    }
}

/// Onde um dispositivo está na árvore do USB, para o contexto do slot.
#[derive(Clone, Copy)]
struct Rota {
    /// A porta do controlador de onde a árvore sai.
    porta_raiz: u8,
    /// A "route string": 4 bits por nível de hub, com a porta em cada um.
    caminho: u32,
    /// Quantos hubs há entre o controlador e o dispositivo.
    profundidade: u8,
    /// A velocidade no formato do xHCI: 1 plena, 2 baixa, 3 alta, 4 ou mais
    /// USB 3.
    velocidade: u32,
    /// Para um dispositivo de velocidade baixa ou plena atrás de um hub de
    /// alta velocidade: o slot desse hub e a porta dele.
    tradutor: Option<(u8, u8)>,
}

/// Os campos de hub do contexto do slot.
#[derive(Clone, Copy)]
struct CamposHub {
    portas: u8,
    /// O "TT think time" do hub de alta velocidade (0 a 3).
    tempo_tradutor: u8,
}

/// Um aparelho USB ligado, para a lista do `/info/usb`.
struct Aparelho {
    slot: u8,
    rota: Rota,
    fabricante: u16,
    produto: u16,
    /// O fabricante e o produto, como o aparelho escreve.
    nome: String,
    /// O que ele é para o Upaon: hub, teclado, pendrive...
    tipo: String,
    /// Num hub: o número de portas e se é USB 3.
    hub: Option<(u8, bool)>,
}

impl Aparelho {
    /// A porta como no `usb`: a do controlador e, depois, a de cada hub.
    fn porta(&self) -> String {
        let mut texto = format!("{}", self.rota.porta_raiz);
        for nivel in 0..self.rota.profundidade as u32 {
            texto += &format!(".{}", (self.rota.caminho >> (4 * nivel)) & 0xF);
        }
        texto
    }

    /// Está atrás da porta `porta` do hub `hub`?
    fn atras_de(&self, hub: &Rota, porta: u8) -> bool {
        let nivel = 4 * hub.profundidade as u32;
        let mascara = (1u32 << nivel) - 1;
        self.rota.porta_raiz == hub.porta_raiz
            && self.rota.profundidade > hub.profundidade
            && self.rota.caminho & mascara == hub.caminho & mascara
            && (self.rota.caminho >> nivel) & 0xF == porta as u32
    }

    fn descricao(&self) -> String {
        if self.nome.is_empty() {
            self.tipo.clone()
        } else {
            format!("{} ({})", self.tipo, self.nome)
        }
    }
}

fn nome_da_velocidade(velocidade: u32) -> &'static str {
    match velocidade {
        1 => "USB 1",
        2 => "USB 1 (lento)",
        3 => "USB 2",
        4 => "USB 3",
        5.. => "USB 3.1",
        _ => "?",
    }
}

/// O que a procura nas portas achou.
#[derive(Default)]
pub struct Achados {
    /// Os teclados, mouses e telas de toque.
    pub nomes: Vec<&'static str>,
    pub discos: Vec<Granel>,
    pub redes: Vec<RedeUsb>,
}

/// Um pendrive ou disco USB, para o `usb_armazenamento`.
pub struct Granel {
    pub controlador: usize,
    pub slot: u8,
    /// Os índices (DCI) dos pontos bulk de entrada e de saída.
    pub entrada: u8,
    pub saida: u8,
}

/// O anel de um ponto bulk de um pendrive.
struct PontoGranel {
    slot: u8,
    ponto: u8,
    anel: Anel,
}

/// O que deu errado numa transferência bulk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroUsb {
    /// O dispositivo parou o ponto (STALL): é preciso `desbloquear`.
    Parado,
    Falhou,
}

/// Uma placa de rede USB, para o `usb_rede`.
pub struct RedeUsb {
    pub controlador: usize,
    pub slot: u8,
    /// O índice (DCI) do ponto bulk de saída; o de entrada fica no `xhci`.
    pub saida: u8,
    /// A interface de controle (os pedidos do RNDIS e do CDC vão para ela).
    pub interface: u8,
    pub tipo: TipoRede,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TipoRede {
    /// CDC-ECM, com o índice do texto que traz o MAC.
    Ecm {
        mac: u8,
    },
    /// CDC-NCM, o padrão novo (quadros em blocos), com o índice do MAC.
    Ncm {
        mac: u8,
    },
    Rndis,
}

/// O que achar uma interface de rede numa configuração.
struct InterfaceRede {
    tipo: TipoRede,
    controle: u8,
    dados: u8,
    alternativa: u8,
    pontos: Armazenamento,
}

/// O ponto de entrada de uma placa de rede USB: pedidos sempre na fila e os
/// quadros que chegaram.
struct PontoRede {
    slot: u8,
    ponto: u8,
    anel: Anel,
    /// `PEDIDOS_REDE` pedaços de `TAMANHO_PEDIDO_REDE` bytes.
    pedacos: u64,
    proximo: usize,
    prontos: VecDeque<Vec<u8>>,
}

const PEDIDOS_REDE: usize = 8;
const TAMANHO_PEDIDO_REDE: usize = 2048;
/// Quantos quadros esperam no máximo; os de depois se perdem.
const MAIOR_FILA_REDE: usize = 64;

impl PontoRede {
    fn pedir(&mut self) {
        let pedaco = self.pedacos + ((self.proximo % PEDIDOS_REDE) * TAMANHO_PEDIDO_REDE) as u64;
        self.proximo += 1;
        // Normal, com aviso de pacote curto (bit 2) e de fim (bit 5).
        self.anel.colocar(
            pedaco,
            TAMANHO_PEDIDO_REDE as u32,
            TRB_NORMAL << 10 | 1 << 2 | 1 << 5,
        );
    }
}

/// O anel de controle de um hub, pendrive ou placa de rede, com uma página
/// para os dados dos pedidos.
struct Controle {
    slot: u8,
    anel: Anel,
    espaco: u64,
}

/// A interface de armazenamento de um pendrive: os pontos bulk.
struct Armazenamento {
    entrada: u8,
    pacote_entrada: u16,
    saida: u8,
    pacote_saida: u16,
}

pub struct Xhci {
    /// A posição dele em `CONTROLADORES`.
    indice: usize,
    operacionais: usize,
    execucao: usize,
    campainhas: usize,
    tamanho_contexto: usize,
    dcbaa: u64,
    comandos: Anel,
    eventos: u64,
    evento_indice: usize,
    evento_ciclo: bool,
    entradas: Vec<Entrada>,
    granel: Vec<PontoGranel>,
    /// Os anéis de controle dos hubs e pendrives, que voltam a ser usados.
    controles: Vec<Controle>,
    redes: Vec<PontoRede>,
    aparelhos: Vec<Aparelho>,
    /// As portas do controlador que avisaram mudança, para o `trabalhar`.
    portas_mudaram: Vec<u8>,
    /// Quando o `trabalhar` olhou as portas dos hubs pela última vez.
    ultima_olhada: u64,
}

static CONTROLADORES: Trava<Vec<Xhci>> = Trava::new(Vec::new());

/// Liga o controlador e os dispositivos que estiverem nas portas e nos
/// hubs: devolve os teclados, mouses e telas de toque e os pendrives.
pub fn ligar(funcao: &Funcao) -> Result<Achados, &'static str> {
    let base = funcao
        .janela(0)
        .ok_or("o controlador USB não tem a janela de registros")?;
    funcao.ligar();
    let registros = memoria::mapear_dispositivo(base, 0x10000);
    let tamanho_cap = (ler(registros) & 0xFF) as usize;
    let hcsparams1 = ler(registros + 0x04);
    let hcsparams2 = ler(registros + 0x08);
    let hccparams1 = ler(registros + 0x10);
    let operacionais = registros + tamanho_cap;
    let execucao = registros + (ler(registros + 0x18) & !0x1F) as usize;
    let campainhas = registros + (ler(registros + 0x14) & !0x3) as usize;
    let slots = (hcsparams1 & 0xFF).min(32);
    let portas = (hcsparams1 >> 24) & 0xFF;

    pedir_ao_firmware(registros, hccparams1);

    // Para e reinicia o controlador.
    escrever(operacionais, ler(operacionais) & !1);
    esperar(|| ler(operacionais + 0x04) & 1 != 0).ok_or("o controlador USB não parou")?;
    escrever(operacionais, 1 << 1);
    esperar(|| ler(operacionais) & (1 << 1) == 0 && ler(operacionais + 0x04) & (1 << 11) == 0)
        .ok_or("o controlador USB não voltou do reinício")?;

    escrever(operacionais + 0x38, slots);
    // A lista dos contextos dos dispositivos, com as páginas de rascunho
    // que o controlador pedir na posição 0.
    let dcbaa = pagina()?;
    let rascunhos = ((hcsparams2 >> 21) & 0x1F) << 5 | (hcsparams2 >> 27) & 0x1F;
    if rascunhos > 0 {
        let lista = pagina()?;
        for i in 0..rascunhos.min(512) as usize {
            // SEGURANÇA: a lista é uma página nova, com 512 entradas.
            unsafe { write_volatile((virtual_(lista) as *mut u64).add(i), pagina()?) };
        }
        // SEGURANÇA: a lista dos contextos é uma página nova.
        unsafe { write_volatile(virtual_(dcbaa) as *mut u64, lista) };
    }
    escrever64(operacionais + 0x30, dcbaa);

    let comandos = Anel::novo()?;
    escrever64(operacionais + 0x18, comandos.fisico | 1);

    // O anel de eventos: um segmento de uma página, descrito numa tabela.
    let eventos = pagina()?;
    let tabela = pagina()?;
    // SEGURANÇA: a tabela é uma página nova: endereço e tamanho do segmento.
    unsafe {
        write_volatile(virtual_(tabela) as *mut u64, eventos);
        write_volatile(virtual_(tabela).add(2), TRBS as u32);
    }
    let interruptor = execucao + 0x20;
    escrever(interruptor + 0x08, 1);
    escrever64(interruptor + 0x18, eventos);
    escrever64(interruptor + 0x10, tabela);

    // Liga.
    escrever(operacionais, ler(operacionais) | 1);
    esperar(|| ler(operacionais + 0x04) & 1 == 0).ok_or("o controlador USB não ligou")?;

    let mut xhci = Xhci {
        indice: CONTROLADORES.pegar().len(),
        operacionais,
        execucao,
        campainhas,
        tamanho_contexto: if hccparams1 & (1 << 2) != 0 { 64 } else { 32 },
        dcbaa,
        comandos,
        eventos,
        evento_indice: 0,
        evento_ciclo: true,
        entradas: Vec::new(),
        granel: Vec::new(),
        controles: Vec::new(),
        redes: Vec::new(),
        aparelhos: Vec::new(),
        portas_mudaram: Vec::new(),
        ultima_olhada: 0,
    };
    // Dá tempo para as portas perceberem o que está ligado.
    pausa(5_000_000);
    let mut achados = Achados::default();
    for porta in 1..=portas {
        if let Err(e) = xhci.ligar_porta(porta as u8, &mut achados) {
            crate::logln!("Aviso: o dispositivo USB da porta {porta} não ligou: {e}");
        }
    }
    CONTROLADORES.pegar().push(xhci);
    Ok(achados)
}

/// Uma transferência bulk de um pendrive (ver `usb_armazenamento`): põe
/// `tamanho` bytes a partir do endereço físico `fisico` no ponto `ponto` e
/// espera. Devolve quantos bytes passaram.
pub fn transferir(
    controlador: usize,
    slot: u8,
    ponto: u8,
    fisico: u64,
    tamanho: u32,
) -> Result<u32, ErroUsb> {
    let mut lista = CONTROLADORES.pegar();
    let xhci = lista.get_mut(controlador).ok_or(ErroUsb::Falhou)?;
    xhci.transferir(slot, ponto, fisico, tamanho)
}

/// Um pedido de controle num dispositivo já ligado (ver `usb_rede`), com
/// até uma página de dados: na entrada, os dados voltam em `dados`.
pub fn pedido_usb(
    controlador: usize,
    slot: u8,
    tipo: u8,
    pedido_: u8,
    valor: u16,
    indice: u16,
    dados: &mut [u8],
) -> Result<(), &'static str> {
    let tamanho = dados.len().min(TAMANHO_PAGINA as usize);
    let mut lista = CONTROLADORES.pegar();
    let xhci = lista
        .get_mut(controlador)
        .ok_or("o controlador USB sumiu")?;
    let espaco = xhci
        .controles
        .iter()
        .find(|c| c.slot == slot)
        .ok_or("dispositivo USB desconhecido")?
        .espaco;
    let pagina = virtual_(espaco) as *mut u8;
    // SEGURANÇA: a página é deste dispositivo e cabe `tamanho` bytes.
    unsafe {
        if tipo & 0x80 == 0 {
            core::ptr::copy_nonoverlapping(dados.as_ptr(), pagina, tamanho);
        } else {
            core::ptr::write_bytes(pagina, 0, tamanho);
        }
    }
    xhci.pedido_de_controle(slot, pedido(tipo, pedido_, valor, indice, tamanho as u16))?;
    if tipo & 0x80 != 0 {
        // SEGURANÇA: a mesma de cima.
        unsafe { core::ptr::copy_nonoverlapping(pagina, dados.as_mut_ptr(), tamanho) };
    }
    Ok(())
}

/// O próximo quadro que chegou numa placa de rede USB.
pub fn receber_rede(controlador: usize, slot: u8) -> Option<Vec<u8>> {
    CONTROLADORES
        .pegar()
        .get_mut(controlador)?
        .receber_rede(slot)
}

/// Solta um ponto que o dispositivo parou (STALL): reinicia o ponto no
/// controlador, acerta a fila e pede ao dispositivo para soltar.
pub fn desbloquear(controlador: usize, slot: u8, ponto: u8) -> Result<(), &'static str> {
    let mut lista = CONTROLADORES.pegar();
    let xhci = lista
        .get_mut(controlador)
        .ok_or("o controlador USB sumiu")?;
    xhci.desbloquear(slot, ponto)
}

/// Espera `condicao`, com um limite. `None` se não aconteceu.
fn esperar(condicao: impl Fn() -> bool) -> Option<()> {
    for _ in 0..20_000_000u64 {
        if condicao() {
            return Some(());
        }
        core::hint::spin_loop();
    }
    None
}

/// Pede o controlador ao firmware (a capacidade "legacy support"), que pode
/// estar usando o teclado USB para o próprio menu.
fn pedir_ao_firmware(registros: usize, hccparams1: u32) {
    let mut deslocamento = ((hccparams1 >> 16) as usize) << 2;
    while deslocamento != 0 {
        let cap = registros + deslocamento;
        let valor = ler(cap);
        if valor & 0xFF == 1 {
            escrever(cap, valor | 1 << 24);
            let _ = esperar(|| ler(cap) & (1 << 16) == 0);
            // Desliga as interrupções SMI que o firmware usava.
            escrever(cap + 4, ler(cap + 4) & 0xFFFF_0000);
            return;
        }
        let proximo = ((valor >> 8) & 0xFF) as usize;
        deslocamento = if proximo == 0 {
            0
        } else {
            deslocamento + (proximo << 2)
        };
    }
}

/// Um pedido de controle (os 8 bytes do pacote SETUP).
struct Pedido {
    tipo: u8,
    pedido: u8,
    valor: u16,
    indice: u16,
    tamanho: u16,
}

impl Pedido {
    fn bytes(&self) -> u64 {
        self.tipo as u64
            | (self.pedido as u64) << 8
            | (self.valor as u64) << 16
            | (self.indice as u64) << 32
            | (self.tamanho as u64) << 48
    }
}

fn pedido(tipo: u8, pedido: u8, valor: u16, indice: u16, tamanho: u16) -> Pedido {
    Pedido {
        tipo,
        pedido,
        valor,
        indice,
        tamanho,
    }
}

/// O que falta saber de um dispositivo para ligar o ponto de interrupção.
struct Interface {
    numero: u8,
    subclasse: u8,
    protocolo: u8,
    tamanho_descritor: u16,
    ponto: u8,
    tamanho_pacote: u16,
    intervalo: u8,
}

impl Xhci {
    fn tocar(&self, slot: u8, alvo: u32) {
        escrever(self.campainhas + 4 * slot as usize, alvo);
    }

    /// O próximo evento do anel de eventos, se houver.
    fn proximo_evento(&mut self) -> Option<Evento> {
        let trb = virtual_(self.eventos + 16 * self.evento_indice as u64);
        // SEGURANÇA: o anel de eventos é deste controlador; o bit de ciclo diz
        // se o controlador já escreveu o TRB.
        let controle = unsafe { read_volatile(trb.add(3)) };
        if (controle & 1 != 0) != self.evento_ciclo {
            return None;
        }
        fence(Ordering::SeqCst);
        // SEGURANÇA: a mesma de cima.
        let evento = unsafe {
            Evento {
                parametro: read_volatile(trb) as u64 | (read_volatile(trb.add(1)) as u64) << 32,
                estado: read_volatile(trb.add(2)),
                controle,
            }
        };
        self.evento_indice += 1;
        if self.evento_indice == TRBS {
            self.evento_indice = 0;
            self.evento_ciclo = !self.evento_ciclo;
        }
        // Avisa até onde leu (e limpa o bit "tratando", bit 3).
        let lido = self.eventos + 16 * self.evento_indice as u64;
        escrever64(self.execucao + 0x20 + 0x18, lido | 1 << 3);
        Some(evento)
    }

    /// Espera um evento do `tipo`. Os relatórios dos teclados e mouses que
    /// chegarem no meio são tratados; os outros eventos (como os de porta),
    /// ignorados.
    fn esperar_evento(&mut self, tipo: u32) -> Result<Evento, &'static str> {
        for _ in 0..20_000_000u64 {
            if let Some(e) = self.proximo_evento() {
                if e.tipo() == tipo {
                    return Ok(e);
                }
                self.tratar_evento(e);
            }
            core::hint::spin_loop();
        }
        Err("o controlador USB não respondeu")
    }

    /// Espera o fim de uma transferência no ponto `ponto` do `slot`,
    /// tratando os relatórios dos teclados e mouses que chegarem no meio.
    fn esperar_transferencia(&mut self, slot: u8, ponto: u8) -> Result<Evento, &'static str> {
        for _ in 0..20_000_000u64 {
            if let Some(e) = self.proximo_evento() {
                if e.tipo() == EVENTO_TRANSFERENCIA && e.slot() == slot && e.ponto() == ponto {
                    return Ok(e);
                }
                self.tratar_evento(e);
            }
            core::hint::spin_loop();
        }
        Err("o dispositivo USB não respondeu")
    }

    fn comando(&mut self, parametro: u64, controle: u32) -> Result<Evento, &'static str> {
        self.comandos.colocar(parametro, 0, controle);
        self.tocar(0, 0);
        let e = self.esperar_evento(EVENTO_COMANDO)?;
        if e.codigo() != SUCESSO {
            return Err("o controlador USB recusou um comando");
        }
        Ok(e)
    }

    /// Endereço de um contexto (slot = 0, pontos a partir de 1) dentro de um
    /// contexto de dispositivo; no de entrada, `base` pula o de controle.
    fn contexto(&self, pagina: u64, base: usize, indice: usize) -> *mut u32 {
        virtual_(pagina + ((base + indice) * self.tamanho_contexto) as u64)
    }

    /// Uma porta do controlador: reinicia (USB 2 e 1) e liga o que estiver
    /// nela.
    fn ligar_porta(&mut self, porta: u8, achados: &mut Achados) -> Result<(), &'static str> {
        let registro = self.operacionais + 0x400 + 0x10 * (porta as usize - 1);
        // Bits que se limpam escrevendo 1 e o "porta ligada" (PED), que não
        // pode ser escrito com 1: ficam de fora ao mexer no registro.
        const MANTER: u32 = !(0x00FE_0000 | 1 << 1);
        let estado = ler(registro);
        if estado & 1 == 0 {
            return Ok(()); // nada ligado
        }
        // USB 2 e 1 precisam de reinício na porta; o USB 3 já vem ligado.
        if estado & (1 << 1) == 0 {
            escrever(registro, (estado & MANTER) | 1 << 4);
            esperar(|| ler(registro) & (1 << 21) != 0).ok_or("a porta não reiniciou")?;
            escrever(registro, (ler(registro) & MANTER) | 1 << 21);
            pausa(2_000_000);
        }
        let estado = ler(registro);
        if estado & (1 << 1) == 0 {
            return Err("a porta não ligou");
        }
        let velocidade = (estado >> 10) & 0xF;
        // Limpa os avisos de mudança da porta.
        escrever(registro, (estado & MANTER) | 0x00FE_0000);
        let rota = Rota {
            porta_raiz: porta,
            caminho: 0,
            profundidade: 0,
            velocidade,
            tradutor: None,
        };
        self.ligar_dispositivo(rota, achados)
    }

    /// Escreve o contexto do slot num contexto de entrada.
    ///
    /// # Segurança
    /// `entrada` é a página do contexto de entrada deste dispositivo.
    unsafe fn escrever_slot(&self, entrada: u64, rota: &Rota, pontos: u32, hub: Option<CamposHub>) {
        let s = self.contexto(entrada, 1, 0);
        let (e_hub, portas, tempo) = match hub {
            Some(h) => (1, h.portas as u32, h.tempo_tradutor as u32),
            None => (0, 0, 0),
        };
        let (slot_tradutor, porta_tradutor) = rota.tradutor.unwrap_or((0, 0));
        // SEGURANÇA: garantida por quem chama.
        unsafe {
            write_volatile(
                s,
                rota.caminho & 0xF_FFFF | rota.velocidade << 20 | e_hub << 26 | pontos << 27,
            );
            write_volatile(s.add(1), (rota.porta_raiz as u32) << 16 | portas << 24);
            write_volatile(
                s.add(2),
                slot_tradutor as u32 | (porta_tradutor as u32) << 8 | tempo << 16,
            );
        }
    }

    /// Dá um endereço ao dispositivo que está em `rota`, lê os descritores e
    /// liga o que o Upaon conhece: hub, pendrive ou HID.
    fn ligar_dispositivo(&mut self, rota: Rota, achados: &mut Achados) -> Result<(), &'static str> {
        let slot = self.comando(0, TRB_LIGAR_SLOT << 10)?.slot();
        let saida = pagina()?;
        let entrada = pagina()?;
        // SEGURANÇA: a lista dos contextos tem uma entrada por slot.
        unsafe { write_volatile((virtual_(self.dcbaa) as *mut u64).add(slot as usize), saida) };

        let pacote = match rota.velocidade {
            2 => 8,     // baixa velocidade
            3 => 64,    // alta velocidade
            4.. => 512, // USB 3
            _ => 8,     // velocidade plena: 8 até ler o descritor
        };
        let mut controle = Anel::novo()?;
        // Contexto de entrada: acrescenta o slot e o ponto 0 (controle).
        // SEGURANÇA: as páginas de contexto são novas e só deste dispositivo.
        unsafe {
            write_volatile(virtual_(entrada).add(1), 0b11);
            self.escrever_slot(entrada, &rota, 1, None);
            let p = self.contexto(entrada, 1, 1);
            write_volatile(p.add(1), 3 << 1 | 4 << 3 | pacote << 16);
            write_volatile(p.add(2), controle.fisico as u32 | 1);
            write_volatile(p.add(3), (controle.fisico >> 32) as u32);
            write_volatile(p.add(4), 8);
        }
        self.comando(entrada, TRB_ENDERECO << 10 | (slot as u32) << 24)?;

        let espaco = pagina()?;
        // Os 8 primeiros bytes do descritor do dispositivo: a classe e o
        // tamanho do pacote do ponto 0.
        self.controle(slot, &mut controle, pedido(0x80, 6, 0x0100, 0, 8), espaco)?;
        let descritor = virtual_(espaco) as *const u8;
        // SEGURANÇA: o espaço tem uma página e recebeu o descritor.
        let (classe, pacote_real) = unsafe {
            (
                read_volatile(descritor.add(4)),
                read_volatile(descritor.add(7)) as u32,
            )
        };
        if rota.velocidade < 3 && pacote_real != 0 && pacote_real != pacote {
            // SEGURANÇA: as mesmas do contexto de entrada acima.
            unsafe {
                write_volatile(virtual_(entrada).add(1), 0b10);
                let p = self.contexto(entrada, 1, 1);
                let antes = read_volatile(p.add(1)) & 0xFFFF;
                write_volatile(p.add(1), antes | pacote_real << 16);
            }
            self.comando(entrada, TRB_AVALIAR << 10 | (slot as u32) << 24)?;
        }

        // O descritor inteiro (18 bytes): quem fez e o que é, para o `usb`.
        self.controle(slot, &mut controle, pedido(0x80, 6, 0x0100, 0, 18), espaco)?;
        // SEGURANÇA: o espaço recebeu o descritor do dispositivo.
        let (fabricante, produto, texto_fabricante, texto_produto) = unsafe {
            (
                read_volatile(descritor.add(8)) as u16
                    | (read_volatile(descritor.add(9)) as u16) << 8,
                read_volatile(descritor.add(10)) as u16
                    | (read_volatile(descritor.add(11)) as u16) << 8,
                read_volatile(descritor.add(14)),
                read_volatile(descritor.add(15)),
            )
        };
        let mut nome = self.ler_texto(slot, &mut controle, espaco, texto_fabricante);
        let nome_produto = self.ler_texto(slot, &mut controle, espaco, texto_produto);
        if !nome_produto.is_empty() {
            if !nome.is_empty() {
                nome.push(' ');
            }
            nome += &nome_produto;
        }
        self.aparelhos.push(Aparelho {
            slot,
            rota,
            fabricante,
            produto,
            nome,
            tipo: format!("aparelho de classe {classe:02x}"),
            hub: None,
        });

        // A configuração: o cabeçalho (9 bytes) e depois inteira.
        self.controle(slot, &mut controle, pedido(0x80, 6, 0x0200, 0, 9), espaco)?;
        let config = virtual_(espaco) as *const u8;
        // SEGURANÇA: o espaço recebeu o cabeçalho da configuração.
        let total = unsafe {
            read_volatile(config.add(2)) as u16 | (read_volatile(config.add(3)) as u16) << 8
        }
        .min(TAMANHO_PAGINA as u16);
        self.controle(
            slot,
            &mut controle,
            pedido(0x80, 6, 0x0200, 0, total),
            espaco,
        )?;
        // SEGURANÇA: a configuração inteira (até uma página) está no espaço.
        let bytes: Vec<u8> = (0..total as usize)
            .map(|i| unsafe { read_volatile(config.add(i)) })
            .collect();
        let valor_configuracao = bytes.get(5).copied().unwrap_or(1);
        if classe == 0
            && let Some(d) = descritores(&bytes).find(|d| d[1] == 4 && d.len() >= 9)
        {
            self.marcar(slot, format!("aparelho de classe {:02x}", d[5]));
        }

        if classe == 9 || tem_interface(&bytes, 9) {
            return self.ligar_hub(
                slot,
                controle,
                entrada,
                rota,
                espaco,
                valor_configuracao,
                achados,
            );
        }
        if let Some(rede) = achar_rede(&bytes) {
            return self.ligar_rede(
                slot,
                controle,
                entrada,
                rota,
                espaco,
                valor_configuracao,
                rede,
                achados,
            );
        }
        if let Some(armazenamento) = achar_armazenamento(&bytes) {
            return self.ligar_armazenamento(
                slot,
                controle,
                entrada,
                rota,
                espaco,
                valor_configuracao,
                armazenamento,
                achados,
            );
        }
        let Some(interface) = achar_hid(&bytes) else {
            // A placa de rede de muitos adaptadores (e a do QEMU) fica na
            // segunda configuração: o CDC-ECM ou o RNDIS.
            self.controle(slot, &mut controle, pedido(0x80, 6, 0x0100, 0, 18), espaco)?;
            // SEGURANÇA: o espaço recebeu o descritor do dispositivo.
            let configuracoes = unsafe { read_volatile(config.add(17)) };
            if configuracoes < 2 {
                return Ok(()); // um tipo que o Upaon ainda não conhece
            }
            self.controle(slot, &mut controle, pedido(0x80, 6, 0x0201, 0, 9), espaco)?;
            // SEGURANÇA: o espaço recebeu o cabeçalho da configuração.
            let total = unsafe {
                read_volatile(config.add(2)) as u16 | (read_volatile(config.add(3)) as u16) << 8
            }
            .min(TAMANHO_PAGINA as u16);
            self.controle(
                slot,
                &mut controle,
                pedido(0x80, 6, 0x0201, 0, total),
                espaco,
            )?;
            // SEGURANÇA: a configuração inteira está no espaço.
            let segunda: Vec<u8> = (0..total as usize)
                .map(|i| unsafe { read_volatile(config.add(i)) })
                .collect();
            return match achar_rede(&segunda) {
                Some(rede) => self.ligar_rede(
                    slot,
                    controle,
                    entrada,
                    rota,
                    espaco,
                    segunda.get(5).copied().unwrap_or(2),
                    rede,
                    achados,
                ),
                None => Ok(()),
            };
        };
        self.controle(
            slot,
            &mut controle,
            pedido(0x00, 9, valor_configuracao as u16, 0, 0),
            espaco,
        )?;

        let boot = interface.subclasse == 1 && matches!(interface.protocolo, 1 | 2);
        // Sem o protocolo de boot, o tipo sai do descritor de relatório.
        let mut tipo = if boot && interface.protocolo == 1 {
            hid::Tipo::teclado()
        } else {
            hid::Tipo::mouse()
        };
        let indice = interface.numero as u16;
        // A mesa digitalizadora que o QEMU imita (a PenPartner da Wacom,
        // Etapa 14) começa como um mouse; o SET_REPORT com o modo 2 a passa
        // para o modo da caneta, com a posição absoluta e a pressão.
        let caneta = (fabricante, produto) == (0x056a, 0x0000);
        if caneta {
            // SEGURANÇA: o espaço é a página de dados do ponto de controle.
            unsafe {
                write_volatile(virtual_(espaco) as *mut u8, 2);
                write_volatile((virtual_(espaco) as *mut u8).add(1), 2);
            }
            self.controle(
                slot,
                &mut controle,
                pedido(0x21, 0x09, 0x0302, indice, 2),
                espaco,
            )?;
            // Sem SET_IDLE: a mesa só responde quando a caneta muda (o
            // primeiro relatório vem logo e a liga de novo à caneta). Lida
            // só a intervalos, ela perderia um toque rápido.
            tipo = hid::Tipo::caneta();
        } else if boot {
            // SET_PROTOCOL(boot) e SET_IDLE(0): relatórios de formato fixo,
            // só quando algo muda.
            self.controle(
                slot,
                &mut controle,
                pedido(0x21, 0x0B, 0, indice, 0),
                espaco,
            )?;
            let _ = self.controle(
                slot,
                &mut controle,
                pedido(0x21, 0x0A, 0, indice, 0),
                espaco,
            );
        } else {
            let tamanho = interface.tamanho_descritor.min(TAMANHO_PAGINA as u16);
            self.controle(
                slot,
                &mut controle,
                pedido(0x81, 6, 0x2200, indice, tamanho),
                espaco,
            )?;
            // SEGURANÇA: o descritor de relatório está no espaço.
            let descritor: Vec<u8> = (0..tamanho as usize)
                .map(|i| unsafe { read_volatile(config.add(i)) })
                .collect();
            match hid::ler_descritor(&descritor) {
                Some(formato) => tipo = hid::Tipo::toque(formato),
                None => return Ok(()),
            }
        }

        // Liga o ponto de interrupção de entrada (DCI = 2 x número + 1).
        let ponto = (interface.ponto & 0xF) * 2 + 1;
        let anel = Anel::novo()?;
        let intervalo = match rota.velocidade {
            // Alta velocidade e USB 3: 2^(bInterval-1) x 125 µs.
            3.. => (interface.intervalo.clamp(1, 16) - 1) as u32,
            // Plena e baixa: bInterval em ms, em potência de 2 de 125 µs.
            _ => {
                let microquadros = (interface.intervalo.max(1) as u32) * 8;
                31 - microquadros.leading_zeros()
            }
        };
        let tamanho_pacote = (interface.tamanho_pacote & 0x7FF) as u32;
        // SEGURANÇA: as mesmas do contexto de entrada acima.
        unsafe {
            core::ptr::write_bytes(virtual_(entrada) as *mut u8, 0, TAMANHO_PAGINA as usize);
            write_volatile(virtual_(entrada).add(1), 1 | 1 << ponto);
            self.escrever_slot(entrada, &rota, ponto as u32, None);
            let p = self.contexto(entrada, 1, ponto as usize);
            write_volatile(p, intervalo << 16);
            write_volatile(p.add(1), 3 << 1 | 7 << 3 | tamanho_pacote << 16);
            write_volatile(p.add(2), anel.fisico as u32 | 1);
            write_volatile(p.add(3), (anel.fisico >> 32) as u32);
            write_volatile(p.add(4), tamanho_pacote | tamanho_pacote << 16);
        }
        self.comando(entrada, TRB_CONFIGURAR_PONTO << 10 | (slot as u32) << 24)?;

        let nome = tipo.nome();
        self.marcar(slot, String::from(nome));
        let mut e = Entrada {
            slot,
            ponto,
            anel,
            relatorios: espaco,
            proximo: 0,
            tipo,
        };
        let tamanho = tamanho_pacote.min(TAMANHO_RELATORIO as u32);
        for _ in 0..PEDIDOS {
            e.pedir(tamanho);
        }
        self.tocar(slot, ponto as u32);
        self.entradas.push(e);
        achados.nomes.push(nome);
        Ok(())
    }

    /// Um hub: os campos de hub no contexto do slot, a energia nas portas e
    /// um dispositivo novo para cada porta com algo ligado.
    #[allow(clippy::too_many_arguments)]
    fn ligar_hub(
        &mut self,
        slot: u8,
        mut controle: Anel,
        entrada: u64,
        rota: Rota,
        espaco: u64,
        configuracao: u8,
        achados: &mut Achados,
    ) -> Result<(), &'static str> {
        self.controle(
            slot,
            &mut controle,
            pedido(0x00, 9, configuracao as u16, 0, 0),
            espaco,
        )?;
        let usb3 = rota.velocidade >= 4;
        if usb3 {
            // SET_HUB_DEPTH: o hub USB 3 precisa saber em que nível está.
            self.controle(
                slot,
                &mut controle,
                pedido(0x20, 12, rota.profundidade as u16, 0, 0),
                espaco,
            )?;
        }
        // O descritor do hub: 0x29 (USB 2) ou 0x2A (USB 3).
        let tipo_descritor: u16 = if usb3 { 0x2A } else { 0x29 };
        self.controle(
            slot,
            &mut controle,
            pedido(0xA0, 6, tipo_descritor << 8, 0, 12),
            espaco,
        )?;
        let d = virtual_(espaco) as *const u8;
        // SEGURANÇA: o espaço recebeu o descritor do hub.
        let (portas, caracteristicas) =
            unsafe { (read_volatile(d.add(2)), read_volatile(d.add(3))) };
        let campos = CamposHub {
            portas,
            tempo_tradutor: if usb3 { 0 } else { (caracteristicas >> 5) & 3 },
        };
        // SEGURANÇA: a página do contexto de entrada é deste dispositivo.
        unsafe {
            core::ptr::write_bytes(virtual_(entrada) as *mut u8, 0, TAMANHO_PAGINA as usize);
            write_volatile(virtual_(entrada).add(1), 1);
            self.escrever_slot(entrada, &rota, 1, Some(campos));
        }
        self.comando(entrada, TRB_CONFIGURAR_PONTO << 10 | (slot as u32) << 24)?;
        crate::logln!(
            "USB: hub {}de {portas} portas",
            if usb3 { "USB 3 " } else { "" }
        );
        self.marcar(slot, format!("hub de {portas} portas"));
        if let Some(a) = self.aparelhos.iter_mut().find(|a| a.slot == slot) {
            a.hub = Some((portas, usb3));
        }

        // PORT_POWER em todas as portas e um tempo para a energia firmar.
        for porta in 1..=portas {
            self.controle(
                slot,
                &mut controle,
                pedido(0x23, 3, 8, porta as u16, 0),
                espaco,
            )?;
        }
        pausa(5_000_000);
        for porta in 1..=portas {
            match self.ligar_porta_do_hub(slot, &mut controle, espaco, &rota, porta, usb3) {
                Ok(Some(_)) if rota.profundidade + 1 >= NIVEIS_DE_HUB => {
                    crate::logln!("Aviso: hubs demais em fila; a porta {porta} ficou de fora");
                }
                Ok(Some(filho)) => {
                    if let Err(e) = self.ligar_dispositivo(filho, achados) {
                        crate::logln!(
                            "Aviso: o dispositivo USB da porta {porta} do hub não ligou: {e}"
                        );
                    }
                }
                Ok(None) => {}
                Err(e) => crate::logln!("Aviso: a porta {porta} do hub não ligou: {e}"),
            }
        }
        self.controles.push(Controle {
            slot,
            anel: controle,
            espaco,
        });
        Ok(())
    }

    /// O estado de uma porta de um hub (GET_STATUS): os 16 bits de estado e,
    /// em cima, os 16 de mudança.
    fn estado_da_porta(
        &mut self,
        slot: u8,
        controle: &mut Anel,
        espaco: u64,
        porta: u8,
    ) -> Result<u32, &'static str> {
        self.controle(slot, controle, pedido(0xA3, 0, 0, porta as u16, 4), espaco)?;
        // SEGURANÇA: o espaço recebeu os 4 bytes do estado.
        Ok(unsafe { read_volatile(virtual_(espaco)) })
    }

    /// Reinicia uma porta de um hub com algo ligado e devolve a rota do
    /// dispositivo que está nela.
    fn ligar_porta_do_hub(
        &mut self,
        slot: u8,
        controle: &mut Anel,
        espaco: u64,
        rota: &Rota,
        porta: u8,
        usb3: bool,
    ) -> Result<Option<Rota>, &'static str> {
        if self.estado_da_porta(slot, controle, espaco, porta)? & 1 == 0 {
            return Ok(None); // nada ligado
        }
        // PORT_RESET, e espera o aviso de fim do reinício (C_PORT_RESET).
        self.controle(slot, controle, pedido(0x23, 3, 4, porta as u16, 0), espaco)?;
        let mut estado = 0;
        for _ in 0..100 {
            pausa(200_000);
            estado = self.estado_da_porta(slot, controle, espaco, porta)?;
            if estado & (1 << 20) != 0 || (estado & (1 << 4) == 0 && estado & (1 << 1) != 0) {
                break;
            }
        }
        // Limpa os avisos C_PORT_RESET (20) e C_PORT_CONNECTION (16).
        for aviso in [20, 16] {
            let _ = self.controle(
                slot,
                controle,
                pedido(0x23, 1, aviso, porta as u16, 0),
                espaco,
            );
        }
        pausa(1_000_000);
        if estado & (1 << 1) == 0 {
            return Err("a porta não ligou depois do reinício");
        }
        let velocidade = if usb3 {
            4
        } else if estado & (1 << 9) != 0 {
            2 // baixa
        } else if estado & (1 << 10) != 0 {
            3 // alta
        } else {
            1 // plena
        };
        // Um dispositivo lento atrás de um hub de alta velocidade usa o
        // tradutor desse hub; atrás de um hub lento, o mesmo do hub.
        let tradutor = match velocidade {
            1 | 2 if rota.velocidade == 3 => Some((slot, porta)),
            1 | 2 => rota.tradutor,
            _ => None,
        };
        Ok(Some(Rota {
            porta_raiz: rota.porta_raiz,
            caminho: rota.caminho | (porta.min(15) as u32) << (4 * rota.profundidade as u32),
            profundidade: rota.profundidade + 1,
            velocidade,
            tradutor,
        }))
    }

    /// Um pendrive: liga os dois pontos bulk e deixa o resto (SCSI) para o
    /// `usb_armazenamento`.
    #[allow(clippy::too_many_arguments)]
    fn ligar_armazenamento(
        &mut self,
        slot: u8,
        mut controle: Anel,
        entrada: u64,
        rota: Rota,
        espaco: u64,
        configuracao: u8,
        a: Armazenamento,
        achados: &mut Achados,
    ) -> Result<(), &'static str> {
        self.controle(
            slot,
            &mut controle,
            pedido(0x00, 9, configuracao as u16, 0, 0),
            espaco,
        )?;
        let (ponto_entrada, anel_entrada) = self.ligar_pontos_bulk(slot, entrada, &rota, &a)?;
        self.granel.push(PontoGranel {
            slot,
            ponto: ponto_entrada,
            anel: anel_entrada,
        });
        self.controles.push(Controle {
            slot,
            anel: controle,
            espaco,
        });
        achados.discos.push(Granel {
            controlador: self.indice,
            slot,
            entrada: ponto_entrada,
            saida: (a.saida & 0xF) * 2,
        });
        self.marcar(slot, String::from("pendrive ou HD externo"));
        Ok(())
    }

    /// Liga os dois pontos bulk. O de saída fica em `granel` (para o
    /// `transferir`); o de entrada é devolvido, com o anel dele.
    fn ligar_pontos_bulk(
        &mut self,
        slot: u8,
        entrada: u64,
        rota: &Rota,
        a: &Armazenamento,
    ) -> Result<(u8, Anel), &'static str> {
        let ponto_entrada = (a.entrada & 0xF) * 2 + 1;
        let ponto_saida = (a.saida & 0xF) * 2;
        let anel_entrada = Anel::novo()?;
        let anel_saida = Anel::novo()?;
        // SEGURANÇA: a página do contexto de entrada é deste dispositivo.
        unsafe {
            core::ptr::write_bytes(virtual_(entrada) as *mut u8, 0, TAMANHO_PAGINA as usize);
            write_volatile(
                virtual_(entrada).add(1),
                1 | 1 << ponto_entrada | 1 << ponto_saida,
            );
            self.escrever_slot(entrada, rota, ponto_entrada.max(ponto_saida) as u32, None);
            // Tipo 6: bulk de entrada; tipo 2: bulk de saída.
            for (ponto, tipo, pacote, anel) in [
                (ponto_entrada, 6, a.pacote_entrada, &anel_entrada),
                (ponto_saida, 2, a.pacote_saida, &anel_saida),
            ] {
                let p = self.contexto(entrada, 1, ponto as usize);
                let pacote = (pacote & 0x7FF) as u32;
                write_volatile(p.add(1), 3 << 1 | tipo << 3 | pacote << 16);
                write_volatile(p.add(2), anel.fisico as u32 | 1);
                write_volatile(p.add(3), (anel.fisico >> 32) as u32);
                write_volatile(p.add(4), 3072);
            }
        }
        self.comando(entrada, TRB_CONFIGURAR_PONTO << 10 | (slot as u32) << 24)?;
        self.granel.push(PontoGranel {
            slot,
            ponto: ponto_saida,
            anel: anel_saida,
        });
        Ok((ponto_entrada, anel_entrada))
    }

    fn transferir(
        &mut self,
        slot: u8,
        ponto: u8,
        fisico: u64,
        tamanho: u32,
    ) -> Result<u32, ErroUsb> {
        let i = self
            .granel
            .iter()
            .position(|g| g.slot == slot && g.ponto == ponto)
            .ok_or(ErroUsb::Falhou)?;
        // Normal, com aviso de pacote curto (bit 2) e de fim (bit 5).
        self.granel[i]
            .anel
            .colocar(fisico, tamanho, TRB_NORMAL << 10 | 1 << 2 | 1 << 5);
        self.tocar(slot, ponto as u32);
        let e = self
            .esperar_transferencia(slot, ponto)
            .map_err(|_| ErroUsb::Falhou)?;
        match e.codigo() {
            // O estado traz quantos bytes faltaram.
            SUCESSO | PACOTE_CURTO => Ok(tamanho.saturating_sub(e.estado & 0xFF_FFFF)),
            PARADO => Err(ErroUsb::Parado),
            _ => Err(ErroUsb::Falhou),
        }
    }

    fn desbloquear(&mut self, slot: u8, ponto: u8) -> Result<(), &'static str> {
        let alvo = (ponto as u32) << 16 | (slot as u32) << 24;
        self.comando(0, TRB_REINICIAR_PONTO << 10 | alvo)?;
        let anel = &self
            .granel
            .iter()
            .find(|g| g.slot == slot && g.ponto == ponto)
            .ok_or("ponto USB desconhecido")?
            .anel;
        // A fila recomeça no próximo TRB livre, com o ciclo do anel.
        let fila = (anel.fisico + 16 * anel.indice as u64) | anel.ciclo as u64;
        self.comando(fila, TRB_POSICAO_DA_FILA << 10 | alvo)?;
        // CLEAR_FEATURE(ENDPOINT_HALT) com o endereço do ponto.
        let endereco = (ponto / 2) as u16 | if ponto % 2 == 1 { 0x80 } else { 0 };
        self.pedido_de_controle(slot, pedido(0x02, 1, 0, endereco, 0))
            .map(|_| ())
    }

    /// Um pedido de controle num dispositivo já ligado, com os dados na
    /// página do anel de controle dele. Devolve o endereço físico da página.
    fn pedido_de_controle(&mut self, slot: u8, p: Pedido) -> Result<u64, &'static str> {
        let i = self
            .controles
            .iter()
            .position(|c| c.slot == slot)
            .ok_or("dispositivo USB desconhecido")?;
        let mut c = self.controles.swap_remove(i);
        let resultado = self.controle(slot, &mut c.anel, p, c.espaco);
        let espaco = c.espaco;
        self.controles.push(c);
        resultado.map(|_| espaco)
    }

    /// Uma placa de rede: a configuração, a interface de dados, os pontos
    /// bulk e os pedidos de recepção.
    #[allow(clippy::too_many_arguments)]
    fn ligar_rede(
        &mut self,
        slot: u8,
        mut controle: Anel,
        entrada: u64,
        rota: Rota,
        espaco: u64,
        configuracao: u8,
        rede: InterfaceRede,
        achados: &mut Achados,
    ) -> Result<(), &'static str> {
        self.controle(
            slot,
            &mut controle,
            pedido(0x00, 9, configuracao as u16, 0, 0),
            espaco,
        )?;
        if rede.alternativa != 0 {
            // SET_INTERFACE: no CDC-ECM, os pontos ficam na alternativa 1.
            self.controle(
                slot,
                &mut controle,
                pedido(0x01, 11, rede.alternativa as u16, rede.dados as u16, 0),
                espaco,
            )?;
        }
        let (ponto_entrada, anel_entrada) =
            self.ligar_pontos_bulk(slot, entrada, &rota, &rede.pontos)?;
        let pedacos = fisica::alocar_zerada(PEDIDOS_REDE * TAMANHO_PEDIDO_REDE / 4096)
            .ok_or("sem memória para a rede USB")?;
        let mut ponto = PontoRede {
            slot,
            ponto: ponto_entrada,
            anel: anel_entrada,
            pedacos,
            proximo: 0,
            prontos: VecDeque::new(),
        };
        for _ in 0..PEDIDOS_REDE {
            ponto.pedir();
        }
        self.tocar(slot, ponto_entrada as u32);
        self.redes.push(ponto);
        self.controles.push(Controle {
            slot,
            anel: controle,
            espaco,
        });
        self.marcar(
            slot,
            String::from(match rede.tipo {
                TipoRede::Rndis => "rede USB (RNDIS)",
                TipoRede::Ecm { .. } => "rede USB (CDC-ECM)",
                TipoRede::Ncm { .. } => "rede USB (CDC-NCM)",
            }),
        );
        achados.redes.push(RedeUsb {
            controlador: self.indice,
            slot,
            saida: (rede.pontos.saida & 0xF) * 2,
            interface: rede.controle,
            tipo: rede.tipo,
        });
        Ok(())
    }

    /// Os quadros que chegaram numa placa de rede USB.
    fn receber_rede(&mut self, slot: u8) -> Option<Vec<u8>> {
        self.sondar();
        self.redes
            .iter_mut()
            .find(|r| r.slot == slot)?
            .prontos
            .pop_front()
    }

    /// Um pedido de controle no ponto 0, com os dados (se houver) no
    /// `espaco`. Espera terminar.
    fn controle(
        &mut self,
        slot: u8,
        anel: &mut Anel,
        pedido: Pedido,
        espaco: u64,
    ) -> Result<(), &'static str> {
        let entrada = pedido.tipo & 0x80 != 0;
        let tamanho = pedido.tamanho as u32;
        // SETUP com os 8 bytes no próprio TRB (bit 6); o tipo de
        // transferência diz se há dados e em que direção.
        let transferencia = match (tamanho, entrada) {
            (0, _) => 0,
            (_, true) => 3,
            (_, false) => 2,
        };
        anel.colocar(
            pedido.bytes(),
            8,
            TRB_SETUP << 10 | 1 << 6 | transferencia << 16,
        );
        if tamanho > 0 {
            anel.colocar(espaco, tamanho, TRB_DADOS << 10 | (entrada as u32) << 16);
        }
        // STATUS na direção contrária dos dados, com aviso de fim.
        let direcao_status = (tamanho == 0 || !entrada) as u32;
        anel.colocar(0, 0, TRB_STATUS << 10 | direcao_status << 16 | 1 << 5);
        self.tocar(slot, 1);
        let e = self.esperar_transferencia(slot, 1)?;
        match e.codigo() {
            SUCESSO | PACOTE_CURTO => Ok(()),
            _ => {
                // Um STALL para o ponto de controle: ele só volta depois de
                // reiniciado, com a fila no próximo TRB livre (muitos
                // aparelhos param assim num pedido que não conhecem).
                let alvo = 1 << 16 | (slot as u32) << 24;
                if self.comando(0, TRB_REINICIAR_PONTO << 10 | alvo).is_ok() {
                    let fila = (anel.fisico + 16 * anel.indice as u64) | anel.ciclo as u64;
                    let _ = self.comando(fila, TRB_POSICAO_DA_FILA << 10 | alvo);
                }
                Err("o dispositivo USB recusou um pedido")
            }
        }
    }

    /// A cada tique: os relatórios que chegaram.
    fn sondar(&mut self) {
        while let Some(e) = self.proximo_evento() {
            self.tratar_evento(e);
        }
    }

    /// Um evento que não era o esperado: o relatório de um teclado, mouse ou
    /// placa de rede, ou o aviso de que uma porta mudou.
    fn tratar_evento(&mut self, e: Evento) {
        match e.tipo() {
            EVENTO_TRANSFERENCIA => self.tratar_relatorio(e),
            EVENTO_PORTA => {
                let porta = ((e.parametro >> 24) & 0xFF) as u8;
                if !self.portas_mudaram.contains(&porta) {
                    self.portas_mudaram.push(porta);
                }
            }
            _ => {}
        }
    }

    /// O que a pessoa ligou ou tirou desde a última vez: as portas do
    /// controlador que avisaram e, a cada segundo, as dos hubs.
    fn trabalhar(&mut self, achados: &mut Achados) {
        self.sondar();
        for porta in core::mem::take(&mut self.portas_mudaram) {
            let registro = self.operacionais + 0x400 + 0x10 * (porta as usize - 1);
            const MANTER: u32 = !(0x00FE_0000 | 1 << 1);
            let estado = ler(registro);
            let ligado = estado & 1 != 0;
            let tinha = self.aparelhos.iter().any(|a| a.rota.porta_raiz == porta);
            if !ligado {
                escrever(registro, (estado & MANTER) | 0x00FE_0000);
                if tinha {
                    self.tirar(|a| a.rota.porta_raiz == porta);
                }
            } else if !tinha {
                // Um tempo para o conector assentar, como no boot.
                pausa(2_000_000);
                let antes = self.slots();
                if let Err(e) = self.ligar_porta(porta, achados) {
                    crate::logln!("Aviso: o aparelho USB da porta {porta} não ligou: {e}");
                }
                self.avisar_novos(&antes);
            } else {
                escrever(registro, (estado & MANTER) | 0x00FE_0000);
            }
        }
        let agora = crate::tempo::tiques();
        if agora.wrapping_sub(self.ultima_olhada) < crate::tempo::TIQUES_POR_SEGUNDO {
            return;
        }
        self.ultima_olhada = agora;
        let hubs: Vec<(u8, Rota, u8, bool)> = self
            .aparelhos
            .iter()
            .filter_map(|a| a.hub.map(|(portas, usb3)| (a.slot, a.rota, portas, usb3)))
            .collect();
        for (slot, rota, portas, usb3) in hubs {
            if let Err(e) = self.olhar_hub(slot, &rota, portas, usb3, achados) {
                crate::logln!("Aviso: não consegui ler as portas do hub USB: {e}");
            }
        }
    }

    /// As portas de um hub: liga o que chegou e tira o que saiu.
    fn olhar_hub(
        &mut self,
        slot: u8,
        rota: &Rota,
        portas: u8,
        usb3: bool,
        achados: &mut Achados,
    ) -> Result<(), &'static str> {
        let i = self
            .controles
            .iter()
            .position(|c| c.slot == slot)
            .ok_or("hub sem anel de controle")?;
        let Controle {
            anel: mut controle,
            espaco,
            ..
        } = self.controles.swap_remove(i);
        let mut resultado = Ok(());
        for porta in 1..=portas {
            let estado = match self.estado_da_porta(slot, &mut controle, espaco, porta) {
                Ok(e) => e,
                Err(e) => {
                    resultado = Err(e);
                    break;
                }
            };
            // C_PORT_CONNECTION: algo entrou ou saiu.
            if estado & (1 << 16) == 0 {
                continue;
            }
            let _ = self.controle(
                slot,
                &mut controle,
                pedido(0x23, 1, 16, porta as u16, 0),
                espaco,
            );
            let tinha = self.aparelhos.iter().any(|a| a.atras_de(rota, porta));
            if tinha {
                self.tirar(|a| a.atras_de(rota, porta));
            }
            if estado & 1 == 0 {
                continue;
            }
            pausa(2_000_000);
            let antes = self.slots();
            match self.ligar_porta_do_hub(slot, &mut controle, espaco, rota, porta, usb3) {
                Ok(Some(_)) if rota.profundidade + 1 >= NIVEIS_DE_HUB => {
                    crate::logln!("Aviso: hubs demais em fila; a porta {porta} ficou de fora");
                }
                Ok(Some(filho)) => {
                    if let Err(e) = self.ligar_dispositivo(filho, achados) {
                        crate::logln!(
                            "Aviso: o aparelho USB da porta {porta} do hub não ligou: {e}"
                        );
                    }
                }
                Ok(None) => {}
                Err(e) => crate::logln!("Aviso: a porta {porta} do hub não ligou: {e}"),
            }
            self.avisar_novos(&antes);
        }
        self.controles.push(Controle {
            slot,
            anel: controle,
            espaco,
        });
        resultado
    }

    fn slots(&self) -> Vec<u8> {
        self.aparelhos.iter().map(|a| a.slot).collect()
    }

    /// O diário dos aparelhos que entraram depois de `antes`.
    fn avisar_novos(&self, antes: &[u8]) {
        for a in self.aparelhos.iter().filter(|a| !antes.contains(&a.slot)) {
            crate::logln!("USB: ligado na porta {}: {}", a.porta(), a.descricao());
        }
    }

    /// Tira os aparelhos que saíram: o slot é desligado, e os pontos, os
    /// anéis e os pedidos deles saem das listas.
    fn tirar(&mut self, quais: impl Fn(&Aparelho) -> bool) {
        let saindo: Vec<(u8, String, String, bool)> = self
            .aparelhos
            .iter()
            .filter(|a| quais(a))
            .map(|a| {
                (
                    a.slot,
                    a.porta(),
                    a.descricao(),
                    self.granel.iter().any(|g| g.slot == a.slot)
                        && !self.redes.iter().any(|r| r.slot == a.slot),
                )
            })
            .collect();
        for (slot, porta, descricao, disco) in saindo {
            let _ = self.comando(0, TRB_DESLIGAR_SLOT << 10 | (slot as u32) << 24);
            // SEGURANÇA: a lista dos contextos tem uma entrada por slot.
            unsafe { write_volatile((virtual_(self.dcbaa) as *mut u64).add(slot as usize), 0) };
            self.entradas.retain(|e| e.slot != slot);
            self.granel.retain(|g| g.slot != slot);
            self.controles.retain(|c| c.slot != slot);
            self.redes.retain(|r| r.slot != slot);
            self.aparelhos.retain(|a| a.slot != slot);
            crate::logln!("USB: tirado da porta {porta}: {descricao}");
            if disco {
                crate::logln!(
                    "Aviso: o disco desse aparelho deixa de responder; desmonte antes de tirar"
                );
            }
        }
    }

    /// Marca o que o aparelho do `slot` é.
    fn marcar(&mut self, slot: u8, tipo: String) {
        if let Some(a) = self.aparelhos.iter_mut().find(|a| a.slot == slot) {
            a.tipo = tipo;
        }
    }

    /// Lê um texto (descritor de string) do aparelho, em português... ou em
    /// inglês, que é o que quase todos têm (0x0409).
    fn ler_texto(&mut self, slot: u8, controle: &mut Anel, espaco: u64, indice: u8) -> String {
        if indice == 0
            || self
                .controle(
                    slot,
                    controle,
                    pedido(0x80, 6, 0x0300 | indice as u16, 0x0409, 255),
                    espaco,
                )
                .is_err()
        {
            return String::new();
        }
        let p = virtual_(espaco) as *const u8;
        // SEGURANÇA: o espaço recebeu o descritor (até 255 bytes).
        let tamanho = unsafe { read_volatile(p) } as usize;
        let mut texto = String::new();
        for i in (2..tamanho.min(255).saturating_sub(1)).step_by(2) {
            // SEGURANÇA: a mesma de cima.
            let c = unsafe {
                read_volatile(p.add(i)) as u32 | (read_volatile(p.add(i + 1)) as u32) << 8
            };
            if let Some(c) = char::from_u32(c).filter(|c| !c.is_control()) {
                texto.push(c);
            }
        }
        String::from(texto.trim())
    }

    /// Um relatório de um teclado, mouse ou tela de toque: entrega e pede o
    /// próximo. Um evento de outro ponto é ignorado.
    fn tratar_relatorio(&mut self, e: Evento) {
        if let Some(rede) = self
            .redes
            .iter_mut()
            .find(|r| r.slot == e.slot() && r.ponto == e.ponto())
        {
            if matches!(e.codigo(), SUCESSO | PACOTE_CURTO) {
                let trb = virtual_(e.parametro);
                // SEGURANÇA: o TRB é do anel deste ponto, que o controlador
                // acabou de devolver; o pedaço tem `TAMANHO_PEDIDO_REDE`.
                let pedaco =
                    unsafe { read_volatile(trb) as u64 | (read_volatile(trb.add(1)) as u64) << 32 };
                let faltou = (e.estado & 0xFF_FFFF) as usize;
                let n = TAMANHO_PEDIDO_REDE.saturating_sub(faltou);
                if n > 0 && rede.prontos.len() < MAIOR_FILA_REDE {
                    let origem = virtual_(pedaco) as *const u8;
                    // SEGURANÇA: a mesma de cima.
                    let quadro: Vec<u8> = (0..n)
                        .map(|i| unsafe { read_volatile(origem.add(i)) })
                        .collect();
                    rede.prontos.push_back(quadro);
                }
            }
            rede.pedir();
            let (slot, ponto) = (rede.slot, rede.ponto);
            self.tocar(slot, ponto as u32);
            return;
        }
        {
            let Some(entrada) = self
                .entradas
                .iter_mut()
                .find(|x| x.slot == e.slot() && x.ponto == e.ponto())
            else {
                return;
            };
            let pedido = (e.estado & 0xFF_FFFF) as u64;
            if matches!(e.codigo(), SUCESSO | PACOTE_CURTO) {
                // O TRB diz qual espaço de relatório foi usado.
                let trb = virtual_(e.parametro);
                // SEGURANÇA: o TRB é do anel deste ponto, que o controlador
                // acabou de devolver.
                let espaco =
                    unsafe { read_volatile(trb) as u64 | (read_volatile(trb.add(1)) as u64) << 32 };
                let tamanho_pedido = unsafe { read_volatile(trb.add(2)) } as u64 & 0x1_FFFF;
                let recebidos =
                    tamanho_pedido.saturating_sub(pedido).min(TAMANHO_RELATORIO) as usize;
                let origem = virtual_(espaco) as *const u8;
                let mut dados = [0u8; TAMANHO_RELATORIO as usize];
                for (i, d) in dados.iter_mut().enumerate().take(recebidos) {
                    // SEGURANÇA: o espaço do relatório é deste ponto.
                    *d = unsafe { read_volatile(origem.add(i)) };
                }
                entrada.tipo.relatorio(&dados[..recebidos]);
                entrada.pedir(tamanho_pedido as u32);
            } else {
                entrada.pedir(TAMANHO_RELATORIO as u32);
            }
            let (slot, ponto) = (entrada.slot, entrada.ponto);
            self.tocar(slot, ponto as u32);
        }
    }
}

/// Se a configuração tem uma interface da `classe`.
fn tem_interface(bytes: &[u8], classe: u8) -> bool {
    descritores(bytes).any(|d| d[1] == 4 && d.len() >= 9 && d[5] == classe)
}

/// Os descritores de uma configuração, um a um.
fn descritores(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut i = 0;
    core::iter::from_fn(move || {
        let tamanho = *bytes.get(i)? as usize;
        if tamanho < 2 || i + tamanho > bytes.len() {
            return None;
        }
        let d = &bytes[i..i + tamanho];
        i += tamanho;
        Some(d)
    })
}

/// A interface de armazenamento (classe 8, SCSI, só bulk: "Bulk-Only
/// Transport") e os dois pontos bulk dela.
fn achar_armazenamento(bytes: &[u8]) -> Option<Armazenamento> {
    let mut dentro = false;
    let (mut entrada, mut saida) = (None, None);
    for d in descritores(bytes) {
        match d[1] {
            4 if d.len() >= 9 => {
                if entrada.is_some() && saida.is_some() {
                    break;
                }
                // Classe 8, subclasse 6 (SCSI), protocolo 0x50 (BOT), na
                // configuração principal da interface (alternativa 0).
                dentro = d[3] == 0 && d[5] == 8 && d[6] == 6 && d[7] == 0x50;
                entrada = None;
                saida = None;
            }
            // Ponto bulk (tipo 2): de entrada se o bit 7 do endereço vale 1.
            5 if dentro && d.len() >= 7 && d[3] & 3 == 2 => {
                let pacote = d[4] as u16 | (d[5] as u16) << 8;
                if d[2] & 0x80 != 0 {
                    entrada.get_or_insert((d[2], pacote));
                } else {
                    saida.get_or_insert((d[2], pacote));
                }
            }
            _ => {}
        }
    }
    let ((entrada, pacote_entrada), (saida, pacote_saida)) = (entrada?, saida?);
    dentro.then_some(Armazenamento {
        entrada,
        pacote_entrada,
        saida,
        pacote_saida,
    })
}

/// Uma placa de rede na configuração: a interface de controle (CDC-ECM:
/// classe 2, subclasse 6; CDC-NCM: classe 2, subclasse 0x0D; RNDIS: classe 0xE0, subclasse 1, protocolo 3, ou
/// classe 2, subclasse 2, protocolo 0xFF) e, logo depois, a interface de
/// dados (classe 0x0A) com os dois pontos bulk.
fn achar_rede(bytes: &[u8]) -> Option<InterfaceRede> {
    let mut tipo: Option<(TipoRede, u8)> = None;
    let mut dados: Option<(u8, u8)> = None;
    let (mut entrada, mut saida) = (None, None);
    for d in descritores(bytes) {
        match d[1] {
            4 if d.len() >= 9 => {
                if dados.is_some() && entrada.is_some() && saida.is_some() {
                    break;
                }
                let (numero, alternativa, classe, subclasse, protocolo) =
                    (d[2], d[3], d[5], d[6], d[7]);
                match (classe, subclasse, protocolo) {
                    (2, 6, _) => tipo = Some((TipoRede::Ecm { mac: 0 }, numero)),
                    (2, 0x0D, _) => tipo = Some((TipoRede::Ncm { mac: 0 }, numero)),
                    (0xE0, 1, 3) | (2, 2, 0xFF) => tipo = Some((TipoRede::Rndis, numero)),
                    (0x0A, _, _) if tipo.is_some() => {
                        dados = Some((numero, alternativa));
                        entrada = None;
                        saida = None;
                    }
                    _ => {
                        if dados.is_some() {
                            break;
                        }
                    }
                }
            }
            // O descritor funcional "Ethernet" do CDC: o índice do texto com
            // o MAC.
            0x24 if d.len() >= 4 && d[2] == 0x0F => {
                if let Some((TipoRede::Ecm { mac } | TipoRede::Ncm { mac }, _)) = tipo.as_mut() {
                    *mac = d[3];
                }
            }
            5 if dados.is_some() && d.len() >= 7 && d[3] & 3 == 2 => {
                let pacote = d[4] as u16 | (d[5] as u16) << 8;
                if d[2] & 0x80 != 0 {
                    entrada.get_or_insert((d[2], pacote));
                } else {
                    saida.get_or_insert((d[2], pacote));
                }
            }
            _ => {}
        }
    }
    let (tipo, controle) = tipo?;
    let (dados, alternativa) = dados?;
    let ((entrada, pacote_entrada), (saida, pacote_saida)) = (entrada?, saida?);
    Some(InterfaceRede {
        tipo,
        controle,
        dados,
        alternativa,
        pontos: Armazenamento {
            entrada,
            pacote_entrada,
            saida,
            pacote_saida,
        },
    })
}

/// A primeira interface HID da configuração e o ponto de interrupção de
/// entrada dela.
fn achar_hid(bytes: &[u8]) -> Option<Interface> {
    let mut achada: Option<Interface> = None;
    let mut i = 0;
    while i + 2 <= bytes.len() {
        let tamanho = bytes[i] as usize;
        if tamanho < 2 || i + tamanho > bytes.len() {
            break;
        }
        let d = &bytes[i..i + tamanho];
        match d[1] {
            // Interface: classe 3 (HID).
            4 if tamanho >= 9 => {
                if achada.as_ref().is_some_and(|a| a.ponto != 0) {
                    break;
                }
                achada = (d[5] == 3).then_some(Interface {
                    numero: d[2],
                    subclasse: d[6],
                    protocolo: d[7],
                    tamanho_descritor: 0,
                    ponto: 0,
                    tamanho_pacote: 0,
                    intervalo: 0,
                });
            }
            // Descritor HID: o tamanho do descritor de relatório.
            0x21 if tamanho >= 9 => {
                if let Some(a) = achada.as_mut() {
                    a.tamanho_descritor = d[7] as u16 | (d[8] as u16) << 8;
                }
            }
            // Ponto: de entrada (bit 7) e de interrupção (3).
            5 if tamanho >= 7 => {
                if let Some(a) = achada.as_mut()
                    && a.ponto == 0
                    && d[2] & 0x80 != 0
                    && d[3] & 3 == 3
                {
                    a.ponto = d[2];
                    a.tamanho_pacote = d[4] as u16 | (d[5] as u16) << 8;
                    a.intervalo = d[6];
                }
            }
            _ => {}
        }
        i += tamanho;
    }
    achada.filter(|a| a.ponto != 0)
}

/// Os aparelhos ligados e tirados desde a última vez (do núcleo ocioso).
/// Devolve o que o `drivers` registra: os pendrives e as placas de rede.
pub fn trabalhar() -> Vec<Achados> {
    let mut lista = CONTROLADORES.pegar();
    let mut todos = Vec::new();
    for xhci in lista.iter_mut() {
        let mut achados = Achados::default();
        xhci.trabalhar(&mut achados);
        if !achados.nomes.is_empty() || !achados.discos.is_empty() || !achados.redes.is_empty() {
            todos.push(achados);
        }
    }
    todos
}

/// A lista dos aparelhos USB, para o `/info/usb`.
pub fn listar() -> String {
    let lista = CONTROLADORES.pegar();
    if lista.is_empty() {
        return String::from("Nenhum controlador USB.\n");
    }
    let mut texto = String::from("PORTA    VELOCIDADE     ID         APARELHO\n");
    for xhci in lista.iter() {
        let mut aparelhos: Vec<&Aparelho> = xhci.aparelhos.iter().collect();
        aparelhos.sort_by_key(|a| (a.rota.porta_raiz, a.rota.profundidade, a.rota.caminho));
        for a in aparelhos {
            let porta = if lista.len() > 1 {
                format!("{}-{}", xhci.indice, a.porta())
            } else {
                a.porta()
            };
            texto += &format!(
                "{porta:<8} {:<14} {:04x}:{:04x}  {}\n",
                nome_da_velocidade(a.rota.velocidade),
                a.fabricante,
                a.produto,
                a.descricao()
            );
        }
    }
    texto
}

/// A cada tique do relógio: os relatórios dos dispositivos USB.
pub fn sondar() {
    for xhci in CONTROLADORES.pegar().iter_mut() {
        xhci.sondar();
    }
}
