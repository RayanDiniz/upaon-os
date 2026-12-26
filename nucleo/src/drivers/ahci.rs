//! Discos SATA pelo controlador AHCI (Etapa 11): o disco dos PCs, do
//! VirtualBox (o controlador SATA padrão dele) e do QEMU `q35`.
//!
//! O controlador tem até 32 portas, cada uma com uma lista de 32 comandos.
//! O Upaon usa um comando de cada vez por disco, como no virtio-blk: monta
//! o comando ATA (`READ DMA EXT`, `WRITE DMA EXT`, `FLUSH CACHE EXT`) numa
//! tabela, aponta para um espaço de troca de 64 KiB e espera o controlador
//! terminar, olhando o registro de comandos (sem interrupções, por
//! enquanto).
//!
//! As portas com leitor de CD/DVD (ATAPI) ficam de fora: o Upaon liga pela
//! imagem que o firmware já leu.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use super::pci::Funcao;
use crate::hal::armazenamento::{Disco, ErroDisco, TAMANHO_SETOR};
use crate::memoria::{self, TAMANHO_PAGINA, fisica};
use crate::trava::Trava;

/// Classe PCI 01 (armazenamento), subclasse 06 (SATA), interface 01 (AHCI).
const CLASSE_AHCI: u32 = 0x01_06_01;

// Registros do controlador (HBA).
const CAP: usize = 0x00;
const GHC: usize = 0x04;
const PI: usize = 0x0C;
/// GHC: o controlador fala AHCI (e não o modo antigo, IDE).
const GHC_AHCI: u32 = 1 << 31;

// Registros de cada porta, a partir de 0x100 + 0x80 * porta.
const P_CLB: usize = 0x00;
const P_FB: usize = 0x08;
const P_IS: usize = 0x10;
const P_IE: usize = 0x14;
const P_CMD: usize = 0x18;
const P_TFD: usize = 0x20;
const P_SIG: usize = 0x24;
const P_SSTS: usize = 0x28;
const P_SERR: usize = 0x30;
const P_CI: usize = 0x38;

const CMD_ST: u32 = 1 << 0;
const CMD_FRE: u32 = 1 << 4;
const CMD_FR: u32 = 1 << 14;
const CMD_CR: u32 = 1 << 15;
/// IS: o disco respondeu com erro.
const IS_TFES: u32 = 1 << 30;
const TFD_OCUPADO: u32 = 0x80 | 0x08; // BSY e DRQ

/// Assinatura de um disco SATA comum (a de um leitor ATAPI é 0xEB140101).
const ASSINATURA_DISCO: u32 = 0x0000_0101;

const ATA_IDENTIFICAR: u8 = 0xEC;
const ATA_LER: u8 = 0x25;
const ATA_ESCREVER: u8 = 0x35;
const ATA_DESCARREGAR: u8 = 0xEA;

/// Espaço de troca: 64 KiB por comando, como no virtio-blk.
const PAGINAS_DADOS: usize = 16;
const MAXIMO_POR_PEDIDO: usize = PAGINAS_DADOS * TAMANHO_PAGINA as usize;

pub fn reconhece(funcao: &Funcao) -> bool {
    funcao.ler32(0x08) >> 8 == CLASSE_AHCI
}

/// Uma porta do controlador, com as páginas de comando dela.
struct Porta {
    registros: usize,
    /// Página com a lista de comandos (1 KiB) e, a partir de 0x400, a área
    /// em que o disco escreve as respostas (256 bytes).
    lista: u64,
    /// Página com a tabela do comando 0: o comando ATA e, a partir de
    /// 0x80, a lista de pedaços de memória (um só, o espaço de troca).
    tabela: u64,
    dados: u64,
}

pub struct DiscoSata {
    setores: u64,
    porta: Trava<Porta>,
}

