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
//! Por enquanto: só dispositivos ligados direto nas portas do controlador
//! (sem hubs USB) e só HID. Pendrives e outros tipos vêm depois.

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
const EVENTO_TRANSFERENCIA: u32 = 32;
const EVENTO_COMANDO: u32 = 33;

const SUCESSO: u32 = 1;
const PACOTE_CURTO: u32 = 13;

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

pub struct Xhci {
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
}

static CONTROLADORES: Trava<Vec<Xhci>> = Trava::new(Vec::new());

/// Liga o controlador e os dispositivos HID que estiverem nas portas.
/// Devolve os nomes dos dispositivos.
pub fn ligar(funcao: &Funcao) -> Result<Vec<&'static str>, &'static str> {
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
    };
    // Dá tempo para as portas perceberem o que está ligado.
    pausa(5_000_000);
    let mut nomes = Vec::new();
    for porta in 1..=portas {
        match xhci.ligar_porta(porta as u8) {
            Ok(Some(nome)) => nomes.push(nome),
            Ok(None) => {}
            Err(e) => crate::logln!("Aviso: o dispositivo USB da porta {porta} não ligou: {e}"),
        }
    }
    CONTROLADORES.pegar().push(xhci);
    Ok(nomes)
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

    /// Espera um evento do `tipo` (ignora os outros, como os de porta).
    fn esperar_evento(&mut self, tipo: u32) -> Result<Evento, &'static str> {
        for _ in 0..20_000_000u64 {
            if let Some(e) = self.proximo_evento() {
                if e.tipo() == tipo {
                    return Ok(e);
                }
            }
            core::hint::spin_loop();
        }
        Err("o controlador USB não respondeu")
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

    fn ligar_porta(&mut self, porta: u8) -> Result<Option<&'static str>, &'static str> {
        let registro = self.operacionais + 0x400 + 0x10 * (porta as usize - 1);
        // Bits que se limpam escrevendo 1 e o "porta ligada" (PED), que não
        // pode ser escrito com 1: ficam de fora ao mexer no registro.
        const MANTER: u32 = !(0x00FE_0000 | 1 << 1);
        let estado = ler(registro);
        if estado & 1 == 0 {
            return Ok(None); // nada ligado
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

        let slot = self.comando(0, TRB_LIGAR_SLOT << 10)?.slot();
        let saida = pagina()?;
        let entrada = pagina()?;
        // SEGURANÇA: a lista dos contextos tem uma entrada por slot.
        unsafe { write_volatile((virtual_(self.dcbaa) as *mut u64).add(slot as usize), saida) };

        let pacote = match velocidade {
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
            let s = self.contexto(entrada, 1, 0);
            write_volatile(s, velocidade << 20 | 1 << 27);
            write_volatile(s.add(1), (porta as u32) << 16);
            let p = self.contexto(entrada, 1, 1);
            write_volatile(p.add(1), 3 << 1 | 4 << 3 | (pacote as u32) << 16);
            write_volatile(p.add(2), controle.fisico as u32 | 1);
            write_volatile(p.add(3), (controle.fisico >> 32) as u32);
            write_volatile(p.add(4), 8);
        }
        self.comando(entrada, TRB_ENDERECO << 10 | (slot as u32) << 24)?;

        let espaco = pagina()?;
        // Os 8 primeiros bytes do descritor do dispositivo: o tamanho do
        // pacote do ponto 0.
        self.controle(
            slot,
            &mut controle,
            Pedido {
                tipo: 0x80,
                pedido: 6,
                valor: 0x0100,
                indice: 0,
                tamanho: 8,
            },
            espaco,
        )?;
        // SEGURANÇA: o espaço tem uma página e recebeu o descritor.
        let pacote_real = unsafe { read_volatile((virtual_(espaco) as *const u8).add(7)) } as u32;
        if velocidade < 3 && pacote_real != 0 && pacote_real != pacote {
            // SEGURANÇA: as mesmas do contexto de entrada acima.
            unsafe {
                write_volatile(virtual_(entrada).add(1), 0b10);
                let p = self.contexto(entrada, 1, 1);
                let antes = read_volatile(p.add(1)) & 0xFFFF;
                write_volatile(p.add(1), antes | pacote_real << 16);
            }
            self.comando(entrada, TRB_AVALIAR << 10 | (slot as u32) << 24)?;
        }

        // A configuração: o cabeçalho (9 bytes) e depois inteira.
        self.controle(
            slot,
            &mut controle,
            Pedido {
                tipo: 0x80,
                pedido: 6,
                valor: 0x0200,
                indice: 0,
                tamanho: 9,
            },
            espaco,
        )?;
        let config = virtual_(espaco) as *const u8;
        // SEGURANÇA: o espaço recebeu o cabeçalho da configuração.
        let total = unsafe {
            read_volatile(config.add(2)) as u16 | (read_volatile(config.add(3)) as u16) << 8
        }
        .min(TAMANHO_PAGINA as u16);
        self.controle(
            slot,
            &mut controle,
            Pedido {
                tipo: 0x80,
                pedido: 6,
                valor: 0x0200,
                indice: 0,
                tamanho: total,
            },
            espaco,
        )?;
        // SEGURANÇA: a configuração inteira (até uma página) está no espaço.
        let bytes: Vec<u8> = (0..total as usize)
            .map(|i| unsafe { read_volatile(config.add(i)) })
            .collect();
        let valor_configuracao = bytes.get(5).copied().unwrap_or(1);
        let Some(interface) = achar_hid(&bytes) else {
            return Ok(None); // não é HID: fica para depois
        };
        self.controle(
            slot,
            &mut controle,
            Pedido {
                tipo: 0x00,
                pedido: 9,
                valor: valor_configuracao as u16,
                indice: 0,
                tamanho: 0,
            },
            espaco,
        )?;

        let boot = interface.subclasse == 1 && matches!(interface.protocolo, 1 | 2);
        let mut tipo = if boot && interface.protocolo == 1 {
            hid::Tipo::teclado()
        } else if boot {
            hid::Tipo::mouse()
        } else {
            hid::Tipo::mouse() // trocado abaixo, se o descritor tiver x e y absolutos
        };
        let (indice, numero) = (interface.numero as u16, interface.numero);
        if boot {
            // SET_PROTOCOL(boot) e SET_IDLE(0): relatórios de formato fixo,
            // só quando algo muda.
            self.controle(
                slot,
                &mut controle,
                Pedido {
                    tipo: 0x21,
                    pedido: 0x0B,
                    valor: 0,
                    indice,
                    tamanho: 0,
                },
                espaco,
            )?;
            let _ = self.controle(
                slot,
                &mut controle,
                Pedido {
                    tipo: 0x21,
                    pedido: 0x0A,
                    valor: 0,
                    indice,
                    tamanho: 0,
                },
                espaco,
            );
        } else {
            let tamanho = interface.tamanho_descritor.min(TAMANHO_PAGINA as u16);
            self.controle(
                slot,
                &mut controle,
                Pedido {
                    tipo: 0x81,
                    pedido: 6,
                    valor: 0x2200,
                    indice,
                    tamanho,
                },
                espaco,
            )?;
            // SEGURANÇA: o descritor de relatório está no espaço.
            let descritor: Vec<u8> = (0..tamanho as usize)
                .map(|i| unsafe { read_volatile(config.add(i)) })
                .collect();
            match hid::ler_descritor(&descritor) {
                Some(formato) => tipo = hid::Tipo::toque(formato),
                None => return Ok(None),
            }
        }
        let _ = numero;

        // Liga o ponto de interrupção de entrada (DCI = 2 x número + 1).
        let ponto = (interface.ponto & 0xF) * 2 + 1;
        let anel = Anel::novo()?;
        let intervalo = match velocidade {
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
            let s = self.contexto(entrada, 1, 0);
            write_volatile(s, velocidade << 20 | (ponto as u32) << 27);
            write_volatile(s.add(1), (porta as u32) << 16);
            let p = self.contexto(entrada, 1, ponto as usize);
            write_volatile(p, intervalo << 16);
            write_volatile(p.add(1), 3 << 1 | 7 << 3 | tamanho_pacote << 16);
            write_volatile(p.add(2), anel.fisico as u32 | 1);
            write_volatile(p.add(3), (anel.fisico >> 32) as u32);
            write_volatile(p.add(4), tamanho_pacote | tamanho_pacote << 16);
        }
        self.comando(entrada, TRB_CONFIGURAR_PONTO << 10 | (slot as u32) << 24)?;

        let nome = tipo.nome();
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
        Ok(Some(nome))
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
        loop {
            let e = self.esperar_evento(EVENTO_TRANSFERENCIA)?;
            if e.slot() != slot {
                continue;
            }
            return match e.codigo() {
                SUCESSO | PACOTE_CURTO => Ok(()),
                _ => Err("o dispositivo USB recusou um pedido"),
            };
        }
    }

    /// A cada tique: os relatórios que chegaram.
    fn sondar(&mut self) {
        while let Some(e) = self.proximo_evento() {
            if e.tipo() != EVENTO_TRANSFERENCIA {
                continue;
            }
            let Some(entrada) = self
                .entradas
                .iter_mut()
                .find(|x| x.slot == e.slot() && x.ponto == e.ponto())
            else {
                continue;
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
                if let Some(a) = achada.as_mut() {
                    if a.ponto == 0 && d[2] & 0x80 != 0 && d[3] & 3 == 3 {
                        a.ponto = d[2];
                        a.tamanho_pacote = d[4] as u16 | (d[5] as u16) << 8;
                        a.intervalo = d[6];
                    }
                }
            }
            _ => {}
        }
        i += tamanho;
    }
    achada.filter(|a| a.ponto != 0)
}

/// A cada tique do relógio: os relatórios dos dispositivos USB.
pub fn sondar() {
    for xhci in CONTROLADORES.pegar().iter_mut() {
        xhci.sondar();
    }
}
