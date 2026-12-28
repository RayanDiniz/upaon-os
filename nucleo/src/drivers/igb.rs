//! Placas de rede Intel I210, I211, I225 e I226 (Etapa 12c): as placas
//! avulsas e de placa-mãe dos PCs de mesa, da família do driver `igb` do
//! Linux (82576, I350, I210 e I211) e do `igc` (I225 e I226). O 82576 é a
//! placa `igb` do QEMU, onde o driver é testado.
//!
//! Como a e1000, a placa tem um anel de descritores para receber e um para
//! mandar, mas nos registros das filas (a fila 0) e com os descritores
//! "avançados": para receber, o descritor tem o endereço do pedaço e, quando
//! a placa termina, ela escreve por cima o estado (bit "feito") e o
//! tamanho; o Upaon põe o endereço de volta ao devolver o descritor. Para
//! mandar, o descritor traz o tamanho, o tipo "dados" e os comandos (fim do
//! quadro, pôr o FCS, avisar no fim). Sem interrupções: a pilha de rede
//! pergunta a cada tique.

use alloc::boxed::Box;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use super::pci::Funcao;
use crate::hal::rede::{MAIOR_QUADRO, Placa};
use crate::memoria::{self, fisica};

const FABRICANTE_INTEL: u16 = 0x8086;
/// 82576 (o `igb` do QEMU), I350, I210 e I211.
const MODELOS_IGB: &[u16] = &[
    0x10C9, 0x10E6, 0x10E7, 0x10E8, 0x1526, 0x150A, 0x1518, 0x150D, // 82576
    0x1521, 0x1522, 0x1523, 0x1524, // I350
    0x1533, 0x1536, 0x1537, 0x1538, 0x157B, 0x157C, // I210
    0x1539, // I211
];
/// I225 e I226 (o `igc` do Linux).
const MODELOS_IGC: &[u16] = &[
    0x15F2, 0x15F3, 0x15F8, 0x3100, 0x0D9F, // I225
    0x125B, 0x125C, 0x125D, 0x3102, // I226
];

const CTRL: usize = 0x0000;
const MDIC: usize = 0x0020;
const IMC: usize = 0x150C;
const EIMC: usize = 0x1528;
const RCTL: usize = 0x0100;
const TCTL: usize = 0x0400;
const RAL: usize = 0x5400;
const RAH: usize = 0x5404;
const MTA: usize = 0x5200;
// A fila 0 de receber e a de mandar.
const RDBAL: usize = 0xC000;
const RDBAH: usize = 0xC004;
const RDLEN: usize = 0xC008;
const SRRCTL: usize = 0xC00C;
const RDH: usize = 0xC010;
const RDT: usize = 0xC018;
const RXDCTL: usize = 0xC028;
const TDBAL: usize = 0xE000;
const TDBAH: usize = 0xE004;
const TDLEN: usize = 0xE008;
const TDH: usize = 0xE010;
const TDT: usize = 0xE018;
const TXDCTL: usize = 0xE028;

const CTRL_SLU: u32 = 1 << 6;
/// O reinício da placa: o "RST" no igb, o "DEV_RST" no igc.
const CTRL_RST: u32 = 1 << 26;
const CTRL_DEV_RST: u32 = 1 << 29;
/// Liga a fila (RXDCTL e TXDCTL).
const FILA_LIGADA: u32 = 1 << 25;
/// Recebe ligado, aceita difusão e tira o FCS do quadro.
const RCTL_VALOR: u32 = 1 << 1 | 1 << 15 | 1 << 26;
/// Manda ligado, completa quadros curtos, os valores de colisão e reenvia
/// em colisão tardia.
const TCTL_VALOR: u32 = 1 << 1 | 1 << 3 | 0x0F << 4 | 0x3F << 12 | 1 << 24;
/// Pedaços de 2 KiB (em KiB) e descritores avançados de um pedaço.
const SRRCTL_VALOR: u32 = 2 | 1 << 25;

/// Descritor de mandar: tipo "dados" (3), fim do quadro, pôr o FCS, avisar
/// no fim e formato avançado.
const MANDAR: u32 = 3 << 20 | 1 << 24 | 1 << 25 | 1 << 27 | 1 << 29;
/// Bit "feito", na palavra de estado dos dois descritores.
const FEITO: u32 = 1;

const DESCRITORES: usize = 32;
const TAMANHO_PEDACO: usize = 2048;
const PAGINAS_PEDACOS: usize = DESCRITORES * TAMANHO_PEDACO / 4096;

