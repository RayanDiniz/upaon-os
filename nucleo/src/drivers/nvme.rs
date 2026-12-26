//! Discos NVMe (Etapa 11): os SSDs dos PCs e notebooks de hoje, ligados
//! direto no PCI Express. O QEMU tem (`-device nvme`) e o VirtualBox também.
//!
//! O controlador conversa por filas na memória: o Upaon escreve comandos de
//! 64 bytes numa fila de envio, avisa por um registro (a "campainha") e lê
//! as respostas de 16 bytes numa fila de respostas. Há um par de filas de
//! administração, para identificar o disco e criar as outras, e um par para
//! ler e escrever. Um comando de cada vez, olhando a fila de respostas (sem
//! interrupções, por enquanto), como nos outros discos.
//!
//! Por enquanto só o primeiro espaço de nomes (o disco inteiro, na prática)
//! e só setores de 512 bytes.

use alloc::sync::Arc;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use super::pci::Funcao;
use crate::hal::armazenamento::{Disco, ErroDisco, TAMANHO_SETOR};
use crate::memoria::{self, TAMANHO_PAGINA, fisica};
use crate::trava::Trava;

/// Classe PCI 01 (armazenamento), subclasse 08 (memória não volátil),
/// interface 02 (NVMe).
const CLASSE_NVME: u32 = 0x01_08_02;

const CAP: usize = 0x00;
const CC: usize = 0x14;
const CSTS: usize = 0x1C;
const AQA: usize = 0x24;
const ASQ: usize = 0x28;
const ACQ: usize = 0x30;
/// CC: ligado, filas de 64 e 16 bytes, páginas de 4 KiB.
const CC_LIGAR: u32 = 1 | 6 << 16 | 4 << 20;
const CSTS_PRONTO: u32 = 1;
const CSTS_FALHA: u32 = 1 << 1;

const ADM_CRIAR_FILA_ENVIO: u8 = 0x01;
const ADM_CRIAR_FILA_RESPOSTAS: u8 = 0x05;
const ADM_IDENTIFICAR: u8 = 0x06;
const ES_DESCARREGAR: u8 = 0x00;
const ES_ESCREVER: u8 = 0x01;
const ES_LER: u8 = 0x02;

/// Entradas de cada fila (uma página de envio: 64 x 64 bytes).
const ENTRADAS: u16 = 64;
/// Espaço de troca: 64 KiB por comando, como nos outros discos.
const PAGINAS_DADOS: usize = 16;
const MAXIMO_POR_PEDIDO: usize = PAGINAS_DADOS * TAMANHO_PAGINA as usize;

pub fn reconhece(funcao: &Funcao) -> bool {
    funcao.ler32(0x08) >> 8 == CLASSE_NVME
}

/// Um par de filas: a de envio e a de respostas.
struct Par {
    envio: u64,
    respostas: u64,
    /// Campainhas: a da fila de envio e a da fila de respostas.
    campainha_envio: usize,
    campainha_respostas: usize,
    fim_envio: u16,
    comeco_respostas: u16,
    /// A fase que as respostas novas trazem (troca a cada volta na fila).
    fase: bool,
    proximo_id: u16,
}

