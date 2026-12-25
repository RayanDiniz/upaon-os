//! Transporte virtio 1.0 pelo PCI e filas (virtqueues), a parte comum de
//! todos os dispositivos virtio. Especificação:
//! <https://docs.oasis-open.org/virtio/virtio/v1.2/virtio-v1.2.html>
//!
//! O Upaon ainda não usa as interrupções dos dispositivos. O disco avisa o
//! dispositivo e espera a resposta conferindo a fila (`Fila::enviar`). A
//! placa de rede deixa vários pedaços na fila de uma vez e confere a cada
//! tique do relógio o que voltou (`Fila::colocar` e `Fila::colher`).

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use super::pci::Funcao;
use crate::memoria::{self, TAMANHO_PAGINA, fisica};

pub const FABRICANTE: u16 = 0x1af4;

// Registros da configuração comum.
const SELECAO_RECURSOS_DISPOSITIVO: usize = 0x00;
const RECURSOS_DISPOSITIVO: usize = 0x04;
const SELECAO_RECURSOS_DRIVER: usize = 0x08;
const RECURSOS_DRIVER: usize = 0x0c;
const ESTADO: usize = 0x14;
const SELECAO_FILA: usize = 0x16;
const TAMANHO_FILA: usize = 0x18;
const FILA_LIGADA: usize = 0x1c;
const FILA_AVISO: usize = 0x1e;
const FILA_DESCRITORES: usize = 0x20;
const FILA_DRIVER: usize = 0x28;
const FILA_DISPOSITIVO: usize = 0x30;

// Bits de estado.
const RECONHECIDO: u8 = 1;
const DRIVER: u8 = 2;
const DRIVER_PRONTO: u8 = 4;
const RECURSOS_OK: u8 = 8;

/// Recurso obrigatório: virtio 1.0 (bit 32).
pub const RECURSO_VERSAO_1: u64 = 1 << 32;

// Tipos de capacidade virtio no PCI.
const CAP_COMUM: u8 = 1;
const CAP_AVISO: u8 = 2;
const CAP_DISPOSITIVO: u8 = 4;

/// Um dispositivo virtio já com os registros mapeados.
pub struct Transporte {
    comum: usize,
    aviso: usize,
    multiplicador_aviso: u32,
    pub config: usize,
}

fn ler<T: Copy>(endereco: usize) -> T {
    // SEGURANÇA: só usado com registros mapeados por `Transporte::novo`.
    unsafe { read_volatile(endereco as *const T) }
}

fn escrever<T: Copy>(endereco: usize, valor: T) {
    // SEGURANÇA: a mesma de `ler`.
    unsafe { write_volatile(endereco as *mut T, valor) }
}

