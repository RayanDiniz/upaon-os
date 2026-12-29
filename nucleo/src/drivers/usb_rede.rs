//! Placas de rede USB (Etapa 12c): o celular ancorado e os adaptadores de
//! rede USB, sem driver de fabricante.
//!
//! - **RNDIS**: o protocolo da Microsoft que o Android usa na "ancoragem
//!   USB". Os comandos vão pela interface de controle
//!   (SEND_ENCAPSULATED_COMMAND), e a resposta é lida com
//!   GET_ENCAPSULATED_RESPONSE: INITIALIZE, a pergunta do MAC
//!   (OID_802_3_PERMANENT_ADDRESS) e o filtro de quadros
//!   (OID_GEN_CURRENT_PACKET_FILTER). Cada quadro vai e vem com um
//!   cabeçalho de 44 bytes (REMOTE_NDIS_PACKET_MSG).
//! - **CDC-ECM**: o padrão do USB para placas de rede: os quadros vão e vêm
//!   sem cabeçalho, e o MAC é um texto do dispositivo (12 dígitos
//!   hexadecimais).
//! - **CDC-NCM**: o padrão mais novo (o que a Microsoft recomenda no lugar
//!   do RNDIS, e que celulares novos usam): o MAC como no ECM, e os quadros
//!   em blocos (NTB) com um cabeçalho (NTH16) e uma lista de quadros
//!   (NDP16). O Upaon pede blocos de até 2 KiB e manda um quadro por bloco.
//!
//! O `xhci` deixa pedidos de recepção no ponto de entrada e guarda os
//! quadros que chegam; mandar é uma transferência bulk de cada vez.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use super::xhci::{self, RedeUsb, TipoRede};
use crate::hal::rede::{MAIOR_QUADRO, Placa};
use crate::memoria::{self, fisica};

const RNDIS_PACOTE: u32 = 1;
const RNDIS_INICIAR: u32 = 2;
const RNDIS_PERGUNTAR: u32 = 4;
const RNDIS_DEFINIR: u32 = 5;
const RESPOSTA: u32 = 0x8000_0000;
const OID_MAC: u32 = 0x0101_0101;
const OID_FILTRO: u32 = 0x0001_010E;
/// Para o próprio MAC, multicast e difusão.
const FILTRO: u32 = 0x01 | 0x02 | 0x08;
/// O cabeçalho do REMOTE_NDIS_PACKET_MSG.
const CABECALHO: usize = 44;

/// "NCMH" e "NCM0": as assinaturas do NTH16 e do NDP16.
const NTH16: u32 = 0x484D_434E;
const NDP16: u32 = 0x304D_434E;
/// O bloco que sai: NTH16 (12 bytes), NDP16 (16 bytes) e o quadro, num
/// múltiplo de 4.
const QUADRO_NCM: usize = 32;

fn u16_em(b: &[u8], em: usize) -> usize {
    b.get(em..em + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as usize)
}

pub struct PlacaUsb {
    rede: RedeUsb,
    mac: [u8; 6],
    rndis: bool,
    ncm: bool,
    /// A sequência dos blocos NCM que saem.
    sequencia: u16,
    /// Uma página para o quadro que vai sair.
    envio: u64,
    /// Os quadros de um pacote RNDIS que ainda não foram entregues.
    restantes: VecDeque<Vec<u8>>,
    pedido: u32,
}

