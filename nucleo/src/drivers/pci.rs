//! Barramento PCI: lista as funções do barramento 0 e dos que ficam atrás
//! das pontes (as portas PCI Express de um PC, Etapa 11) e lê os registros
//! que os drivers precisam (endereços das janelas de memória e
//! capacidades).
//!
//! O firmware (UEFI) já distribuiu os endereços das janelas e os números
//! dos barramentos; o Upaon só lê.

use alloc::vec::Vec;
use core::fmt;

use crate::arq::pci;

#[derive(Clone, Copy)]
pub struct Funcao {
    pub barramento: u8,
    pub dispositivo: u8,
    pub funcao: u8,
    pub fabricante: u16,
    pub id: u16,
}

impl fmt::Display for Funcao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02x}:{:02x}.{}",
            self.barramento, self.dispositivo, self.funcao
        )
    }
}

impl Funcao {
    pub fn ler32(&self, deslocamento: u16) -> u32 {
        pci::ler32(self.barramento, self.dispositivo, self.funcao, deslocamento)
    }

    pub fn ler8(&self, deslocamento: u16) -> u8 {
        (self.ler32(deslocamento & !3) >> ((deslocamento & 3) * 8)) as u8
    }

    fn escrever32(&self, deslocamento: u16, valor: u32) {
        pci::escrever32(
            self.barramento,
            self.dispositivo,
            self.funcao,
            deslocamento,
            valor,
        )
    }

    /// Liga o acesso às janelas de memória e o acesso direto à memória
    /// (DMA) do dispositivo.
    pub fn ligar(&self) {
        let comando = self.ler32(0x04);
        self.escrever32(0x04, comando | 0b110);
    }

    /// Endereço físico da janela de memória `i` (BAR), se for de memória.
    pub fn janela(&self, i: u8) -> Option<u64> {
        if i > 5 {
            return None;
        }
        let deslocamento = 0x10 + 4 * i as u16;
        let baixo = self.ler32(deslocamento);
        if baixo & 1 != 0 {
            return None; // portas de E/S
        }
        let endereco = match (baixo >> 1) & 0b11 {
            0b10 => (self.ler32(deslocamento + 4) as u64) << 32 | (baixo & !0xf) as u64,
            _ => (baixo & !0xf) as u64,
        };
        (endereco != 0).then_some(endereco)
    }

    /// Deslocamentos das capacidades da lista do dispositivo.
    pub fn capacidades(&self) -> Vec<u16> {
        let mut lista = Vec::new();
        if self.ler32(0x04) >> 16 & (1 << 4) == 0 {
            return lista;
        }
        let mut atual = self.ler8(0x34) as u16 & !3;
        while atual != 0 && lista.len() < 48 {
            lista.push(atual);
            atual = self.ler8(atual + 1) as u16 & !3;
        }
        lista
    }
}

/// As funções de todos os barramentos: o 0 e os que ficam atrás das pontes
/// PCI (nos PCs, as portas PCI Express onde ficam o NVMe e o USB).
pub fn funcoes() -> Vec<Funcao> {
    let mut lista = Vec::new();
    if !pci::tem_pci() {
        return lista;
    }
    let mut visitados = [false; 256];
    procurar(0, &mut lista, &mut visitados);
    lista
}

fn procurar(barramento: u8, lista: &mut Vec<Funcao>, visitados: &mut [bool; 256]) {
    if core::mem::replace(&mut visitados[barramento as usize], true) {
        return;
    }
    for dispositivo in 0..32 {
        for funcao in 0..8 {
            let id = pci::ler32(barramento, dispositivo, funcao, 0);
            if id & 0xffff == 0xffff {
                if funcao == 0 {
                    break;
                }
                continue;
            }
            let cabecalho = (pci::ler32(barramento, dispositivo, funcao, 0x0c) >> 16) as u8;
            lista.push(Funcao {
                barramento,
                dispositivo,
                funcao,
                fabricante: id as u16,
                id: (id >> 16) as u16,
            });
            // Cabeçalho do tipo 1: uma ponte, com outro barramento atrás.
            if cabecalho & 0x7f == 1 {
                let secundario = (pci::ler32(barramento, dispositivo, funcao, 0x18) >> 8) as u8;
                if secundario != 0 {
                    procurar(secundario, lista, visitados);
                }
            }
            if funcao == 0 && cabecalho & 0x80 == 0 {
                break; // não tem várias funções
            }
        }
    }
}
