//! Placa de rede Intel PRO/1000 (e1000, Etapa 11): a placa padrão do
//! VirtualBox (PRO/1000 MT Desktop, 82540EM) e uma das do QEMU
//! (`-nic model=e1000`).
//!
//! A placa tem dois anéis de descritores na memória, um para receber e um
//! para mandar. Cada descritor aponta para um pedaço de 2 KiB. Para
//! receber, o Upaon deixa todos os pedaços com a placa e olha o bit "feito"
//! de cada descritor; para mandar, copia o quadro para o pedaço do próximo
//! descritor livre e avança o fim do anel. Sem interrupções, como o
//! virtio-net: a pilha de rede pergunta a cada tique.

use alloc::boxed::Box;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use super::pci::Funcao;
use crate::hal::rede::{MAIOR_QUADRO, Placa};
use crate::memoria::{self, fisica};

const FABRICANTE_INTEL: u16 = 0x8086;
/// 82540EM (VirtualBox PRO/1000 MT Desktop e QEMU) e 82545EM (VirtualBox
/// PRO/1000 MT Server).
const MODELOS: [u16; 2] = [0x100E, 0x100F];

const CTRL: usize = 0x0000;
const EERD: usize = 0x0014;
const IMC: usize = 0x00D8;
const RCTL: usize = 0x0100;
const TCTL: usize = 0x0400;
const TIPG: usize = 0x0410;
const RDBAL: usize = 0x2800;
const RDBAH: usize = 0x2804;
const RDLEN: usize = 0x2808;
const RDH: usize = 0x2810;
const RDT: usize = 0x2818;
const TDBAL: usize = 0x3800;
const TDBAH: usize = 0x3804;
const TDLEN: usize = 0x3808;
const TDH: usize = 0x3810;
const TDT: usize = 0x3818;
const MTA: usize = 0x5200;
const RAL: usize = 0x5400;
const RAH: usize = 0x5404;

const CTRL_ASDE: u32 = 1 << 5;
const CTRL_SLU: u32 = 1 << 6;
const CTRL_RST: u32 = 1 << 26;
/// Recebe ligado, aceita difusão (broadcast) e tira o FCS do quadro.
const RCTL_VALOR: u32 = 1 << 1 | 1 << 15 | 1 << 26;
/// Manda ligado, completa quadros curtos e os valores padrão de colisão.
const TCTL_VALOR: u32 = 1 << 1 | 1 << 3 | 0x10 << 4 | 0x40 << 12;
/// Intervalo entre quadros recomendado pela Intel para cobre.
const TIPG_VALOR: u32 = 0x0060_200A;

/// Comando do descritor de envio: fim do quadro, placa põe o FCS, avise
/// quando terminar.
const CMD_EOP_IFCS_RS: u8 = 1 | 2 | 8;
/// Status do descritor: feito.
const DD: u8 = 1;

const DESCRITORES: usize = 32;
const TAMANHO_PEDACO: usize = 2048;
const PAGINAS_PEDACOS: usize = DESCRITORES * TAMANHO_PEDACO / 4096;

pub fn reconhece(funcao: &Funcao) -> bool {
    funcao.fabricante == FABRICANTE_INTEL && MODELOS.contains(&funcao.id)
}

pub struct PlacaE1000 {
    registros: usize,
    mac: [u8; 6],
    /// Página com os dois anéis: o de receber em 0 e o de mandar em 0x800.
    aneis: u64,
    pedacos_recebe: u64,
    pedacos_manda: u64,
    proximo_recebe: usize,
    proximo_manda: usize,
}

pub fn ligar(funcao: &Funcao) -> Result<Box<dyn Placa>, &'static str> {
    let base = funcao
        .janela(0)
        .ok_or("a placa e1000 não tem a janela de registros")?;
    funcao.ligar();
    let registros = memoria::mapear_dispositivo(base, 0x20000);
    let aneis = fisica::alocar_zerada(1).ok_or("sem memória para a placa de rede")?;
    let pedacos_recebe =
        fisica::alocar_zerada(PAGINAS_PEDACOS).ok_or("sem memória para a placa de rede")?;
    let pedacos_manda =
        fisica::alocar_zerada(PAGINAS_PEDACOS).ok_or("sem memória para a placa de rede")?;
    let mut placa = PlacaE1000 {
        registros,
        mac: [0; 6],
        aneis,
        pedacos_recebe,
        pedacos_manda,
        proximo_recebe: 0,
        proximo_manda: 0,
    };
    placa.iniciar()?;
    Ok(Box::new(placa))
}

impl PlacaE1000 {
    fn ler(&self, r: usize) -> u32 {
        // SEGURANÇA: registro da placa, mapeado como dispositivo.
        unsafe { read_volatile((self.registros + r) as *const u32) }
    }

    fn escrever(&self, r: usize, valor: u32) {
        // SEGURANÇA: a mesma de `ler`.
        unsafe { write_volatile((self.registros + r) as *mut u32, valor) }
    }

    /// Endereço virtual do descritor `i` do anel de receber (0) ou mandar
    /// (0x800).
    fn descritor(&self, anel: u64, i: usize) -> *mut u8 {
        memoria::fisico_para_virtual(self.aneis + anel + 16 * i as u64) as *mut u8
    }