fn u32_em(b: &[u8], em: usize) -> u32 {
    b.get(em..em + 4)
        .map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

impl PlacaUsb {
    fn pedido(
        &self,
        tipo: u8,
        pedido: u8,
        valor: u16,
        dados: &mut [u8],
    ) -> Result<(), &'static str> {
        let r = &self.rede;
        xhci::pedido_usb(
            r.controlador,
            r.slot,
            tipo,
            pedido,
            valor,
            r.interface as u16,
            dados,
        )
    }

    /// Manda uma mensagem RNDIS e espera a resposta.
    fn rndis(&mut self, mensagem: &mut [u8]) -> Result<Vec<u8>, &'static str> {
        self.pedido += 1;
        mensagem[8..12].copy_from_slice(&self.pedido.to_le_bytes());
        let tipo = u32_em(mensagem, 0);
        // SEND_ENCAPSULATED_COMMAND.
        self.pedido(0x21, 0x00, 0, mensagem)?;
        for _ in 0..200 {
            let mut resposta = alloc::vec![0u8; 1024];
            // GET_ENCAPSULATED_RESPONSE: sem resposta pronta, vem vazio.
            if self.pedido(0xA1, 0x01, 0, &mut resposta).is_ok()
                && u32_em(&resposta, 0) == tipo | RESPOSTA
                && u32_em(&resposta, 8) == self.pedido
            {
                if u32_em(&resposta, 12) != 0 {
                    return Err("o RNDIS recusou um pedido");
                }
                return Ok(resposta);
            }
            for _ in 0..200_000 {
                core::hint::spin_loop();
            }
        }
        Err("o RNDIS não respondeu")
    }

    fn iniciar_rndis(&mut self) -> Result<(), &'static str> {
        // INITIALIZE: versão 1.0 e pedaços de até 2 KiB (um quadro por vez).
        let mut iniciar = [0u8; 24];
        iniciar[0..4].copy_from_slice(&RNDIS_INICIAR.to_le_bytes());
        iniciar[4..8].copy_from_slice(&24u32.to_le_bytes());
        iniciar[12..16].copy_from_slice(&1u32.to_le_bytes());
        iniciar[20..24].copy_from_slice(&2048u32.to_le_bytes());
        self.rndis(&mut iniciar)?;

        // O MAC: QUERY do OID_802_3_PERMANENT_ADDRESS.
        let mut perguntar = [0u8; 28];
        perguntar[0..4].copy_from_slice(&RNDIS_PERGUNTAR.to_le_bytes());
        perguntar[4..8].copy_from_slice(&28u32.to_le_bytes());
        perguntar[12..16].copy_from_slice(&OID_MAC.to_le_bytes());
        let resposta = self.rndis(&mut perguntar)?;
        let (tamanho, deslocamento) = (u32_em(&resposta, 16), u32_em(&resposta, 20) as usize);
        let inicio = 8 + deslocamento;
        if tamanho < 6 || inicio + 6 > resposta.len() {
            return Err("o RNDIS não disse o MAC");
        }
        self.mac.copy_from_slice(&resposta[inicio..inicio + 6]);

        // O filtro: SET do OID_GEN_CURRENT_PACKET_FILTER.
        let mut definir = [0u8; 32];
        definir[0..4].copy_from_slice(&RNDIS_DEFINIR.to_le_bytes());
        definir[4..8].copy_from_slice(&32u32.to_le_bytes());
        definir[12..16].copy_from_slice(&OID_FILTRO.to_le_bytes());
        definir[16..20].copy_from_slice(&4u32.to_le_bytes());
        definir[20..24].copy_from_slice(&20u32.to_le_bytes());
        definir[28..32].copy_from_slice(&FILTRO.to_le_bytes());
        self.rndis(&mut definir)?;
        Ok(())
    }

    fn iniciar_ecm(&mut self, indice_mac: u8) -> Result<(), &'static str> {
        // O MAC é o texto `indice_mac`, em UTF-16, com 12 dígitos.
        let mut texto = [0u8; 64];
        let r = &self.rede;
        xhci::pedido_usb(
            r.controlador,
            r.slot,
            0x80,
            6,
            0x0300 | indice_mac as u16,
            0x0409,
            &mut texto,
        )?;
        if self.ncm {
            // SET_NTB_INPUT_SIZE: blocos de até 2 KiB, o tamanho dos pedidos
            // de recepção (o menor que o padrão permite).
            let mut tamanho = 2048u32.to_le_bytes();
            self.pedido(0x21, 0x86, 0, &mut tamanho)?;
        }
        let digitos: Vec<u8> = texto[2..]
            .chunks(2)
            .map(|c| c[0])
            .filter(|c| c.is_ascii_hexdigit())
            .take(12)
            .collect();
        if digitos.len() != 12 {
            return Err("o adaptador não disse o MAC");
        }
        let valor = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
        for i in 0..6 {
            self.mac[i] = valor(digitos[2 * i]) << 4 | valor(digitos[2 * i + 1]);
        }
        // SET_ETHERNET_PACKET_FILTER: o próprio MAC, difusão e multicast.
        let _ = self.pedido(0x21, 0x43, 0x0C | 0x02, &mut []);
        Ok(())
    }
}

