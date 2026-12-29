//! Pendrives e discos USB (Etapa 12c): a classe de armazenamento em massa
//! do USB, no "Bulk-Only Transport", com comandos SCSI.
//!
//! O `xhci` liga os dois pontos bulk do dispositivo; aqui cada comando é um
//! bloco de 31 bytes (CBW) mandado pelo ponto de saída, os dados (se houver)
//! pelo ponto da direção do comando e, no fim, 13 bytes de estado (CSW) pelo
//! ponto de entrada. Os comandos são os do SCSI: INQUIRY (quem é),
//! TEST UNIT READY, READ CAPACITY (o tamanho), READ e WRITE (10 ou 16, conforme
//! o tamanho do disco) e SYNCHRONIZE CACHE. Quando o dispositivo para um
//! ponto (STALL), o `xhci` solta o ponto e o comando lê o estado do mesmo
//! jeito, como pede a especificação.
//!
//! Por enquanto: só a unidade lógica 0 e blocos de 512 bytes, que são os
//! de quase todos os pendrives e HDs externos. O UASP (o protocolo mais
//! rápido dos discos USB 3) fica para depois; esses discos também falam o
//! Bulk-Only.

use alloc::string::String;
use alloc::sync::Arc;

use super::xhci::{self, ErroUsb, Granel};
use crate::hal::armazenamento::{Disco, ErroDisco, TAMANHO_SETOR};
use crate::memoria::{self, fisica};
use crate::trava::Trava;

/// O espaço para os dados de um comando: 64 KiB, alinhados a 64 KiB (um TRB
/// não pode cruzar um limite de 64 KiB).
const TAMANHO_DADOS: usize = 64 * 1024;
const PAGINAS_DADOS: usize = TAMANHO_DADOS / 4096;

const ASSINATURA_CBW: u32 = 0x4342_5355;
const ASSINATURA_CSW: u32 = 0x5342_5355;

pub struct DiscoUsb {
    setores: u64,
    so_leitura: bool,
    estado: Trava<Estado>,
}

struct Estado {
    granel: Granel,
    /// Uma página: o CBW no começo e o CSW em 512.
    blocos: u64,
    dados: u64,
    etiqueta: u32,
    /// O disco passa de 2 TiB: READ e WRITE de 16 bytes.
    grande: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direcao {
    Nenhuma,
    Entrada,
    Saida,
}

impl Estado {
    fn cbw(&self) -> *mut u8 {
        memoria::fisico_para_virtual(self.blocos) as *mut u8
    }

    fn csw(&self) -> *mut u8 {
        memoria::fisico_para_virtual(self.blocos + 512) as *mut u8
    }

    fn dados(&self) -> *mut u8 {
        memoria::fisico_para_virtual(self.dados) as *mut u8
    }

    fn transferir(&self, ponto: u8, fisico: u64, tamanho: u32) -> Result<u32, ErroUsb> {
        let g = &self.granel;
        let resultado = xhci::transferir(g.controlador, g.slot, ponto, fisico, tamanho);
        if resultado == Err(ErroUsb::Parado) {
            let _ = xhci::desbloquear(g.controlador, g.slot, ponto);
        }
        resultado
    }

    /// Um comando SCSI com `tamanho` bytes de dados no espaço de dados.
    /// Devolve quantos bytes de dados passaram.
    fn comando(&mut self, cdb: &[u8], direcao: Direcao, tamanho: u32) -> Result<u32, ErroDisco> {
        self.etiqueta = self.etiqueta.wrapping_add(1);
        let mut cbw = [0u8; 31];
        cbw[0..4].copy_from_slice(&ASSINATURA_CBW.to_le_bytes());
        cbw[4..8].copy_from_slice(&self.etiqueta.to_le_bytes());
        cbw[8..12].copy_from_slice(&tamanho.to_le_bytes());
        cbw[12] = if direcao == Direcao::Entrada { 0x80 } else { 0 };
        cbw[13] = 0; // unidade lógica 0
        cbw[14] = cdb.len() as u8;
        cbw[15..15 + cdb.len()].copy_from_slice(cdb);
        // SEGURANÇA: a página dos blocos é deste disco.
        unsafe { core::ptr::copy_nonoverlapping(cbw.as_ptr(), self.cbw(), cbw.len()) };
        let (entrada, saida) = (self.granel.entrada, self.granel.saida);
        self.transferir(saida, self.blocos, 31)
            .map_err(|_| ErroDisco::SemResposta)?;

        let mut passaram = 0;
        if tamanho > 0 && direcao != Direcao::Nenhuma {
            let ponto = if direcao == Direcao::Entrada {
                entrada
            } else {
                saida
            };
            match self.transferir(ponto, self.dados, tamanho) {
                Ok(n) => passaram = n,
                // Parado: o estado diz o que houve.
                Err(ErroUsb::Parado) => {}
                Err(ErroUsb::Falhou) => return Err(ErroDisco::SemResposta),
            }
        }

        // O estado (CSW); se o ponto parou, mais uma vez depois de soltar.
        let csw = self.blocos + 512;
        let lido = match self.transferir(entrada, csw, 13) {
            Err(ErroUsb::Parado) => self.transferir(entrada, csw, 13),
            outro => outro,
        };
        if lido != Ok(13) {
            return Err(ErroDisco::SemResposta);
        }
        let mut estado = [0u8; 13];
        // SEGURANÇA: a página dos blocos é deste disco.
        unsafe { core::ptr::copy_nonoverlapping(self.csw(), estado.as_mut_ptr(), 13) };
        let assinatura = u32::from_le_bytes([estado[0], estado[1], estado[2], estado[3]]);
        let etiqueta = u32::from_le_bytes([estado[4], estado[5], estado[6], estado[7]]);
        if assinatura != ASSINATURA_CSW || etiqueta != self.etiqueta || estado[12] != 0 {
            return Err(ErroDisco::Falhou);
        }
        Ok(passaram)
    }