impl Par {
    fn novo(registros: usize, fila: usize, passo: usize) -> Result<Self, &'static str> {
        Ok(Par {
            envio: fisica::alocar_zerada(1).ok_or("sem memória para o disco")?,
            respostas: fisica::alocar_zerada(1).ok_or("sem memória para o disco")?,
            campainha_envio: registros + 0x1000 + (2 * fila) * passo,
            campainha_respostas: registros + 0x1000 + (2 * fila + 1) * passo,
            fim_envio: 0,
            comeco_respostas: 0,
            fase: true,
            proximo_id: 0,
        })
    }

    /// Manda um comando e espera a resposta. `palavras` são as palavras 10
    /// a 15 do comando.
    fn comando(
        &mut self,
        codigo: u8,
        espaco: u32,
        prp1: u64,
        prp2: u64,
        palavras: [u32; 6],
    ) -> Result<(), ErroDisco> {
        let id = self.proximo_id;
        self.proximo_id = self.proximo_id.wrapping_add(1);
        let entrada =
            memoria::fisico_para_virtual(self.envio + self.fim_envio as u64 * 64) as *mut u32;
        // SEGURANÇA: a fila é deste par e está no mapa direto; o controlador
        // só lê a entrada depois da campainha.
        unsafe {
            core::ptr::write_bytes(entrada as *mut u8, 0, 64);
            write_volatile(entrada, codigo as u32 | (id as u32) << 16);
            write_volatile(entrada.add(1), espaco);
            write_volatile(entrada.add(6), prp1 as u32);
            write_volatile(entrada.add(7), (prp1 >> 32) as u32);
            write_volatile(entrada.add(8), prp2 as u32);
            write_volatile(entrada.add(9), (prp2 >> 32) as u32);
            for (i, p) in palavras.iter().enumerate() {
                write_volatile(entrada.add(10 + i), *p);
            }
        }
        fence(Ordering::SeqCst);
        self.fim_envio = (self.fim_envio + 1) % ENTRADAS;
        // SEGURANÇA: a campainha é um registro do controlador.
        unsafe { write_volatile(self.campainha_envio as *mut u32, self.fim_envio as u32) };

        let resposta =
            memoria::fisico_para_virtual(self.respostas + self.comeco_respostas as u64 * 16)
                as *const u32;
        for _ in 0..50_000_000u64 {
            // SEGURANÇA: a fila de respostas é deste par.
            let estado = unsafe { read_volatile(resposta.add(3)) };
            if (estado >> 16) & 1 == self.fase as u32 {
                fence(Ordering::SeqCst);
                self.comeco_respostas = (self.comeco_respostas + 1) % ENTRADAS;
                if self.comeco_respostas == 0 {
                    self.fase = !self.fase;
                }
                // SEGURANÇA: a mesma de cima.
                unsafe {
                    write_volatile(
                        self.campainha_respostas as *mut u32,
                        self.comeco_respostas as u32,
                    )
                };
                // Bits 17 a 31: o código do resultado (0 é sucesso).
                return if estado >> 17 == 0 {
                    Ok(())
                } else {
                    Err(ErroDisco::Falhou)
                };
            }
            core::hint::spin_loop();
        }
        Err(ErroDisco::SemResposta)
    }
}

struct Estado {
    es: Par,
    /// Espaço de troca (`PAGINAS_DADOS` páginas seguidas) e a lista de
    /// páginas dele (PRP) a partir da segunda.
    dados: u64,
    lista_paginas: u64,
}

pub struct DiscoNvme {
    setores: u64,
    estado: Trava<Estado>,
}

pub fn ligar(funcao: &Funcao) -> Result<Arc<dyn Disco>, &'static str> {
    let base = funcao
        .janela(0)
        .ok_or("o controlador NVMe não tem a janela de registros")?;
    funcao.ligar();
    let registros = memoria::mapear_dispositivo(base, 0x2000);
    let ler32 = |r: usize| -> u32 {
        // SEGURANÇA: registro do controlador, mapeado como dispositivo.
        unsafe { read_volatile((registros + r) as *const u32) }
    };
    let escrever32 = |r: usize, v: u32| {
        // SEGURANÇA: a mesma de `ler32`.
        unsafe { write_volatile((registros + r) as *mut u32, v) }
    };
    let escrever64 = |r: usize, v: u64| {
        escrever32(r, v as u32);
        escrever32(r + 4, (v >> 32) as u32);
    };
    let cap = ler32(CAP) as u64 | (ler32(CAP + 4) as u64) << 32;
    let passo = 4usize << ((cap >> 32) & 0xF);
    let esperar = |pronto: bool| -> Result<(), &'static str> {
        for _ in 0..50_000_000u64 {
            let estado = ler32(CSTS);
            if estado & CSTS_FALHA != 0 {
                return Err("o controlador NVMe avisou uma falha");
            }
            if (estado & CSTS_PRONTO != 0) == pronto {
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err("o controlador NVMe não respondeu")
    };

    // Desliga, aponta as filas de administração e liga de novo.
    escrever32(CC, 0);
    esperar(false)?;
    let mut adm = Par::novo(registros, 0, passo)?;
    escrever32(AQA, (ENTRADAS as u32 - 1) << 16 | (ENTRADAS as u32 - 1));
    escrever64(ASQ, adm.envio);
    escrever64(ACQ, adm.respostas);
    escrever32(CC, CC_LIGAR);
    esperar(true)?;

    let dados = fisica::alocar_zerada(PAGINAS_DADOS).ok_or("sem memória para o disco")?;
    let lista_paginas = fisica::alocar_zerada(1).ok_or("sem memória para o disco")?;
    let lista = memoria::fisico_para_virtual(lista_paginas) as *mut u64;
    for i in 1..PAGINAS_DADOS {
        // SEGURANÇA: a página da lista é deste disco.
        unsafe { write_volatile(lista.add(i - 1), dados + i as u64 * TAMANHO_PAGINA) };
    }

    // Identifica o espaço de nomes 1: o tamanho e o tamanho do setor.
    adm.comando(ADM_IDENTIFICAR, 1, dados, 0, [0, 0, 0, 0, 0, 0])
        .map_err(|_| "o disco NVMe não respondeu à identificação")?;
    let id = memoria::fisico_para_virtual(dados) as *const u8;
    // SEGURANÇA: a identificação (4 KiB) está no espaço de troca.
    let (setores, formato) = unsafe {
        let setores = read_volatile(id as *const u64);
        let indice = (read_volatile(id.add(26)) & 0xF) as usize;
        (
            setores,
            read_volatile(id.add(128 + 4 * indice) as *const u32),
        )
    };
    if (formato >> 16) & 0xFF != 9 {
        return Err("o disco NVMe usa setores que não são de 512 bytes (ainda não aceito)");
    }

    // O par de filas de leitura e escrita (fila 1).
    let es = Par::novo(registros, 1, passo)?;
    let tamanho = (ENTRADAS as u32 - 1) << 16 | 1;
    adm.comando(
        ADM_CRIAR_FILA_RESPOSTAS,
        0,
        es.respostas,
        0,
        [tamanho, 1, 0, 0, 0, 0],
    )
    .map_err(|_| "o disco NVMe não criou a fila de respostas")?;
    adm.comando(
        ADM_CRIAR_FILA_ENVIO,
        0,
        es.envio,
        0,
        [tamanho, 1 << 16 | 1, 0, 0, 0, 0],
    )
    .map_err(|_| "o disco NVMe não criou a fila de envio")?;

    Ok(Arc::new(DiscoNvme {
        setores,
        estado: Trava::new(Estado {
            es,
            dados,
            lista_paginas,
        }),
    }))
}