pub fn reconhece(funcao: &Funcao) -> bool {
    funcao.fabricante == FABRICANTE_INTEL
        && (MODELOS_IGB.contains(&funcao.id) || MODELOS_IGC.contains(&funcao.id))
}

/// O nome da placa, para o aviso do boot.
pub fn nome(funcao: &Funcao) -> &'static str {
    match funcao.id {
        0x10C9..=0x10E8 | 0x1526 | 0x150A | 0x1518 | 0x150D => "Intel 82576",
        0x1521..=0x1524 => "Intel I350",
        0x1539 => "Intel I211",
        id if MODELOS_IGC.contains(&id) => "Intel I225/I226",
        _ => "Intel I210",
    }
}

pub struct PlacaIgb {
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
        .ok_or("a placa de rede não tem a janela de registros")?;
    funcao.ligar();
    let registros = memoria::mapear_dispositivo(base, 0x20000);
    let aneis = fisica::alocar_zerada(1).ok_or("sem memória para a placa de rede")?;
    let pedacos_recebe =
        fisica::alocar_zerada(PAGINAS_PEDACOS).ok_or("sem memória para a placa de rede")?;
    let pedacos_manda =
        fisica::alocar_zerada(PAGINAS_PEDACOS).ok_or("sem memória para a placa de rede")?;
    let mut placa = PlacaIgb {
        registros,
        mac: [0; 6],
        aneis,
        pedacos_recebe,
        pedacos_manda,
        proximo_recebe: 0,
        proximo_manda: 0,
    };
    placa.iniciar(MODELOS_IGC.contains(&funcao.id))?;
    Ok(Box::new(placa))
}

impl PlacaIgb {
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
    fn descritor(&self, anel: u64, i: usize) -> *mut u32 {
        memoria::fisico_para_virtual(self.aneis + anel + 16 * i as u64) as *mut u32
    }

    fn pedaco_recebe(&self, i: usize) -> u64 {
        self.pedacos_recebe + (i * TAMANHO_PEDACO) as u64
    }

    /// Entrega o descritor `i` de receber à placa, com o endereço do pedaço.
    fn devolver(&self, i: usize) {
        let d = self.descritor(0, i);
        // SEGURANÇA: o descritor é desta placa; a placa escreveu o estado
        // por cima do endereço, que volta aqui.
        unsafe {
            write_volatile(d as *mut u64, self.pedaco_recebe(i));
            write_volatile(d.add(2) as *mut u64, 0);
        }
    }

    /// Escreve um registro do PHY pelo MDIC.
    fn escrever_phy(&self, registro: u32, valor: u16) {
        // Dados, registro, PHY 1 e a operação de escrita (01).
        self.escrever(MDIC, valor as u32 | registro << 16 | 1 << 21 | 1 << 26);
        let _ = self.esperar(|p| p.ler(MDIC) & (1 << 28) != 0);
    }