    /// REQUEST SENSE, só para tirar o dispositivo do estado de erro.
    fn pedir_detalhes(&mut self) {
        let _ = self.comando(&[0x03, 0, 0, 0, 18, 0], Direcao::Entrada, 18);
    }

    /// READ ou WRITE de `quantos` setores a partir de `setor`, com os dados
    /// no espaço de dados.
    fn ler_ou_escrever(
        &mut self,
        escrever: bool,
        setor: u64,
        quantos: u32,
    ) -> Result<(), ErroDisco> {
        let bytes = quantos * TAMANHO_SETOR as u32;
        let direcao = if escrever {
            Direcao::Saida
        } else {
            Direcao::Entrada
        };
        let resultado = if self.grande {
            let mut cdb = [0u8; 16];
            cdb[0] = if escrever { 0x8A } else { 0x88 };
            cdb[2..10].copy_from_slice(&setor.to_be_bytes());
            cdb[10..14].copy_from_slice(&quantos.to_be_bytes());
            self.comando(&cdb, direcao, bytes)
        } else {
            let mut cdb = [0u8; 10];
            cdb[0] = if escrever { 0x2A } else { 0x28 };
            cdb[2..6].copy_from_slice(&(setor as u32).to_be_bytes());
            cdb[7..9].copy_from_slice(&(quantos as u16).to_be_bytes());
            self.comando(&cdb, direcao, bytes)
        };
        match resultado {
            Ok(n) if n == bytes => Ok(()),
            Ok(_) => Err(ErroDisco::Falhou),
            Err(e) => {
                self.pedir_detalhes();
                Err(e)
            }
        }
    }
}

/// Pergunta ao pendrive quem ele é e o tamanho. Devolve o disco e o nome
/// (fabricante e modelo, do INQUIRY).
pub fn ligar(granel: Granel) -> Result<(Arc<dyn Disco>, String), &'static str> {
    let blocos = fisica::alocar_zerada(1).ok_or("sem memória para o pendrive")?;
    let dados = fisica::alocar_alinhado(PAGINAS_DADOS, PAGINAS_DADOS)
        .ok_or("sem memória para o pendrive")?;
    let mut estado = Estado {
        granel,
        blocos,
        dados,
        etiqueta: 0,
        grande: false,
    };

    // INQUIRY: o fabricante (bytes 8 a 15) e o modelo (16 a 31).
    estado
        .comando(&[0x12, 0, 0, 0, 36, 0], Direcao::Entrada, 36)
        .map_err(|_| "o pendrive não respondeu ao INQUIRY")?;
    let mut quem = [0u8; 36];
    // SEGURANÇA: o espaço de dados tem 64 KiB.
    unsafe { core::ptr::copy_nonoverlapping(estado.dados(), quem.as_mut_ptr(), 36) };
    if quem[0] & 0x1F != 0 {
        return Err("não é um disco (o tipo SCSI não é 0)");
    }
    let texto = |b: &[u8]| {
        String::from_utf8_lossy(b)
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .into()
    };
    let fabricante: String = texto(&quem[8..16]);
    let modelo: String = texto(&quem[16..32]);
    let nome = match (fabricante.is_empty(), modelo.is_empty()) {
        (true, true) => String::from("pendrive"),
        (true, false) => modelo,
        (false, true) => fabricante,
        (false, false) => alloc::format!("{fabricante} {modelo}"),
    };