impl Estado {
    /// Lê ou escreve `bytes` bytes a partir do `setor`, pelo espaço de troca.
    fn pedido(&mut self, codigo: u8, setor: u64, bytes: usize) -> Result<(), ErroDisco> {
        let paginas = bytes.div_ceil(TAMANHO_PAGINA as usize);
        // Uma página: só PRP1. Duas: PRP2 é a segunda. Mais: PRP2 aponta
        // para a lista das páginas a partir da segunda.
        let prp2 = match paginas {
            0 | 1 => 0,
            2 => self.dados + TAMANHO_PAGINA,
            _ => self.lista_paginas,
        };
        let setores = (bytes / TAMANHO_SETOR) as u32;
        self.es.comando(
            codigo,
            1,
            self.dados,
            prp2,
            [
                setor as u32,
                (setor >> 32) as u32,
                setores.saturating_sub(1),
                0,
                0,
                0,
            ],
        )
    }

    fn troca(&self) -> *mut u8 {
        memoria::fisico_para_virtual(self.dados) as *mut u8
    }
}

impl Disco for DiscoNvme {
    fn setores(&self) -> u64 {
        self.setores
    }

    fn so_leitura(&self) -> bool {
        false
    }

    fn ler(&self, setor: u64, destino: &mut [u8]) -> Result<(), ErroDisco> {
        conferir(self.setores, setor, destino.len())?;
        let mut estado = self.estado.pegar();
        for (i, pedaco) in destino.chunks_mut(MAXIMO_POR_PEDIDO).enumerate() {
            let inicio = setor + (i * MAXIMO_POR_PEDIDO / TAMANHO_SETOR) as u64;
            estado.pedido(ES_LER, inicio, pedaco.len())?;
            // SEGURANÇA: o espaço de troca tem `MAXIMO_POR_PEDIDO` bytes.
            unsafe {
                core::ptr::copy_nonoverlapping(estado.troca(), pedaco.as_mut_ptr(), pedaco.len())
            };
        }
        Ok(())
    }

    fn escrever(&self, setor: u64, origem: &[u8]) -> Result<(), ErroDisco> {
        conferir(self.setores, setor, origem.len())?;
        let mut estado = self.estado.pegar();
        for (i, pedaco) in origem.chunks(MAXIMO_POR_PEDIDO).enumerate() {
            let inicio = setor + (i * MAXIMO_POR_PEDIDO / TAMANHO_SETOR) as u64;
            // SEGURANÇA: a mesma de `ler`.
            unsafe {
                core::ptr::copy_nonoverlapping(pedaco.as_ptr(), estado.troca(), pedaco.len())
            };
            estado.pedido(ES_ESCREVER, inicio, pedaco.len())?;
        }
        Ok(())
    }

    fn descarregar(&self) -> Result<(), ErroDisco> {
        self.estado
            .pegar()
            .es
            .comando(ES_DESCARREGAR, 1, 0, 0, [0; 6])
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