impl Transporte {
    /// Acha as capacidades virtio da função e mapeia os registros.
    pub fn novo(funcao: &Funcao) -> Result<Self, &'static str> {
        funcao.ligar();
        let (mut comum, mut aviso, mut config) = (None, None, None);
        let mut multiplicador_aviso = 0;
        for cap in funcao.capacidades() {
            if funcao.ler8(cap) != 0x09 {
                continue; // não é do fabricante
            }
            let tipo = funcao.ler8(cap + 3);
            let janela = funcao.ler8(cap + 4);
            let deslocamento = funcao.ler32(cap + 8) as u64;
            let tamanho = funcao.ler32(cap + 12) as u64;
            let Some(base) = funcao.janela(janela) else {
                continue;
            };
            let mapear = || memoria::mapear_dispositivo(base + deslocamento, tamanho);
            match tipo {
                CAP_COMUM if comum.is_none() => comum = Some(mapear()),
                CAP_AVISO if aviso.is_none() => {
                    multiplicador_aviso = funcao.ler32(cap + 16);
                    aviso = Some(mapear());
                }
                CAP_DISPOSITIVO if config.is_none() => config = Some(mapear()),
                _ => {}
            }
        }
        Ok(Self {
            comum: comum.ok_or("sem a configuração comum do virtio 1.0")?,
            aviso: aviso.ok_or("sem o registro de aviso do virtio")?,
            multiplicador_aviso,
            config: config.ok_or("sem a configuração do dispositivo virtio")?,
        })
    }

    /// Reinicia o dispositivo e combina os recursos: aceita os de
    /// `aceitos` que ele oferecer (mais o virtio 1.0). Devolve os
    /// oferecidos.
    pub fn combinar(&self, aceitos: u64) -> Result<u64, &'static str> {
        escrever::<u8>(self.comum + ESTADO, 0);
        while ler::<u8>(self.comum + ESTADO) != 0 {
            core::hint::spin_loop();
        }
        escrever::<u8>(self.comum + ESTADO, RECONHECIDO | DRIVER);
        let mut oferecidos = 0u64;
        for parte in 0..2u32 {
            escrever::<u32>(self.comum + SELECAO_RECURSOS_DISPOSITIVO, parte);
            oferecidos |= (ler::<u32>(self.comum + RECURSOS_DISPOSITIVO) as u64) << (32 * parte);
        }
        if oferecidos & RECURSO_VERSAO_1 == 0 {
            return Err("o dispositivo não fala virtio 1.0");
        }
        let escolhidos = oferecidos & (aceitos | RECURSO_VERSAO_1);
        for parte in 0..2u32 {
            escrever::<u32>(self.comum + SELECAO_RECURSOS_DRIVER, parte);
            escrever::<u32>(
                self.comum + RECURSOS_DRIVER,
                (escolhidos >> (32 * parte)) as u32,
            );
        }
        escrever::<u8>(self.comum + ESTADO, RECONHECIDO | DRIVER | RECURSOS_OK);
        if ler::<u8>(self.comum + ESTADO) & RECURSOS_OK == 0 {
            return Err("o dispositivo recusou os recursos");
        }
        Ok(oferecidos)
    }

    /// Prepara a fila `indice` com até `tamanho` entradas.
    pub fn fila(&self, indice: u16, tamanho: u16) -> Result<Fila, &'static str> {
        escrever::<u16>(self.comum + SELECAO_FILA, indice);
        let maximo = ler::<u16>(self.comum + TAMANHO_FILA);
        if maximo == 0 {
            return Err("a fila não existe");
        }
        let tamanho = tamanho.min(maximo);
        escrever::<u16>(self.comum + TAMANHO_FILA, tamanho);
        // Uma página para cada parte da fila basta para até 256 entradas.
        let paginas = fisica::alocar_zerada(3).ok_or("sem memória para a fila")?;
        let descritores = paginas;
        let disponivel = paginas + TAMANHO_PAGINA;
        let usados = paginas + 2 * TAMANHO_PAGINA;
        escrever::<u64>(self.comum + FILA_DESCRITORES, descritores);
        escrever::<u64>(self.comum + FILA_DRIVER, disponivel);
        escrever::<u64>(self.comum + FILA_DISPOSITIVO, usados);
        let deslocamento_aviso = ler::<u16>(self.comum + FILA_AVISO) as usize;
        escrever::<u16>(self.comum + FILA_LIGADA, 1);
        let fila = Fila {
            indice,
            tamanho,
            descritores: memoria::fisico_para_virtual(descritores) as usize,
            disponivel: memoria::fisico_para_virtual(disponivel) as usize,
            usados: memoria::fisico_para_virtual(usados) as usize,
            aviso: self.aviso + deslocamento_aviso * self.multiplicador_aviso as usize,
            proximo_disponivel: 0,
            ultimo_usado: 0,
        };
        // Sem interrupções: o driver confere a fila.
        escrever::<u16>(fila.disponivel, 1);
        Ok(fila)
    }

    /// Avisa que o driver terminou de preparar o dispositivo.
    pub fn pronto(&self) {
        let estado = ler::<u8>(self.comum + ESTADO);
        escrever::<u8>(self.comum + ESTADO, estado | DRIVER_PRONTO);
    }
}

/// Um pedaço de memória física entregue ao dispositivo.
pub struct Pedaco {
    pub fisico: u64,
    pub tamanho: u32,
    /// O dispositivo escreve nele (senão, só lê).
    pub escrita: bool,
}