    // TEST UNIT READY até o disco ficar pronto (alguns demoram a girar ou
    // a ler o cartão).
    let mut pronto = false;
    for _ in 0..10 {
        if estado
            .comando(&[0, 0, 0, 0, 0, 0], Direcao::Nenhuma, 0)
            .is_ok()
        {
            pronto = true;
            break;
        }
        estado.pedir_detalhes();
        for _ in 0..2_000_000 {
            core::hint::spin_loop();
        }
    }
    if !pronto {
        return Err("o pendrive não ficou pronto (sem cartão ou mídia?)");
    }

    // READ CAPACITY (10): o último bloco e o tamanho do bloco.
    estado
        .comando(&[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], Direcao::Entrada, 8)
        .map_err(|_| "o pendrive não disse o tamanho")?;
    let mut capacidade = [0u8; 8];
    // SEGURANÇA: o espaço de dados tem 64 KiB.
    unsafe { core::ptr::copy_nonoverlapping(estado.dados(), capacidade.as_mut_ptr(), 8) };
    let mut ultimo =
        u32::from_be_bytes([capacidade[0], capacidade[1], capacidade[2], capacidade[3]]) as u64;
    let bloco = u32::from_be_bytes([capacidade[4], capacidade[5], capacidade[6], capacidade[7]]);
    if ultimo == 0xFFFF_FFFF {
        // Mais de 2 TiB: READ CAPACITY (16).
        let mut cdb = [0u8; 16];
        cdb[0] = 0x9E;
        cdb[1] = 0x10;
        cdb[13] = 32;
        estado
            .comando(&cdb, Direcao::Entrada, 32)
            .map_err(|_| "o disco USB não disse o tamanho")?;
        let mut grande = [0u8; 8];
        // SEGURANÇA: o espaço de dados tem 64 KiB.
        unsafe { core::ptr::copy_nonoverlapping(estado.dados(), grande.as_mut_ptr(), 8) };
        ultimo = u64::from_be_bytes(grande);
        estado.grande = true;
    }
    if bloco as usize != TAMANHO_SETOR {
        return Err("o disco usa blocos que não são de 512 bytes");
    }

    // MODE SENSE (6): o bit de "protegido contra escrita" (a trava dos
    // cartões SD e de alguns pendrives).
    let so_leitura = estado
        .comando(&[0x1A, 0, 0x3F, 0, 4, 0], Direcao::Entrada, 4)
        .is_ok()
        // SEGURANÇA: o espaço de dados tem 64 KiB.
        && unsafe { estado.dados().add(2).read() } & 0x80 != 0;

    let disco = DiscoUsb {
        setores: ultimo + 1,
        so_leitura,
        estado: Trava::new(estado),
    };
    Ok((Arc::new(disco), nome))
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

impl Disco for DiscoUsb {
    fn setores(&self) -> u64 {
        self.setores
    }

    fn so_leitura(&self) -> bool {
        self.so_leitura
    }

    fn ler(&self, setor: u64, destino: &mut [u8]) -> Result<(), ErroDisco> {
        conferir(self.setores, setor, destino.len())?;
        let mut estado = self.estado.pegar();
        for (i, pedaco) in destino.chunks_mut(TAMANHO_DADOS).enumerate() {
            let inicio = setor + (i * TAMANHO_DADOS / TAMANHO_SETOR) as u64;
            let quantos = (pedaco.len() / TAMANHO_SETOR) as u32;
            estado.ler_ou_escrever(false, inicio, quantos)?;
            // SEGURANÇA: o espaço de dados tem `TAMANHO_DADOS` bytes.
            unsafe {
                core::ptr::copy_nonoverlapping(estado.dados(), pedaco.as_mut_ptr(), pedaco.len())
            };
        }
        Ok(())
    }

    fn escrever(&self, setor: u64, origem: &[u8]) -> Result<(), ErroDisco> {
        if self.so_leitura {
            return Err(ErroDisco::SoLeitura);
        }
        conferir(self.setores, setor, origem.len())?;
        let mut estado = self.estado.pegar();
        for (i, pedaco) in origem.chunks(TAMANHO_DADOS).enumerate() {
            let inicio = setor + (i * TAMANHO_DADOS / TAMANHO_SETOR) as u64;
            let quantos = (pedaco.len() / TAMANHO_SETOR) as u32;
            // SEGURANÇA: a mesma de `ler`.
            unsafe {
                core::ptr::copy_nonoverlapping(pedaco.as_ptr(), estado.dados(), pedaco.len())
            };
            estado.ler_ou_escrever(true, inicio, quantos)?;
        }
        Ok(())
    }

    fn descarregar(&self) -> Result<(), ErroDisco> {
        // SYNCHRONIZE CACHE (10). Muitos pendrives não têm cache e recusam:
        // isso não é erro.
        let mut estado = self.estado.pegar();
        if estado
            .comando(&[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], Direcao::Nenhuma, 0)
            .is_err()
        {
            estado.pedir_detalhes();
        }
        Ok(())
    }
}