    fn iniciar(&mut self) -> Result<(), &'static str> {
        self.escrever(IMC, u32::MAX);
        self.escrever(CTRL, self.ler(CTRL) | CTRL_RST);
        let mut pronta = false;
        for _ in 0..10_000_000u64 {
            if self.ler(CTRL) & CTRL_RST == 0 {
                pronta = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !pronta {
            return Err("a placa não voltou do reinício");
        }
        self.escrever(IMC, u32::MAX);
        self.escrever(CTRL, self.ler(CTRL) | CTRL_SLU | CTRL_ASDE);
        self.mac = self.ler_mac();
        for i in 0..128 {
            self.escrever(MTA + 4 * i, 0);
        }

        // Anel de receber: cada descritor com o seu pedaço.
        for i in 0..DESCRITORES {
            let d = self.descritor(0, i);
            let pedaco = self.pedacos_recebe + (i * TAMANHO_PEDACO) as u64;
            // SEGURANÇA: o anel é desta placa, que ainda não o usa.
            unsafe { write_volatile(d as *mut u64, pedaco) };
        }
        self.escrever(RDBAL, self.aneis as u32);
        self.escrever(RDBAH, (self.aneis >> 32) as u32);
        self.escrever(RDLEN, (DESCRITORES * 16) as u32);
        self.escrever(RDH, 0);
        self.escrever(RDT, (DESCRITORES - 1) as u32);
        self.escrever(RCTL, RCTL_VALOR);

        // Anel de mandar: todos livres (bit "feito" ligado).
        for i in 0..DESCRITORES {
            let d = self.descritor(0x800, i);
            let pedaco = self.pedacos_manda + (i * TAMANHO_PEDACO) as u64;
            // SEGURANÇA: a mesma de cima.
            unsafe {
                write_volatile(d as *mut u64, pedaco);
                write_volatile(d.add(12), DD);
            }
        }
        self.escrever(TDBAL, (self.aneis + 0x800) as u32);
        self.escrever(TDBAH, ((self.aneis + 0x800) >> 32) as u32);
        self.escrever(TDLEN, (DESCRITORES * 16) as u32);
        self.escrever(TDH, 0);
        self.escrever(TDT, 0);
        self.escrever(TCTL, TCTL_VALOR);
        self.escrever(TIPG, TIPG_VALOR);
        Ok(())
    }

    /// O MAC que o firmware deixou no primeiro endereço de recepção ou,
    /// sem ele, o da EEPROM.
    fn ler_mac(&self) -> [u8; 6] {
        let (baixo, alto) = (self.ler(RAL), self.ler(RAH));
        if alto & (1 << 31) != 0 && (baixo != 0 || alto & 0xFFFF != 0) {
            let b = baixo.to_le_bytes();
            let a = alto.to_le_bytes();
            return [b[0], b[1], b[2], b[3], a[0], a[1]];
        }
        let mut mac = [0u8; 6];
        for palavra in 0..3 {
            self.escrever(EERD, (palavra as u32) << 8 | 1);
            let mut valor = 0;
            for _ in 0..1_000_000 {
                let v = self.ler(EERD);
                if v & (1 << 4) != 0 {
                    valor = (v >> 16) as u16;
                    break;
                }
                core::hint::spin_loop();
            }
            mac[2 * palavra] = valor as u8;
            mac[2 * palavra + 1] = (valor >> 8) as u8;
        }
        let b = [mac[0], mac[1], mac[2], mac[3]];
        self.escrever(RAL, u32::from_le_bytes(b));
        self.escrever(RAH, mac[4] as u32 | (mac[5] as u32) << 8 | 1 << 31);
        mac
    }
}

impl Placa for PlacaE1000 {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }

    fn receber(&mut self, destino: &mut [u8; MAIOR_QUADRO]) -> Option<usize> {
        let i = self.proximo_recebe;
        let d = self.descritor(0, i);
        // SEGURANÇA: o descritor é desta placa; o bit "feito" diz que a placa
        // terminou de escrever nele e no pedaço.
        let (status, tamanho) = unsafe {
            (
                read_volatile(d.add(12)),
                read_volatile(d.add(8) as *const u16),
            )
        };
        if status & DD == 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (tamanho as usize).min(MAIOR_QUADRO);
        let origem =
            memoria::fisico_para_virtual(self.pedacos_recebe + (i * TAMANHO_PEDACO) as u64);
        // SEGURANÇA: o pedaço tem 2 KiB e `n` cabe nele e em `destino`;
        // depois o descritor volta para a placa.
        unsafe {
            core::ptr::copy_nonoverlapping(origem as *const u8, destino.as_mut_ptr(), n);
            write_volatile(d.add(12), 0);
        }
        fence(Ordering::SeqCst);
        self.escrever(RDT, i as u32);
        self.proximo_recebe = (i + 1) % DESCRITORES;
        Some(n)
    }

    fn pode_enviar(&mut self) -> bool {
        let d = self.descritor(0x800, self.proximo_manda);
        // SEGURANÇA: o descritor é desta placa.
        unsafe { read_volatile(d.add(12)) & DD != 0 }
    }

    fn enviar(&mut self, quadro: &[u8]) -> bool {
        if !self.pode_enviar() || quadro.len() > MAIOR_QUADRO {
            return false;
        }
        let i = self.proximo_manda;
        let d = self.descritor(0x800, i);
        let destino =
            memoria::fisico_para_virtual(self.pedacos_manda + (i * TAMANHO_PEDACO) as u64);
        // SEGURANÇA: o descritor e o pedaço estão livres (bit "feito"); a
        // placa só os lê depois de o fim do anel avançar.
        unsafe {
            core::ptr::copy_nonoverlapping(quadro.as_ptr(), destino as *mut u8, quadro.len());
            write_volatile(d.add(8) as *mut u16, quadro.len() as u16);
            write_volatile(d.add(10), 0);
            write_volatile(d.add(11), CMD_EOP_IFCS_RS);
            write_volatile(d.add(12), 0);
        }
        fence(Ordering::SeqCst);
        self.proximo_manda = (i + 1) % DESCRITORES;
        self.escrever(TDT, self.proximo_manda as u32);
        true
    }
}
