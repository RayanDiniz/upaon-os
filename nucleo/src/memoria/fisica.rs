//! Gerenciador de memória física: sabe quais páginas de 4 KiB da RAM estão
//! livres.
//!
//! Usa um mapa de bits (um bit por página, 1 = ocupada) guardado na própria
//! RAM, no primeiro pedaço livre que couber. Pedidos de várias páginas
//! seguidas são atendidos (os drivers vão precisar disso para DMA).

use limine::memory_map::{Entry, EntryType};

use super::{TAMANHO_PAGINA, fisico_para_virtual};
use crate::trava::Trava;

struct Quadros {
    /// Mapa de bits, acessado pelo mapa direto da memória física.
    bits: *mut u64,
    palavras: usize,
    /// Número de páginas que o mapa cobre.
    paginas: usize,
    /// Páginas utilizáveis que o Limine entregou.
    utilizaveis: usize,
    livres: usize,
    /// Onde começar a procurar a próxima página livre.
    dica: usize,
}

// SEGURANÇA: o ponteiro aponta para memória reservada para o mapa por
// toda a vida do núcleo; o acesso passa sempre pela trava.
unsafe impl Send for Quadros {}

static QUADROS: Trava<Option<Quadros>> = Trava::new(None);

impl Quadros {
    fn palavra(&mut self, i: usize) -> &mut u64 {
        assert!(i < self.palavras);
        // SEGURANÇA: `i` está dentro do mapa de bits.
        unsafe { &mut *self.bits.add(i) }
    }

    fn ocupada(&mut self, pagina: usize) -> bool {
        *self.palavra(pagina / 64) & (1 << (pagina % 64)) != 0
    }

    fn marcar(&mut self, pagina: usize, ocupada: bool) {
        let bit = 1 << (pagina % 64);
        let palavra = self.palavra(pagina / 64);
        if ocupada {
            *palavra |= bit;
        } else {
            *palavra &= !bit;
        }
    }

    /// Procura `n` páginas livres seguidas, a primeira alinhada em
    /// `alinhamento` páginas.
    fn achar(&mut self, n: usize, alinhamento: usize) -> Option<usize> {
        let mut inicio = self.dica.next_multiple_of(alinhamento);
        let mut voltou = false;
        loop {
            if inicio + n > self.paginas {
                if voltou {
                    return None;
                }
                voltou = true;
                inicio = 0;
                continue;
            }
            // Atalho: palavra toda ocupada.
            if n == 1 && inicio.is_multiple_of(64) && *self.palavra(inicio / 64) == u64::MAX {
                inicio += 64;
                continue;
            }
            match (inicio..inicio + n).find(|&p| self.ocupada(p)) {
                None => return Some(inicio),
                Some(ocupada) => inicio = (ocupada + 1).next_multiple_of(alinhamento),
            }
        }
    }
}