/// Liga a placa de rede USB. Devolve a placa e o tipo, para o aviso.
pub fn ligar(rede: RedeUsb) -> Result<(Box<dyn Placa>, &'static str), &'static str> {
    let envio = fisica::alocar_zerada(1).ok_or("sem memória para a rede USB")?;
    let tipo = rede.tipo;
    let mut placa = PlacaUsb {
        rede,
        mac: [0; 6],
        rndis: tipo == TipoRede::Rndis,
        ncm: matches!(tipo, TipoRede::Ncm { .. }),
        sequencia: 0,
        envio,
        restantes: VecDeque::new(),
        pedido: 0,
    };
    let nome = match tipo {
        TipoRede::Rndis => {
            placa.iniciar_rndis()?;
            "USB (RNDIS, celular ancorado)"
        }
        TipoRede::Ecm { mac } => {
            placa.iniciar_ecm(mac)?;
            "USB (CDC-ECM)"
        }
        TipoRede::Ncm { mac } => {
            placa.iniciar_ecm(mac)?;
            "USB (CDC-NCM)"
        }
    };
    Ok((Box::new(placa), nome))
}

impl Placa for PlacaUsb {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }

    fn receber(&mut self, destino: &mut [u8; MAIOR_QUADRO]) -> Option<usize> {
        if self.restantes.is_empty() {
            let pedaco = xhci::receber_rede(self.rede.controlador, self.rede.slot)?;
            if self.rndis {
                // Um ou mais REMOTE_NDIS_PACKET_MSG seguidos.
                let mut em = 0;
                while em + CABECALHO <= pedaco.len() {
                    let (tipo, tamanho) = (u32_em(&pedaco, em), u32_em(&pedaco, em + 4) as usize);
                    if tamanho == 0 {
                        break;
                    }
                    if tipo == RNDIS_PACOTE {
                        let inicio = em + 8 + u32_em(&pedaco, em + 8) as usize;
                        let fim = inicio + u32_em(&pedaco, em + 12) as usize;
                        if let Some(quadro) = pedaco.get(inicio..fim) {
                            self.restantes.push_back(quadro.to_vec());
                        }
                    }
                    em += tamanho;
                }
            } else if self.ncm {
                // O NTH16 aponta o primeiro NDP16; cada NDP16, os quadros
                // (posição e tamanho, até um par zerado) e o próximo NDP16.
                if u32_em(&pedaco, 0) == NTH16 {
                    let mut ndp = u16_em(&pedaco, 10);
                    let mut voltas = 0;
                    while ndp != 0 && voltas < 16 && u32_em(&pedaco, ndp) == NDP16 {
                        let tamanho = u16_em(&pedaco, ndp + 4);
                        let mut item = ndp + 8;
                        while item + 4 <= ndp + tamanho {
                            let (inicio, n) = (u16_em(&pedaco, item), u16_em(&pedaco, item + 2));
                            if inicio == 0 || n == 0 {
                                break;
                            }
                            if let Some(quadro) = pedaco.get(inicio..inicio + n) {
                                self.restantes.push_back(quadro.to_vec());
                            }
                            item += 4;
                        }
                        ndp = u16_em(&pedaco, ndp + 6);
                        voltas += 1;
                    }
                }
            } else {
                self.restantes.push_back(pedaco);
            }
        }
        let quadro = self.restantes.pop_front()?;
        let n = quadro.len().min(MAIOR_QUADRO);
        destino[..n].copy_from_slice(&quadro[..n]);
        Some(n)
    }

    fn pode_enviar(&mut self) -> bool {
        true
    }

    fn enviar(&mut self, quadro: &[u8]) -> bool {
        if quadro.len() > MAIOR_QUADRO {
            return false;
        }
        let destino = memoria::fisico_para_virtual(self.envio) as *mut u8;
        let mut tamanho = quadro.len();
        let inicio = if self.rndis {
            let mut cabecalho = [0u8; CABECALHO];
            cabecalho[0..4].copy_from_slice(&RNDIS_PACOTE.to_le_bytes());
            cabecalho[4..8].copy_from_slice(&((CABECALHO + tamanho) as u32).to_le_bytes());
            // Os dados começam 36 bytes depois deste campo (no byte 44).
            cabecalho[8..12].copy_from_slice(&36u32.to_le_bytes());
            cabecalho[12..16].copy_from_slice(&(tamanho as u32).to_le_bytes());
            // SEGURANÇA: a página de envio é desta placa.
            unsafe { core::ptr::copy_nonoverlapping(cabecalho.as_ptr(), destino, CABECALHO) };
            tamanho += CABECALHO;
            CABECALHO
        } else if self.ncm {
            let mut bloco = [0u8; QUADRO_NCM];
            let total = (QUADRO_NCM + tamanho) as u16;
            // NTH16: assinatura, tamanho do cabeçalho, sequência, tamanho do
            // bloco e onde está o NDP16.
            bloco[0..4].copy_from_slice(&NTH16.to_le_bytes());
            bloco[4..6].copy_from_slice(&12u16.to_le_bytes());
            bloco[6..8].copy_from_slice(&self.sequencia.to_le_bytes());
            bloco[8..10].copy_from_slice(&total.to_le_bytes());
            bloco[10..12].copy_from_slice(&12u16.to_le_bytes());
            // NDP16: assinatura, tamanho (16), sem próximo, o quadro e o par
            // zerado do fim.
            bloco[12..16].copy_from_slice(&NDP16.to_le_bytes());
            bloco[16..18].copy_from_slice(&16u16.to_le_bytes());
            bloco[20..22].copy_from_slice(&(QUADRO_NCM as u16).to_le_bytes());
            bloco[22..24].copy_from_slice(&(tamanho as u16).to_le_bytes());
            self.sequencia = self.sequencia.wrapping_add(1);
            // SEGURANÇA: a página de envio é desta placa.
            unsafe { core::ptr::copy_nonoverlapping(bloco.as_ptr(), destino, QUADRO_NCM) };
            tamanho += QUADRO_NCM;
            QUADRO_NCM
        } else {
            0
        };
        // SEGURANÇA: o quadro cabe na página depois do cabeçalho.
        unsafe {
            core::ptr::copy_nonoverlapping(quadro.as_ptr(), destino.add(inicio), quadro.len())
        };
        let r = &self.rede;
        xhci::transferir(r.controlador, r.slot, r.saida, self.envio, tamanho as u32).is_ok()
    }
}