/// Uma fila virtio (virtqueue).
pub struct Fila {
    indice: u16,
    tamanho: u16,
    descritores: usize,
    disponivel: usize,
    usados: usize,
    aviso: usize,
    proximo_disponivel: u16,
    ultimo_usado: u16,
}

impl Fila {
    /// Entrega um pedido feito de vários pedaços e espera o dispositivo
    /// terminar. Os pedaços usam os primeiros descritores da fila: este
    /// driver tem um pedido de cada vez.
    pub fn enviar(&mut self, pedacos: &[Pedaco]) -> Result<(), &'static str> {
        let n = pedacos.len();
        if n == 0 || n > self.tamanho as usize {
            return Err("pedido grande demais para a fila");
        }
        for (i, pedaco) in pedacos.iter().enumerate() {
            let d = self.descritores + 16 * i;
            let mut bandeiras = 0u16;
            if i + 1 < n {
                bandeiras |= 1; // NEXT
            }
            if pedaco.escrita {
                bandeiras |= 2; // WRITE
            }
            escrever::<u64>(d, pedaco.fisico);
            escrever::<u32>(d + 8, pedaco.tamanho);
            escrever::<u16>(d + 12, bandeiras);
            escrever::<u16>(d + 14, (i + 1) as u16);
        }
        let posicao = self.proximo_disponivel % self.tamanho;
        escrever::<u16>(self.disponivel + 4 + 2 * posicao as usize, 0);
        fence(Ordering::SeqCst);
        self.proximo_disponivel = self.proximo_disponivel.wrapping_add(1);
        escrever::<u16>(self.disponivel + 2, self.proximo_disponivel);
        fence(Ordering::SeqCst);
        escrever::<u16>(self.aviso, self.indice);
        // Espera a resposta, com um limite para não travar para sempre.
        for _ in 0..200_000_000u64 {
            fence(Ordering::SeqCst);
            if ler::<u16>(self.usados + 2) != self.ultimo_usado {
                self.ultimo_usado = self.ultimo_usado.wrapping_add(1);
                fence(Ordering::SeqCst);
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err("o dispositivo não respondeu")
    }

    /// Quantas entradas a fila tem.
    pub fn tamanho(&self) -> u16 {
        self.tamanho
    }

    /// Deixa o pedaço no descritor `indice` e o põe na fila disponível,
    /// sem esperar. Para os drivers que usam um descritor por pedaço (a
    /// placa de rede). Depois de colocar, chame `avisar`.
    pub fn colocar(&mut self, indice: u16, pedaco: &Pedaco) {
        let d = self.descritores + 16 * indice as usize;
        escrever::<u64>(d, pedaco.fisico);
        escrever::<u32>(d + 8, pedaco.tamanho);
        escrever::<u16>(d + 12, if pedaco.escrita { 2 } else { 0 });
        escrever::<u16>(d + 14, 0);
        let posicao = self.proximo_disponivel % self.tamanho;
        escrever::<u16>(self.disponivel + 4 + 2 * posicao as usize, indice);
        fence(Ordering::SeqCst);
        self.proximo_disponivel = self.proximo_disponivel.wrapping_add(1);
        escrever::<u16>(self.disponivel + 2, self.proximo_disponivel);
    }

    /// Avisa o dispositivo de que há pedaços novos na fila.
    pub fn avisar(&self) {
        fence(Ordering::SeqCst);
        escrever::<u16>(self.aviso, self.indice);
    }

    /// Pega um pedaço que o dispositivo devolveu, se houver: o descritor e
    /// quantos bytes ele escreveu.
    pub fn colher(&mut self) -> Option<(u16, u32)> {
        fence(Ordering::SeqCst);
        if ler::<u16>(self.usados + 2) == self.ultimo_usado {
            return None;
        }
        let posicao = (self.ultimo_usado % self.tamanho) as usize;
        let elemento = self.usados + 4 + 8 * posicao;
        let indice = ler::<u32>(elemento) as u16;
        let tamanho = ler::<u32>(elemento + 4);
        self.ultimo_usado = self.ultimo_usado.wrapping_add(1);
        Some((indice, tamanho))
    }
}
