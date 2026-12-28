//! Placas de rede Realtek RTL8111/8168 e RTL8125 (Etapa 12c): a rede
//! cabeada da maioria das placas-mãe de PC (gigabit e 2,5 gigabit).
//!
//! A Realtek não publica o datasheet desses chips: os registros seguem o
//! driver `r8169` do Linux, que cobre as duas famílias. Cada anel é uma
//! lista de descritores de 16 bytes, alinhada a 256 bytes: a primeira
//! palavra tem o bit "da placa" (OWN), o bit de fim do anel (EOR), os bits de
//! começo e fim de quadro (FS e LS) e o tamanho. Para receber, o Upaon deixa
//! todos os descritores com a placa e olha o OWN; para mandar, preenche o
//! próximo descritor livre, passa para a placa e avisa no registro de envio
//! (que muda de lugar no RTL8125). Sem interrupções: a pilha de rede pergunta
//! a cada tique.
//!
//! Por enquanto, a configuração é a comum a todos os chips: sem as
//! sequências próprias de cada versão nem o firmware do PHY que alguns
//! pedem. O firmware do PC já deixa o PHY ligado. Testado só no papel: o
//! QEMU não imita essas placas.

use alloc::boxed::Box;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use super::pci::Funcao;
use crate::hal::rede::{MAIOR_QUADRO, Placa};
use crate::memoria::{self, fisica};

const FABRICANTE_REALTEK: u16 = 0x10EC;
/// RTL8111/8168 (e as variantes 8161 e 8162).
const MODELOS_8168: &[u16] = &[0x8168, 0x8161, 0x8162];
/// RTL8125 (e a Killer E3000, que é um RTL8125).
const MODELOS_8125: &[u16] = &[0x8125, 0x3000];

// Registros (do `r8169` do Linux).
const MAC: usize = 0x00;
const TX_DESCRITORES: usize = 0x20;
const COMANDO: usize = 0x37;
/// Aviso de envio no RTL8168 (1 byte; o bit 6 é a fila normal).
const ENVIO_8168: usize = 0x38;
/// Interrupções no RTL8168 (16 bits).
const INTERRUPCOES_8168: usize = 0x3C;
/// Interrupções no RTL8125 (32 bits), onde o 8168 tem o aviso de envio.
const INTERRUPCOES_8125: usize = 0x38;
const CONFIG_TX: usize = 0x40;
const CONFIG_RX: usize = 0x44;
const TRAVA_CONFIG: usize = 0x50;
const ESTADO_PHY: usize = 0x6C;
/// Aviso de envio no RTL8125 (16 bits; o bit 0 é a fila normal).
const ENVIO_8125: usize = 0x90;
const MAIOR_RECEBIDO: usize = 0xDA;
const RX_DESCRITORES: usize = 0xE4;
const MAIOR_ENVIADO: usize = 0xEC;

const COMANDO_RESET: u8 = 1 << 4;
const COMANDO_RX: u8 = 1 << 3;
const COMANDO_TX: u8 = 1 << 2;
const DESTRAVAR: u8 = 0xC0;
const TRAVAR: u8 = 0x00;

/// Aceita difusão, multicast e os quadros para o próprio MAC; DMA sem
/// limite de rajada.
const ACEITA: u32 = 0x08 | 0x04 | 0x02;
const RAJADA_RX: u32 = 7 << 8;
/// No RTL8168: sem limiar de FIFO e várias leituras de descritor.
const RX_8168: u32 = 1 << 15 | 1 << 14 | 7 << 13;
/// No RTL8125: o valor padrão de busca de descritores.
const RX_8125: u32 = 8 << 27;
/// Intervalo padrão entre quadros e DMA sem limite de rajada.
const CONFIG_TX_VALOR: u32 = 3 << 24 | 7 << 8;

const OWN: u32 = 1 << 31;
const EOR: u32 = 1 << 30;
const FS: u32 = 1 << 29;
const LS: u32 = 1 << 28;

const DESCRITORES: usize = 32;
const TAMANHO_PEDACO: usize = 2048;
const PAGINAS_PEDACOS: usize = DESCRITORES * TAMANHO_PEDACO / 4096;
/// O maior quadro que a placa entrega, sem o FCS.
const MAIOR_QUADRO_RX: u16 = 1536;

pub fn reconhece(funcao: &Funcao) -> bool {
    funcao.fabricante == FABRICANTE_REALTEK
        && (MODELOS_8168.contains(&funcao.id) || MODELOS_8125.contains(&funcao.id))
}

