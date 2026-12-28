//! Memória do gerenciador de boot que o núcleo ainda usa depois do pulo:
//! as tabelas de páginas, as respostas do protocolo, o mapa de memória e a
//! pilha. É reservada de uma vez antes de sair dos serviços de boot do
//! UEFI, porque depois disso não dá para pedir mais memória.

use core::ptr::NonNull;

use uefi::boot::{self, AllocateType, MemoryType};

pub const PAGINA: u64 = 4096;

/// Para que é a memória reservada: no mapa que o núcleo recebe, a do
/// núcleo (a imagem, o initrd e a instalação) aparece como "núcleo e
/// módulos", e a do gerenciador de boot como "do carregador".
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Uso {
    Nucleo,
    Arranque,
}

/// Os pedaços reservados para o núcleo, para o mapa de memória.
///
/// Toda a memória é pedida ao UEFI como `LOADER_DATA`. Tipos próprios (da
/// faixa que a especificação deixa para os sistemas, a partir de
/// 0x8000_0000) seriam mais simples, mas o firmware do VirtualBox usa o tipo
/// como índice de uma tabela dele ao sair dos serviços de boot e cai numa
/// falta de página dentro do próprio firmware.
static mut DO_NUCLEO: [(u64, u64); 8] = [(0, 0); 8];
static mut QUANTOS_DO_NUCLEO: usize = 0;

/// Reserva `paginas` páginas zeradas e devolve o endereço físico (no UEFI,
/// o endereço físico é o mesmo que o virtual).
pub fn reservar_paginas(paginas: usize, uso: Uso) -> Result<u64, uefi::Error> {
    let ponteiro: NonNull<u8> =
        boot::allocate_pages(AllocateType::AnyPages, MemoryType::LOADER_DATA, paginas)?;
    // SEGURANÇA: as páginas acabaram de ser reservadas para nós.
    unsafe { core::ptr::write_bytes(ponteiro.as_ptr(), 0, paginas * PAGINA as usize) };
    let endereco = ponteiro.as_ptr() as u64;
    if uso == Uso::Nucleo {
        // SEGURANÇA: o gerenciador de boot roda num processador só, sem
        // interrupções que mexam nisto.
        unsafe {
            let n = QUANTOS_DO_NUCLEO;
            assert!(n < 8, "pedaços demais para o núcleo");
            DO_NUCLEO[n] = (endereco, paginas as u64 * PAGINA);
            QUANTOS_DO_NUCLEO = n + 1;
        }
    }
    Ok(endereco)
}

/// Os pedaços reservados com `Uso::Nucleo` (início e tamanho).
pub fn do_nucleo() -> impl Iterator<Item = (u64, u64)> {
    // SEGURANÇA: só lê (por cópia); ver `reservar_paginas`.
    let (lista, n) = unsafe { (DO_NUCLEO, QUANTOS_DO_NUCLEO) };
    lista.into_iter().take(n)
}

pub struct Arena {
    fim: u64,
    proximo: u64,
}

impl Arena {
    pub fn nova(paginas: usize) -> Result<Arena, uefi::Error> {
        let inicio = reservar_paginas(paginas, Uso::Arranque)?;
        Ok(Arena {
            fim: inicio + paginas as u64 * PAGINA,
            proximo: inicio,
        })
    }

    /// `tamanho` bytes zerados, alinhados a `alinhamento`. Para sem
    /// memória: a arena é calculada com folga.
    pub fn reservar(&mut self, tamanho: u64, alinhamento: u64) -> u64 {
        let inicio = self.proximo.next_multiple_of(alinhamento);
        let fim = inicio + tamanho;
        assert!(fim <= self.fim, "a memória do gerenciador de boot acabou");
        self.proximo = fim;
        inicio
    }

    pub fn pagina(&mut self) -> u64 {
        self.reservar(PAGINA, PAGINA)
    }

    /// Copia `bytes` para a arena e devolve onde ficaram.
    pub fn copiar(&mut self, bytes: &[u8]) -> u64 {
        let destino = self.reservar(bytes.len() as u64 + 1, 8);
        // SEGURANÇA: o pedaço é da arena e cabe os bytes (mais um zero, para
        // textos em C).
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), destino as *mut u8, bytes.len()) };
        destino
    }

    /// Escreve `valor` na arena e devolve onde ficou.
    pub fn guardar<T>(&mut self, valor: T) -> u64 {
        let destino = self.reservar(size_of::<T>() as u64, align_of::<T>() as u64);
        // SEGURANÇA: o pedaço é da arena, do tamanho e alinhamento de `T`.
        unsafe { (destino as *mut T).write(valor) };
        destino
    }
}
