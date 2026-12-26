//! Memória do gerenciador de boot que o núcleo ainda usa depois do pulo:
//! as tabelas de páginas, as respostas do protocolo, o mapa de memória e a
//! pilha. É reservada de uma vez antes de sair dos serviços de boot do
//! UEFI, porque depois disso não dá para pedir mais memória.

use core::ptr::NonNull;

use uefi::boot::{self, AllocateType, MemoryType};

/// Os tipos de memória próprios do Upaon no mapa do UEFI, para o mapa que
/// o núcleo recebe dizer o que é cada pedaço.
pub const MEMORIA_NUCLEO: MemoryType = MemoryType::custom(0x8000_5501);
pub const MEMORIA_ARRANQUE: MemoryType = MemoryType::custom(0x8000_5502);

pub const PAGINA: u64 = 4096;

/// Reserva `paginas` páginas zeradas do tipo `tipo` e devolve o endereço
/// físico (no UEFI, o endereço físico é o mesmo que o virtual).
pub fn reservar_paginas(paginas: usize, tipo: MemoryType) -> Result<u64, uefi::Error> {
    let ponteiro: NonNull<u8> = boot::allocate_pages(AllocateType::AnyPages, tipo, paginas)?;
    // SEGURANÇA: as páginas acabaram de ser reservadas para nós.
    unsafe { core::ptr::write_bytes(ponteiro.as_ptr(), 0, paginas * PAGINA as usize) };
    Ok(ponteiro.as_ptr() as u64)
}

pub struct Arena {
    fim: u64,
    proximo: u64,
}

impl Arena {
    pub fn nova(paginas: usize) -> Result<Arena, uefi::Error> {
        let inicio = reservar_paginas(paginas, MEMORIA_ARRANQUE)?;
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