pub fn nome(funcao: &Funcao) -> &'static str {
    if MODELOS_8125.contains(&funcao.id) {
        "Realtek RTL8125"
    } else {
        "Realtek RTL8111/8168"
    }
}

pub struct PlacaRealtek {
    registros: usize,
    mac: [u8; 6],
    rtl8125: bool,
    /// Página com os dois anéis: o de receber em 0 e o de mandar em 0x800.
    aneis: u64,
    pedacos_recebe: u64,
    pedacos_manda: u64,
    proximo_recebe: usize,
    proximo_manda: usize,
}

pub fn ligar(funcao: &Funcao) -> Result<Box<dyn Placa>, &'static str> {
    // A janela 0 é de portas de E/S; os registros na memória ficam na 2 (ou
    // na 1, em alguns modelos).
    let base = funcao
        .janela(2)
        .or_else(|| funcao.janela(1))
        .or_else(|| funcao.janela(4))
        .ok_or("a placa Realtek não tem a janela de registros")?;
    funcao.ligar();
    let registros = memoria::mapear_dispositivo(base, 0x1000);
    let aneis = fisica::alocar_zerada(1).ok_or("sem memória para a placa de rede")?;
    let pedacos_recebe =
        fisica::alocar_zerada(PAGINAS_PEDACOS).ok_or("sem memória para a placa de rede")?;
    let pedacos_manda =
        fisica::alocar_zerada(PAGINAS_PEDACOS).ok_or("sem memória para a placa de rede")?;
    let mut placa = PlacaRealtek {
        registros,
        mac: [0; 6],
        rtl8125: MODELOS_8125.contains(&funcao.id),
        aneis,
        pedacos_recebe,
        pedacos_manda,
        proximo_recebe: 0,
        proximo_manda: 0,
    };
    placa.iniciar()?;
    Ok(Box::new(placa))
}

impl PlacaRealtek {
    fn ler8(&self, r: usize) -> u8 {
        // SEGURANÇA: registro da placa, mapeado como dispositivo.
        unsafe { read_volatile((self.registros + r) as *const u8) }
    }

    fn escrever8(&self, r: usize, valor: u8) {
        // SEGURANÇA: a mesma de `ler8`.
        unsafe { write_volatile((self.registros + r) as *mut u8, valor) }
    }

    fn escrever16(&self, r: usize, valor: u16) {
        // SEGURANÇA: a mesma de `ler8`.
        unsafe { write_volatile((self.registros + r) as *mut u16, valor) }
    }

    fn escrever32(&self, r: usize, valor: u32) {
        // SEGURANÇA: a mesma de `ler8`.
        unsafe { write_volatile((self.registros + r) as *mut u32, valor) }
    }

    fn descritor(&self, anel: u64, i: usize) -> *mut u32 {
        memoria::fisico_para_virtual(self.aneis + anel + 16 * i as u64) as *mut u32
    }

    /// Entrega o descritor `i` de receber à placa.
    fn devolver(&self, i: usize) {
        let d = self.descritor(0, i);
        let fim = if i == DESCRITORES - 1 { EOR } else { 0 };
        let pedaco = self.pedacos_recebe + (i * TAMANHO_PEDACO) as u64;
        // SEGURANÇA: o descritor é desta placa; o OWN vai por último.
        unsafe {
            write_volatile(d.add(1), 0);
            write_volatile(d.add(2), pedaco as u32);
            write_volatile(d.add(3), (pedaco >> 32) as u32);
            fence(Ordering::SeqCst);
            write_volatile(d, OWN | fim | TAMANHO_PEDACO as u32);
        }
    }

