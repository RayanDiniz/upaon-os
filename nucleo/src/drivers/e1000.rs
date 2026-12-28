//! Placa de rede Intel PRO/1000 (e1000, Etapa 11): a placa padrão do
//! VirtualBox (PRO/1000 MT Desktop, 82540EM) e uma das do QEMU
//! (`-nic model=e1000`).
//!
//! Na Etapa 12c, a mesma família nos PCs (a do driver `e1000e` do Linux):
//! o 82574L (o `e1000e` do QEMU) e as placas ligadas ao chipset das
//! placas-mãe Intel, 82579, I217, I218 e I219. Elas aceitam os mesmos
//! descritores e registros. Nas do chipset, o Upaon não reinicia a placa:
//! o reinício delas mexe no PHY e pede uma sequência própria, e o firmware
//! já deixa a placa pronta. O MAC vem do que o firmware deixou no primeiro
//! endereço de recepção.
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
/// 82574L e 82574LA (o `e1000e` do QEMU) e 82583V: placas avulsas da
/// família nova, que se reiniciam como as antigas.
const MODELOS_82574: [u16; 3] = [0x10D3, 0x10F6, 0x150C];
/// As placas do chipset Intel (PCH), na lista do `e1000e` do Linux: 82577,
/// 82578, 82579, I217, I218 e as gerações do I219.
const MODELOS_CHIPSET: &[u16] = &[
    0x10EA, 0x10EB, 0x10EF, 0x10F0, // 82577 e 82578
    0x1502, 0x1503, // 82579
    0x153A, 0x153B, // I217
    0x155A, 0x1559, 0x15A0, 0x15A1, 0x15A2, 0x15A3, // I218
    0x156F, 0x1570, 0x15B7, 0x15B8, 0x15B9, 0x15D7, 0x15D8, 0x15E3, 0x15D6, // I219 (1 a 5)
    0x15BD, 0x15BE, 0x15BB, 0x15BC, 0x15DF, 0x15E0, 0x15E1, 0x15E2, // I219 (6 a 9)
    0x0D4E, 0x0D4F, 0x0D4C, 0x0D4D, 0x0D53, 0x0D55, // I219 (10 a 12)
    0x15FB, 0x15FC, 0x15F9, 0x15FA, 0x15F4, 0x15F5, // I219 (13 a 15)
    0x1A1E, 0x1A1F, 0x1A1C, 0x1A1D, // I219 (16 e 17)
    0x550A, 0x550B, 0x550C, 0x550D, 0x550E, 0x550F, 0x5510, 0x5511, // I219 (18 a 21)
    0x0DC5, 0x0DC6, 0x0DC7, 0x0DC8, // I219 (22 e 23)
];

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
    funcao.fabricante == FABRICANTE_INTEL
        && (MODELOS.contains(&funcao.id)
            || MODELOS_82574.contains(&funcao.id)
            || MODELOS_CHIPSET.contains(&funcao.id))
}

/// O nome da placa, para o aviso do boot.
pub fn nome(funcao: &Funcao) -> &'static str {
    if MODELOS_82574.contains(&funcao.id) {
        "Intel 82574"
    } else if MODELOS_CHIPSET.contains(&funcao.id) {
        "Intel do chipset (I219 e parecidas)"
    } else {
        "Intel PRO/1000"
    }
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
    /// Placa do chipset: sem reinício e sem a EEPROM.
    chipset: bool,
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
        chipset: MODELOS_CHIPSET.contains(&funcao.id),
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
        if self.chipset {
            // Sem reinício: só para de receber e de mandar antes de trocar
            // os anéis.
            self.escrever(RCTL, 0);
            self.escrever(TCTL, 0);
            for _ in 0..1_000_000 {
                core::hint::spin_loop();
            }
        } else {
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
        }
        self.escrever(IMC, u32::MAX);
        self.escrever(CTRL, self.ler(CTRL) | CTRL_SLU | CTRL_ASDE);
        self.mac = self.ler_mac();
        if self.mac == [0; 6] {
            return Err("a placa não tem o endereço MAC");
        }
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
        if self.chipset {
            // A memória das placas do chipset é o flash da placa-mãe, que o
            // firmware lê: sem o MAC no registro, não há o que fazer.
            return [0; 6];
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
