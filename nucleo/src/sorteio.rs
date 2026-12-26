//! O sorteio do núcleo: números imprevisíveis para os programas (chamada
//! `aleatorio`), bons para chaves de criptografia e para o TLS.
//!
//! É um gerador ChaCha20 com troca de chave depois de cada pedido (como o
//! do Linux e o "fast key erasure" de D. J. Bernstein): quem descobrir o
//! estado depois não reconstrói o que já saiu. A semente vem da fonte
//! virtio-rng (o sorteio do computador, no QEMU), que também é misturada
//! de novo de tempos em tempos. Sem essa fonte, o núcleo mistura os
//! contadores do processador e avisa no boot: aí o sorteio não serve para
//! chaves.

use crate::drivers::virtio_rng::FonteVirtio;
use crate::trava::Trava;

struct Estado {
    chave: [u32; 8],
    contador: u64,
    fonte: Option<FonteVirtio>,
    pedidos: u32,
    semeado: bool,
}

static ESTADO: Trava<Estado> = Trava::new(Estado {
    chave: [
        0x5550_414f,
        0x4e00_0001,
        0x5a69_6e69,
        0x6454_6563,
        0x6800_0000,
        0,
        0,
        0,
    ],
    contador: 0,
    fonte: None,
    pedidos: 0,
    semeado: false,
});

/// Quantos pedidos até misturar de novo a fonte de entropia.
const PEDIDOS_POR_MISTURA: u32 = 64;

fn quarto(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

/// Um bloco de 64 bytes do ChaCha20 (RFC 8439) com a chave, o contador e o
/// nonce zero.
pub fn bloco_chacha20(chave: &[u32; 8], contador: u64) -> [u8; 64] {
    let mut inicio = [0u32; 16];
    inicio[..4].copy_from_slice(&[0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574]);
    inicio[4..12].copy_from_slice(chave);
    inicio[12] = contador as u32;
    inicio[13] = (contador >> 32) as u32;
    let mut s = inicio;
    for _ in 0..10 {
        quarto(&mut s, 0, 4, 8, 12);
        quarto(&mut s, 1, 5, 9, 13);
        quarto(&mut s, 2, 6, 10, 14);
        quarto(&mut s, 3, 7, 11, 15);
        quarto(&mut s, 0, 5, 10, 15);
        quarto(&mut s, 1, 6, 11, 12);
        quarto(&mut s, 2, 7, 8, 13);
        quarto(&mut s, 3, 4, 9, 14);
    }
    let mut saida = [0u8; 64];
    for i in 0..16 {
        saida[4 * i..4 * i + 4].copy_from_slice(&s[i].wrapping_add(inicio[i]).to_le_bytes());
    }
    saida
}

impl Estado {
    /// Mistura bytes na chave: a chave nova é um bloco do ChaCha20 com a
    /// chave velha e os bytes juntados.
    fn misturar(&mut self, bytes: &[u8]) {
        for (i, pedaco) in bytes.chunks(4).enumerate() {
            let mut p = [0u8; 4];
            p[..pedaco.len()].copy_from_slice(pedaco);
            self.chave[i % 8] ^= u32::from_le_bytes(p);
        }
        self.trocar_chave();
    }

    fn trocar_chave(&mut self) {
        let bloco = bloco_chacha20(&self.chave, u64::MAX - self.contador);
        for i in 0..8 {
            self.chave[i] = u32::from_le_bytes(bloco[4 * i..4 * i + 4].try_into().unwrap());
        }
        self.contador = 0;
    }

    fn da_fonte(&mut self) {
        if let Some(fonte) = self.fonte.as_mut() {
            let mut bytes = [0u8; 64];
            let n = fonte.ler(&mut bytes);
            if n >= 32 {
                self.semeado = true;
            }
            self.misturar(&bytes[..n]);
        }
    }

    fn encher(&mut self, destino: &mut [u8]) {
        self.pedidos += 1;
        if self.pedidos >= PEDIDOS_POR_MISTURA {
            self.pedidos = 0;
            self.da_fonte();
        }
        // Os contadores também entram em cada pedido; não fazem mal.
        let ciclos = crate::arq::contador_ciclos();
        self.chave[7] ^= ciclos as u32;
        self.chave[6] ^= (ciclos >> 32) as u32;
        for pedaco in destino.chunks_mut(64) {
            let bloco = bloco_chacha20(&self.chave, self.contador);
            self.contador += 1;
            pedaco.copy_from_slice(&bloco[..pedaco.len()]);
        }
        self.trocar_chave();
    }
}

/// Liga a fonte de entropia (chamado pelos drivers no boot).
pub fn usar_fonte(fonte: FonteVirtio) {
    let mut e = ESTADO.pegar();
    e.fonte = Some(fonte);
    e.da_fonte();
}

/// Começa o sorteio: mistura o que houver. Devolve se a semente veio de uma
/// fonte de verdade.
pub fn iniciar() -> bool {
    let mut e = ESTADO.pegar();
    let ciclos = crate::arq::contador_ciclos();
    let relogio = crate::tempo::agora();
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&ciclos.to_le_bytes());
    bytes[8..].copy_from_slice(&relogio.to_le_bytes());
    e.misturar(&bytes);
    e.semeado
}

/// Enche `destino` com bytes sorteados.
pub fn encher(destino: &mut [u8]) {
    ESTADO.pegar().encher(destino);
}
