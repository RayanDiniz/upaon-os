//! Tabelas de páginas do núcleo, montadas pelo próprio Upaon.
//!
//! As duas arquiteturas usam o mesmo desenho: páginas de 4 KiB e quatro
//! níveis de tabela com 512 entradas cada (nível 0 no topo, nível 3 com as
//! páginas de 4 KiB; o nível 2 também aceita páginas de 2 MiB). Só o
//! formato de cada entrada muda, e ele fica em `arq::mmu`.

use super::{TAMANHO_PAGINA, fisica, fisico_para_virtual};
use crate::arq::mmu;

/// O que uma região guarda, e portanto as permissões dela.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tipo {
    /// Código do núcleo: só leitura e execução.
    Codigo,
    /// Dados que não mudam: só leitura.
    Leitura,
    /// Dados comuns: leitura e escrita, sem execução.
    Dados,
    /// Registros de hardware: sem cache, sem execução.
    Dispositivo,
    /// Memória da tela: escrita combinada, sem execução.
    Tela,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Erro {
    SemMemoria,
    JaMapeado,
}

/// Nível das páginas de 4 KiB.
const NIVEL_4K: usize = 3;
/// Nível das páginas de 2 MiB.
const NIVEL_2M: usize = 2;
const TAMANHO_2M: u64 = 2 * 1024 * 1024;

fn indice(virtual_: u64, nivel: usize) -> usize {
    ((virtual_ >> (39 - 9 * nivel)) & 0x1FF) as usize
}

fn entradas(fisico: u64) -> &'static mut [u64; 512] {
    // SEGURANÇA: `fisico` é uma página de tabela reservada pelo núcleo e
    // fica no mapa direto da memória física.
    unsafe { &mut *(fisico_para_virtual(fisico) as *mut [u64; 512]) }
}

/// Um espaço de endereços: a raiz das tabelas de páginas.
pub struct Tabela {
    raiz: u64,
}

impl Tabela {
    pub fn nova() -> Result<Self, Erro> {
        Ok(Self {
            raiz: fisica::alocar_zerada(1).ok_or(Erro::SemMemoria)?,
        })
    }

    /// Endereço físico da tabela do topo (vai para o CR3 ou o TTBR1).
    pub fn raiz(&self) -> u64 {
        self.raiz
    }

    /// Mapeia `tamanho` bytes a partir de `virtual_` para `fisico`. Usa
    /// páginas de 2 MiB onde os endereços permitem.
    pub fn mapear(
        &mut self,
        virtual_: u64,
        fisico: u64,
        tamanho: u64,
        tipo: Tipo,
    ) -> Result<(), Erro> {
        assert!(
            virtual_.is_multiple_of(TAMANHO_PAGINA)
                && fisico.is_multiple_of(TAMANHO_PAGINA)
                && tamanho.is_multiple_of(TAMANHO_PAGINA),
            "mapa fora do alinhamento de página: {virtual_:#x} -> {fisico:#x} ({tamanho:#x})"
        );
        let mut feito = 0;
        while feito < tamanho {
            let (v, f, resta) = (virtual_ + feito, fisico + feito, tamanho - feito);
            let nivel = if v.is_multiple_of(TAMANHO_2M)
                && f.is_multiple_of(TAMANHO_2M)
                && resta >= TAMANHO_2M
            {
                NIVEL_2M
            } else {
                NIVEL_4K
            };
            self.mapear_uma(v, f, nivel, tipo)?;
            feito += if nivel == NIVEL_2M {
                TAMANHO_2M
            } else {
                TAMANHO_PAGINA
            };
        }
        mmu::sincronizar();
        Ok(())
    }

    fn mapear_uma(
        &mut self,
        virtual_: u64,
        fisico: u64,
        nivel_folha: usize,
        tipo: Tipo,
    ) -> Result<(), Erro> {
        let mut tabela = self.raiz;
        for nivel in 0..nivel_folha {
            let entrada = &mut entradas(tabela)[indice(virtual_, nivel)];
            if !mmu::valida(*entrada) {
                let nova = fisica::alocar_zerada(1).ok_or(Erro::SemMemoria)?;
                *entrada = mmu::entrada_tabela(nova);
            } else if !mmu::aponta_tabela(*entrada, nivel) {
                return Err(Erro::JaMapeado);
            }
            tabela = mmu::endereco(*entrada);
        }
        let entrada = &mut entradas(tabela)[indice(virtual_, nivel_folha)];
        if mmu::valida(*entrada) {
            return Err(Erro::JaMapeado);
        }
        *entrada = mmu::entrada_folha(fisico, nivel_folha, tipo);
        Ok(())
    }

    /// Desfaz o mapa de uma página de 4 KiB e devolve o endereço físico
    /// que ela usava. As tabelas intermediárias ficam.
    pub fn desmapear(&mut self, virtual_: u64) -> Option<u64> {
        let mut tabela = self.raiz;
        for nivel in 0..NIVEL_4K {
            let entrada = entradas(tabela)[indice(virtual_, nivel)];
            if !mmu::valida(entrada) || !mmu::aponta_tabela(entrada, nivel) {
                return None;
            }
            tabela = mmu::endereco(entrada);
        }
        let entrada = &mut entradas(tabela)[indice(virtual_, NIVEL_4K)];
        if !mmu::valida(*entrada) {
            return None;
        }
        let fisico = mmu::endereco(*entrada);
        *entrada = 0;
        mmu::invalidar(virtual_);
        Some(fisico)
    }

    /// Endereço físico por trás de um endereço virtual, se estiver mapeado.
    pub fn traduzir(&self, virtual_: u64) -> Option<u64> {
        let mut tabela = self.raiz;
        for nivel in 0..=NIVEL_4K {
            let entrada = entradas(tabela)[indice(virtual_, nivel)];
            if !mmu::valida(entrada) {
                return None;
            }
            if nivel == NIVEL_4K || !mmu::aponta_tabela(entrada, nivel) {
                let tamanho = 1u64 << (39 - 9 * nivel);
                // A máscara tira bits de atributo que, nas páginas grandes do x86,
                // ficam no meio do endereço (o bit PAT).
                let base = mmu::endereco(entrada) & !(tamanho - 1);
                return Some(base + (virtual_ & (tamanho - 1)));
            }
            tabela = mmu::endereco(entrada);
        }
        None
    }
}