/// Monta o mapa de bits a partir do mapa de memória do Limine. Só a
/// memória marcada como utilizável entra; a que o Limine ainda usa (tabelas
/// dele, a pilha do núcleo) fica de fora por enquanto.
pub fn iniciar(mapa: &[&Entry]) {
    let utilizaveis = || mapa.iter().filter(|e| e.entry_type == EntryType::USABLE);
    let fim = utilizaveis().map(|e| e.base + e.length).max().unwrap_or(0);
    let paginas = (fim / TAMANHO_PAGINA) as usize;
    let palavras = paginas.div_ceil(64);
    let bytes = (palavras * 8) as u64;
    let tamanho_mapa = bytes.next_multiple_of(TAMANHO_PAGINA);

    let lugar = utilizaveis()
        .find(|e| e.length >= tamanho_mapa)
        .expect("não há memória livre para o mapa de páginas");
    let bits = fisico_para_virtual(lugar.base) as *mut u64;
    // SEGURANÇA: o pedaço é memória livre do tamanho do mapa, acessível pelo
    // mapa direto do Limine.
    unsafe { core::ptr::write_bytes(bits, 0xFF, palavras) };

    let mut quadros = Quadros {
        bits,
        palavras,
        paginas,
        utilizaveis: 0,
        livres: 0,
        dica: 0,
    };
    for entrada in utilizaveis() {
        let primeira = entrada.base.div_ceil(TAMANHO_PAGINA) as usize;
        let ultima = ((entrada.base + entrada.length) / TAMANHO_PAGINA) as usize;
        for pagina in primeira..ultima {
            quadros.marcar(pagina, false);
        }
        quadros.utilizaveis += ultima.saturating_sub(primeira);
    }
    // O próprio mapa de bits e a página física 0 ficam ocupados.
    let primeira = (lugar.base / TAMANHO_PAGINA) as usize;
    for pagina in primeira..primeira + (tamanho_mapa / TAMANHO_PAGINA) as usize {
        quadros.marcar(pagina, true);
    }
    quadros.marcar(0, true);
    // Uma página abaixo de 1 MiB para o trampolim que acorda os outros
    // processadores (eles começam no modo de 16 bits).
    if let Some(p) = (1..256).find(|&p| p < paginas && !quadros.ocupada(p)) {
        quadros.marcar(p, true);
        TRAMPOLIM.store(
            p as u64 * TAMANHO_PAGINA,
            core::sync::atomic::Ordering::Relaxed,
        );
    }
    quadros.livres = (0..paginas).filter(|&p| !quadros.ocupada(p)).count();
    *QUADROS.pegar() = Some(quadros);
}

static TRAMPOLIM: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// A página física abaixo de 1 MiB reservada para o trampolim dos outros
/// processadores, se houve uma livre.
#[cfg_attr(target_arch = "aarch64", allow(dead_code))] // só os vários processadores do x86_64
pub fn pagina_trampolim() -> Option<u64> {
    match TRAMPOLIM.load(core::sync::atomic::Ordering::Relaxed) {
        0 => None,
        p => Some(p),
    }
}

/// Reserva `n` páginas físicas seguidas e devolve o endereço da primeira.
pub fn alocar(n: usize) -> Option<u64> {
    alocar_alinhado(n, 1)
}

/// Como `alocar`, com a primeira página alinhada em `alinhamento` páginas.
pub fn alocar_alinhado(n: usize, alinhamento: usize) -> Option<u64> {
    let mut guarda = QUADROS.pegar();
    let quadros = guarda.as_mut()?;
    let inicio = quadros.achar(n, alinhamento.max(1))?;
    for pagina in inicio..inicio + n {
        quadros.marcar(pagina, true);
    }
    quadros.livres -= n;
    quadros.dica = inicio + n;
    Some(inicio as u64 * TAMANHO_PAGINA)
}

/// Reserva `n` páginas seguidas, já zeradas.
pub fn alocar_zerada(n: usize) -> Option<u64> {
    let fisico = alocar(n)?;
    // SEGURANÇA: as páginas acabaram de ser reservadas e ficam no mapa
    // direto da memória física.
    unsafe {
        core::ptr::write_bytes(
            fisico_para_virtual(fisico) as *mut u8,
            0,
            n * TAMANHO_PAGINA as usize,
        )
    };
    Some(fisico)
}

/// Devolve `n` páginas seguidas reservadas antes com `alocar`.
pub fn liberar(fisico: u64, n: usize) {
    let mut guarda = QUADROS.pegar();
    let quadros = guarda.as_mut().expect("memória física ainda não iniciada");
    let inicio = (fisico / TAMANHO_PAGINA) as usize;
    for pagina in inicio..inicio + n {
        assert!(
            quadros.ocupada(pagina),
            "página física {:#x} liberada sem estar reservada",
            pagina as u64 * TAMANHO_PAGINA
        );
        quadros.marcar(pagina, false);
    }
    quadros.livres += n;
    quadros.dica = quadros.dica.min(inicio);
}

/// (páginas utilizáveis, páginas livres agora).
pub fn contagem() -> (usize, usize) {
    QUADROS
        .pegar()
        .as_ref()
        .map_or((0, 0), |q| (q.utilizaveis, q.livres))
}