    fn iniciar(&mut self) -> Result<(), &'static str> {
        // Sem interrupções.
        if self.rtl8125 {
            self.escrever32(INTERRUPCOES_8125, 0);
        } else {
            self.escrever16(INTERRUPCOES_8168, 0);
        }
        self.escrever8(COMANDO, COMANDO_RESET);
        let mut pronta = false;
        for _ in 0..10_000_000u64 {
            if self.ler8(COMANDO) & COMANDO_RESET == 0 {
                pronta = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !pronta {
            return Err("a placa não voltou do reinício");
        }
        if self.rtl8125 {
            self.escrever32(INTERRUPCOES_8125, 0);
        } else {
            self.escrever16(INTERRUPCOES_8168, 0);
        }
        for i in 0..6 {
            self.mac[i] = self.ler8(MAC + i);
        }
        if self.mac == [0; 6] || self.mac == [0xFF; 6] {
            return Err("a placa não tem o endereço MAC");
        }

        for i in 0..DESCRITORES {
            self.devolver(i);
        }
        // Mandar: todos livres (sem o OWN), o último com o fim do anel.
        let d = self.descritor(0x800, DESCRITORES - 1);
        // SEGURANÇA: o anel é desta placa, que ainda não o usa.
        unsafe { write_volatile(d, EOR) };

        self.escrever8(TRAVA_CONFIG, DESTRAVAR);
        self.escrever8(MAIOR_ENVIADO, 0x3F);
        self.escrever16(MAIOR_RECEBIDO, MAIOR_QUADRO_RX + 4);
        let manda = self.aneis + 0x800;
        self.escrever32(TX_DESCRITORES, manda as u32);
        self.escrever32(TX_DESCRITORES + 4, (manda >> 32) as u32);
        self.escrever32(RX_DESCRITORES, self.aneis as u32);
        self.escrever32(RX_DESCRITORES + 4, (self.aneis >> 32) as u32);
        self.escrever8(COMANDO, COMANDO_RX | COMANDO_TX);
        let rx = if self.rtl8125 { RX_8125 } else { RX_8168 };
        self.escrever32(CONFIG_RX, rx | RAJADA_RX | ACEITA);
        self.escrever32(CONFIG_TX, CONFIG_TX_VALOR);
        self.escrever8(TRAVA_CONFIG, TRAVAR);
        if self.ler8(ESTADO_PHY) & 0x02 == 0 {
            crate::logln!("Aviso: a placa Realtek está sem cabo de rede (ou o PHY não ligou)");
        }
        Ok(())
    }
}

impl Placa for PlacaRealtek {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }

    fn receber(&mut self, destino: &mut [u8; MAIOR_QUADRO]) -> Option<usize> {
        let i = self.proximo_recebe;
        let d = self.descritor(0, i);
        // SEGURANÇA: o descritor é desta placa; sem o OWN, a placa terminou
        // de escrever nele e no pedaço.
        let estado = unsafe { read_volatile(d) };
        if estado & OWN != 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        self.proximo_recebe = (i + 1) % DESCRITORES;
        // Só quadros inteiros num pedaço (começo e fim), sem erro (bit 21).
        if estado & (FS | LS) != FS | LS || estado & (1 << 21) != 0 {
            self.devolver(i);
            return self.receber(destino);
        }
        // O tamanho inclui o FCS.
        let n = ((estado & 0x3FFF) as usize)
            .saturating_sub(4)
            .min(MAIOR_QUADRO);
        let origem =
            memoria::fisico_para_virtual(self.pedacos_recebe + (i * TAMANHO_PEDACO) as u64);
        // SEGURANÇA: o pedaço tem 2 KiB e `n` cabe nele e em `destino`.
        unsafe { core::ptr::copy_nonoverlapping(origem as *const u8, destino.as_mut_ptr(), n) };
        self.devolver(i);
        Some(n)
    }

    fn pode_enviar(&mut self) -> bool {
        let d = self.descritor(0x800, self.proximo_manda);
        // SEGURANÇA: o descritor é desta placa.
        unsafe { read_volatile(d) & OWN == 0 }
    }

    fn enviar(&mut self, quadro: &[u8]) -> bool {
        if !self.pode_enviar() || quadro.len() > MAIOR_QUADRO {
            return false;
        }
        let i = self.proximo_manda;
        let d = self.descritor(0x800, i);
        let pedaco = self.pedacos_manda + (i * TAMANHO_PEDACO) as u64;
        let destino = memoria::fisico_para_virtual(pedaco);
        // A placa não completa quadros curtos: completa com zeros até 60.
        let tamanho = quadro.len().max(60);
        let fim = if i == DESCRITORES - 1 { EOR } else { 0 };
        // SEGURANÇA: o descritor e o pedaço estão livres (sem o OWN); o OWN
        // vai por último.
        unsafe {
            core::ptr::write_bytes(destino as *mut u8, 0, tamanho);
            core::ptr::copy_nonoverlapping(quadro.as_ptr(), destino as *mut u8, quadro.len());
            write_volatile(d.add(1), 0);
            write_volatile(d.add(2), pedaco as u32);
            write_volatile(d.add(3), (pedaco >> 32) as u32);
            fence(Ordering::SeqCst);
            write_volatile(d, OWN | fim | FS | LS | tamanho as u32);
        }
        fence(Ordering::SeqCst);
        if self.rtl8125 {
            self.escrever16(ENVIO_8125, 1);
        } else {
            self.escrever8(ENVIO_8168, 1 << 6);
        }
        self.proximo_manda = (i + 1) % DESCRITORES;
        true
    }
}