/// Liga o controlador e devolve os discos SATA que achou.
pub fn ligar(funcao: &Funcao) -> Result<Vec<Arc<dyn Disco>>, &'static str> {
    let base = funcao
        .janela(5)
        .ok_or("o controlador AHCI não tem a janela de registros")?;
    funcao.ligar();
    let hba = memoria::mapear_dispositivo(base, 0x1100);
    let ler = |r: usize| -> u32 {
        // SEGURANÇA: registro do controlador, mapeado como dispositivo.
        unsafe { read_volatile((hba + r) as *const u32) }
    };
    // SEGURANÇA: a mesma de `ler`.
    unsafe { write_volatile((hba + GHC) as *mut u32, ler(GHC) | GHC_AHCI) };
    let portas = ler(PI);
    let _ = ler(CAP);
    let mut discos: Vec<Arc<dyn Disco>> = Vec::new();
    for i in 0..32 {
        if portas & (1 << i) == 0 {
            continue;
        }
        let registros = hba + 0x100 + 0x80 * i;
        // SEGURANÇA: a mesma de `ler`, numa porta que o controlador tem.
        let (ssts, sig) = unsafe {
            (
                read_volatile((registros + P_SSTS) as *const u32),
                read_volatile((registros + P_SIG) as *const u32),
            )
        };
        // Dispositivo presente e comunicação estabelecida, e é um disco.
        if ssts & 0xF != 3 || sig != ASSINATURA_DISCO {
            continue;
        }
        match DiscoSata::novo(registros) {
            Ok(disco) => discos.push(Arc::new(disco)),
            Err(e) => crate::logln!("Aviso: o disco SATA da porta {i} não ligou: {e}"),
        }
    }
    Ok(discos)
}

impl Porta {
    fn ler(&self, r: usize) -> u32 {
        // SEGURANÇA: registro desta porta, mapeado como dispositivo.
        unsafe { read_volatile((self.registros + r) as *const u32) }
    }

    fn escrever(&self, r: usize, valor: u32) {
        // SEGURANÇA: a mesma de `ler`.
        unsafe { write_volatile((self.registros + r) as *mut u32, valor) }
    }

    /// Espera `condicao` ficar verdadeira, com um limite.
    fn esperar(&self, condicao: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..50_000_000u64 {
            if condicao(self) {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }

    /// Manda um comando ATA com `bytes` bytes no espaço de troca e espera.
    fn comando(
        &mut self,
        ata: u8,
        setor: u64,
        bytes: usize,
        escrita: bool,
    ) -> Result<(), ErroDisco> {
        if !self.esperar(|p| p.ler(P_TFD) & TFD_OCUPADO == 0) {
            return Err(ErroDisco::SemResposta);
        }
        let tabela = memoria::fisico_para_virtual(self.tabela) as *mut u8;
        let lista = memoria::fisico_para_virtual(self.lista) as *mut u32;
        let setores = (bytes / TAMANHO_SETOR) as u16;
        // SEGURANÇA: as páginas da lista e da tabela são desta porta e estão
        // no mapa direto; o controlador só as lê depois do aviso em CI.
        unsafe {
            core::ptr::write_bytes(tabela, 0, 0x90);
            // FIS "do computador para o disco" (tipo 0x27), com o comando.
            let fis = [
                0x27,
                0x80,
                ata,
                0,
                setor as u8,
                (setor >> 8) as u8,
                (setor >> 16) as u8,
                1 << 6, // endereço LBA
                (setor >> 24) as u8,
                (setor >> 32) as u8,
                (setor >> 40) as u8,
                0,
                setores as u8,
                (setores >> 8) as u8,
                0,
                0,
            ];
            core::ptr::copy_nonoverlapping(fis.as_ptr(), tabela, fis.len());
            // O pedaço de memória: endereço e tamanho menos 1.
            let pedaco = tabela.add(0x80) as *mut u32;
            write_volatile(pedaco, self.dados as u32);
            write_volatile(pedaco.add(1), (self.dados >> 32) as u32);
            write_volatile(pedaco.add(3), (bytes.max(2) - 1) as u32);
            // Cabeçalho do comando 0: tamanho do FIS (5 palavras), se
            // escreve no disco e quantos pedaços.
            let pedacos = if bytes == 0 { 0 } else { 1 };
            write_volatile(lista, 5 | (escrita as u32) << 6 | pedacos << 16);
            write_volatile(lista.add(1), 0);
            write_volatile(lista.add(2), self.tabela as u32);
            write_volatile(lista.add(3), (self.tabela >> 32) as u32);
        }
        fence(Ordering::SeqCst);
        self.escrever(P_IS, u32::MAX);
        self.escrever(P_CI, 1);
        let terminou = self.esperar(|p| p.ler(P_CI) & 1 == 0 || p.ler(P_IS) & IS_TFES != 0);
        fence(Ordering::SeqCst);
        if self.ler(P_IS) & IS_TFES != 0 {
            return Err(ErroDisco::Falhou);
        }
        if !terminou {
            return Err(ErroDisco::SemResposta);
        }
        Ok(())
    }

    fn troca(&self) -> *mut u8 {
        memoria::fisico_para_virtual(self.dados) as *mut u8
    }
}

impl DiscoSata {
    fn novo(registros: usize) -> Result<Self, &'static str> {
        let lista = fisica::alocar_zerada(1).ok_or("sem memória para o disco")?;
        let tabela = fisica::alocar_zerada(1).ok_or("sem memória para o disco")?;
        let dados = fisica::alocar_zerada(PAGINAS_DADOS).ok_or("sem memória para o disco")?;
        let mut porta = Porta {
            registros,
            lista,
            tabela,
            dados,
        };
        // Para a porta antes de trocar os endereços.
        porta.escrever(P_CMD, porta.ler(P_CMD) & !(CMD_ST | CMD_FRE));
        if !porta.esperar(|p| p.ler(P_CMD) & (CMD_CR | CMD_FR) == 0) {
            return Err("a porta não parou");
        }
        porta.escrever(P_CLB, lista as u32);
        porta.escrever(P_CLB + 4, (lista >> 32) as u32);
        porta.escrever(P_FB, (lista + 0x400) as u32);
        porta.escrever(P_FB + 4, ((lista + 0x400) >> 32) as u32);
        porta.escrever(P_SERR, u32::MAX);
        porta.escrever(P_IS, u32::MAX);
        porta.escrever(P_IE, 0);
        porta.escrever(P_CMD, porta.ler(P_CMD) | CMD_FRE);
        porta.escrever(P_CMD, porta.ler(P_CMD) | CMD_ST);

        porta
            .comando(ATA_IDENTIFICAR, 0, TAMANHO_SETOR, false)
            .map_err(|_| "o disco não respondeu à identificação")?;
        let palavra = |i: usize| -> u64 {
            // SEGURANÇA: a identificação (512 bytes) está no espaço de troca.
            unsafe { read_volatile((porta.troca() as *const u16).add(i)) as u64 }
        };
        // Palavra 83, bit 10: endereços de 48 bits; o tamanho fica nas
        // palavras 100 a 103. Sem eles, nas palavras 60 e 61.
        let setores = if palavra(83) & (1 << 10) != 0 {
            palavra(100) | palavra(101) << 16 | palavra(102) << 32 | palavra(103) << 48
        } else {
            palavra(60) | palavra(61) << 16
        };
        Ok(DiscoSata {
            setores,
            porta: Trava::new(porta),
        })
    }
}

impl Disco for DiscoSata {
    fn setores(&self) -> u64 {
        self.setores
    }