    fn esperar(&self, condicao: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..10_000_000u64 {
            if condicao(self) {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn iniciar(&mut self, igc: bool) -> Result<(), &'static str> {
        self.escrever(IMC, u32::MAX);
        self.escrever(EIMC, u32::MAX);
        let reinicio = if igc { CTRL_DEV_RST } else { CTRL_RST };
        self.escrever(CTRL, self.ler(CTRL) | reinicio);
        for _ in 0..2_000_000 {
            core::hint::spin_loop();
        }
        if !self.esperar(|p| p.ler(CTRL) & reinicio == 0) {
            return Err("a placa não voltou do reinício");
        }
        self.escrever(IMC, u32::MAX);
        self.escrever(EIMC, u32::MAX);
        self.escrever(CTRL, self.ler(CTRL) | CTRL_SLU);
        // O reinício derruba o link: pede ao PHY (endereço 1) para negociar
        // de novo, com a negociação ligada, o "recomeçar", duplex completo e
        // 1000 Mb/s. A pilha de rede tenta o DHCP de novo até o link subir.
        self.escrever_phy(0, 0x1000 | 0x0200 | 0x0100 | 0x0040);

        // O MAC que a placa leu da memória dela no primeiro endereço.
        let (baixo, alto) = (self.ler(RAL), self.ler(RAH));
        if alto & (1 << 31) == 0 || (baixo == 0 && alto & 0xFFFF == 0) {
            return Err("a placa não tem o endereço MAC");
        }
        let (b, a) = (baixo.to_le_bytes(), alto.to_le_bytes());
        self.mac = [b[0], b[1], b[2], b[3], a[0], a[1]];
        for i in 0..128 {
            self.escrever(MTA + 4 * i, 0);
        }

        // Receber: a fila 0, com os pedaços de 2 KiB.
        self.escrever(RCTL, 0);
        for i in 0..DESCRITORES {
            self.devolver(i);
        }
        self.escrever(RDBAL, self.aneis as u32);
        self.escrever(RDBAH, (self.aneis >> 32) as u32);
        self.escrever(RDLEN, (DESCRITORES * 16) as u32);
        self.escrever(SRRCTL, SRRCTL_VALOR);
        self.escrever(RDH, 0);
        self.escrever(RDT, 0);
        self.escrever(RXDCTL, self.ler(RXDCTL) | FILA_LIGADA);
        if !self.esperar(|p| p.ler(RXDCTL) & FILA_LIGADA != 0) {
            return Err("a fila de receber não ligou");
        }
        self.escrever(RDT, (DESCRITORES - 1) as u32);
        self.escrever(RCTL, RCTL_VALOR);

        // Mandar: todos os descritores livres (bit "feito" ligado).
        for i in 0..DESCRITORES {
            let d = self.descritor(0x800, i);
            // SEGURANÇA: o anel é desta placa, que ainda não o usa.
            unsafe {
                write_volatile(d as *mut u64, 0);
                write_volatile(d.add(2), 0);
                write_volatile(d.add(3), FEITO);
            }
        }
        self.escrever(TCTL, TCTL_VALOR);
        self.escrever(TDBAL, (self.aneis + 0x800) as u32);
        self.escrever(TDBAH, ((self.aneis + 0x800) >> 32) as u32);
        self.escrever(TDLEN, (DESCRITORES * 16) as u32);
        self.escrever(TDH, 0);
        self.escrever(TDT, 0);
        self.escrever(TXDCTL, self.ler(TXDCTL) | FILA_LIGADA);
        if !self.esperar(|p| p.ler(TXDCTL) & FILA_LIGADA != 0) {
            return Err("a fila de mandar não ligou");
        }
        Ok(())
    }
}

impl Placa for PlacaIgb {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }

    fn receber(&mut self, destino: &mut [u8; MAIOR_QUADRO]) -> Option<usize> {
        let i = self.proximo_recebe;
        let d = self.descritor(0, i);
        // SEGURANÇA: o descritor é desta placa; o bit "feito" diz que a placa
        // terminou de escrever nele e no pedaço.
        let (estado, tamanho) =
            unsafe { (read_volatile(d.add(2)), read_volatile(d.add(3)) as u16) };
        if estado & FEITO == 0 {
            return None;
        }
        fence(Ordering::SeqCst);
        let n = (tamanho as usize).min(MAIOR_QUADRO);
        let origem = memoria::fisico_para_virtual(self.pedaco_recebe(i));
        // SEGURANÇA: o pedaço tem 2 KiB e `n` cabe nele e em `destino`.
        unsafe { core::ptr::copy_nonoverlapping(origem as *const u8, destino.as_mut_ptr(), n) };
        self.devolver(i);
        fence(Ordering::SeqCst);
        self.escrever(RDT, i as u32);
        self.proximo_recebe = (i + 1) % DESCRITORES;
        Some(n)
    }

    fn pode_enviar(&mut self) -> bool {
        let d = self.descritor(0x800, self.proximo_manda);
        // SEGURANÇA: o descritor é desta placa.
        unsafe { read_volatile(d.add(3)) & FEITO != 0 }
    }

    fn enviar(&mut self, quadro: &[u8]) -> bool {
        if !self.pode_enviar() || quadro.len() > MAIOR_QUADRO {
            return false;
        }
        let i = self.proximo_manda;
        let d = self.descritor(0x800, i);
        let pedaco = self.pedacos_manda + (i * TAMANHO_PEDACO) as u64;
        let destino = memoria::fisico_para_virtual(pedaco);
        let tamanho = quadro.len() as u32;
        // SEGURANÇA: o descritor e o pedaço estão livres (bit "feito"); a
        // placa só os lê depois de o fim do anel avançar.
        unsafe {
            core::ptr::copy_nonoverlapping(quadro.as_ptr(), destino as *mut u8, quadro.len());
            write_volatile(d as *mut u64, pedaco);
            write_volatile(d.add(2), MANDAR | tamanho);
            write_volatile(d.add(3), tamanho << 14);
        }
        fence(Ordering::SeqCst);
        self.proximo_manda = (i + 1) % DESCRITORES;
        self.escrever(TDT, self.proximo_manda as u32);
        true
    }
}
