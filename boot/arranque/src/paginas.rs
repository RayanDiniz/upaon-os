//! As tabelas de páginas com que o núcleo começa: a memória física inteira
//! no mapa direto (HHDM), a imagem do núcleo no endereço sorteado, e a
//! memória física também no próprio endereço (para o gerenciador de boot
//! continuar rodando no instante em que troca de tabela). Páginas de
//! 2 MiB, menos a imagem do núcleo, em páginas de 4 KiB. É o mesmo formato
//! de 4 níveis nas duas arquiteturas; muda só o significado dos bits.

use crate::arena::{Arena, PAGINA};

pub const DOIS_MIB: u64 = 2 * 1024 * 1024;
const MASCARA: u64 = 0x000F_FFFF_FFFF_F000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    /// Memória comum, com cache.
    Normal,
    /// Registros de aparelhos (no ARM, sem cache nem reordenação). Ainda
    /// não usado: os aparelhos ficam fora do mapa direto, como no Limine.
    #[allow(dead_code)]
    Aparelho,
}

#[cfg(target_arch = "x86_64")]
mod bits {
    use super::Tipo;
    const PRESENTE: u64 = 1;
    const ESCRITA: u64 = 1 << 1;
    const GRANDE: u64 = 1 << 7;
    pub fn tabela(fisico: u64) -> u64 {
        fisico | PRESENTE | ESCRITA
    }
    pub fn grande(fisico: u64, _tipo: Tipo) -> u64 {
        fisico | PRESENTE | ESCRITA | GRANDE
    }
    pub fn pagina(fisico: u64, _tipo: Tipo) -> u64 {
        fisico | PRESENTE | ESCRITA
    }
    pub fn valida(entrada: u64) -> bool {
        entrada & PRESENTE != 0
    }
}

#[cfg(target_arch = "aarch64")]
mod bits {
    use super::Tipo;
    const VALIDA: u64 = 1;
    const TABELA_OU_PAGINA: u64 = 1 << 1;
    /// Índice 0 do MAIR: memória comum; índice 1: aparelhos.
    const fn atributo(tipo: Tipo) -> u64 {
        match tipo {
            Tipo::Normal => 0,
            Tipo::Aparelho => 1 << 2,
        }
    }
    /// Compartilhada entre os processadores (inner shareable).
    const COMPARTILHADA: u64 = 3 << 8;
    /// Já acessada (sem isso, o primeiro acesso dá falha).
    const ACESSADA: u64 = 1 << 10;
    /// Programas (EL0) não executam daqui.
    const UXN: u64 = 1 << 54;
    const PXN: u64 = 1 << 53;
    pub fn tabela(fisico: u64) -> u64 {
        fisico | VALIDA | TABELA_OU_PAGINA
    }
    fn comum(tipo: Tipo) -> u64 {
        let execucao = match tipo {
            Tipo::Normal => UXN,
            Tipo::Aparelho => UXN | PXN,
        };
        atributo(tipo) | COMPARTILHADA | ACESSADA | execucao
    }
    pub fn grande(fisico: u64, tipo: Tipo) -> u64 {
        fisico | VALIDA | comum(tipo)
    }
    pub fn pagina(fisico: u64, tipo: Tipo) -> u64 {
        fisico | VALIDA | TABELA_OU_PAGINA | comum(tipo)
    }
    pub fn valida(entrada: u64) -> bool {
        entrada & VALIDA != 0
    }
}

fn indice(virtual_: u64, nivel: usize) -> usize {
    ((virtual_ >> (39 - 9 * nivel as u64)) & 0x1FF) as usize
}

fn entradas(tabela: u64) -> &'static mut [u64; 512] {
    // SEGURANÇA: as tabelas são páginas da arena, no próprio endereço.
    unsafe { &mut *(tabela as *mut [u64; 512]) }
}

/// Uma árvore de tabelas (uma raiz).
pub struct Arvore {
    pub raiz: u64,
}

impl Arvore {
    pub fn nova(arena: &mut Arena) -> Arvore {
        Arvore {
            raiz: arena.pagina(),
        }
    }

    /// A tabela do nível `ate` que cobre `virtual_`, criando as do meio.
    fn tabela(&mut self, arena: &mut Arena, virtual_: u64, ate: usize) -> u64 {
        let mut tabela = self.raiz;
        for nivel in 0..ate {
            let entrada = &mut entradas(tabela)[indice(virtual_, nivel)];
            if !bits::valida(*entrada) {
                *entrada = bits::tabela(arena.pagina());
            }
            tabela = *entrada & MASCARA;
        }
        tabela
    }

    /// Mapeia `[fisico, fisico + tamanho)` em `virtual_` com páginas de
    /// 2 MiB (os limites são arredondados para fora).
    pub fn mapear_grande(
        &mut self,
        arena: &mut Arena,
        virtual_: u64,
        fisico: u64,
        tamanho: u64,
        tipo: Tipo,
    ) {
        let comeco = fisico & !(DOIS_MIB - 1);
        let fim = (fisico + tamanho).next_multiple_of(DOIS_MIB);
        let deslocamento = virtual_.wrapping_sub(fisico);
        for fis in (comeco..fim).step_by(DOIS_MIB as usize) {
            let virt = fis.wrapping_add(deslocamento);
            let tabela = self.tabela(arena, virt, 2);
            let entrada = &mut entradas(tabela)[indice(virt, 2)];
            if !bits::valida(*entrada) {
                *entrada = bits::grande(fis, tipo);
            }
        }
    }

    /// Mapeia `[fisico, fisico + tamanho)` em `virtual_` com páginas de
    /// 4 KiB.
    pub fn mapear(&mut self, arena: &mut Arena, virtual_: u64, fisico: u64, tamanho: u64) {
        for i in (0..tamanho.next_multiple_of(PAGINA)).step_by(PAGINA as usize) {
            let virt = virtual_ + i;
            let tabela = self.tabela(arena, virt, 3);
            entradas(tabela)[indice(virt, 3)] = bits::pagina(fisico + i, Tipo::Normal);
        }
    }
}