    fn so_leitura(&self) -> bool {
        false
    }

    fn ler(&self, setor: u64, destino: &mut [u8]) -> Result<(), ErroDisco> {
        conferir(self.setores, setor, destino.len())?;
        let mut porta = self.porta.pegar();
        for (i, pedaco) in destino.chunks_mut(MAXIMO_POR_PEDIDO).enumerate() {
            let inicio = setor + (i * MAXIMO_POR_PEDIDO / TAMANHO_SETOR) as u64;
            porta.comando(ATA_LER, inicio, pedaco.len(), false)?;
            // SEGURANÇA: o espaço de troca tem `MAXIMO_POR_PEDIDO` bytes.
            unsafe {
                core::ptr::copy_nonoverlapping(porta.troca(), pedaco.as_mut_ptr(), pedaco.len())
            };
        }
        Ok(())
    }

    fn escrever(&self, setor: u64, origem: &[u8]) -> Result<(), ErroDisco> {
        conferir(self.setores, setor, origem.len())?;
        let mut porta = self.porta.pegar();
        for (i, pedaco) in origem.chunks(MAXIMO_POR_PEDIDO).enumerate() {
            let inicio = setor + (i * MAXIMO_POR_PEDIDO / TAMANHO_SETOR) as u64;
            // SEGURANÇA: a mesma de `ler`.
            unsafe { core::ptr::copy_nonoverlapping(pedaco.as_ptr(), porta.troca(), pedaco.len()) };
            porta.comando(ATA_ESCREVER, inicio, pedaco.len(), true)?;
        }
        Ok(())
    }

    fn descarregar(&self) -> Result<(), ErroDisco> {
        self.porta.pegar().comando(ATA_DESCARREGAR, 0, 0, false)
    }
}

fn conferir(setores: u64, setor: u64, bytes: usize) -> Result<(), ErroDisco> {
    if !bytes.is_multiple_of(TAMANHO_SETOR) {
        return Err(ErroDisco::TamanhoInvalido);
    }
    match setor.checked_add((bytes / TAMANHO_SETOR) as u64) {
        Some(fim) if fim <= setores => Ok(()),
        _ => Err(ErroDisco::ForaDoDisco),
    }
}
