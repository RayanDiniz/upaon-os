//! As fontes de verdade: a Inter, a Noto Sans e a JetBrains Mono do pacote
//! `fontes`, desenhadas pela `zinidtech-desenho` (Etapa 12e).
//!
//! Cada fonte é lida do disco na primeira vez que alguém escreve com ela e
//! fica na memória do programa até o fim. As letras já desenhadas ficam num
//! cache por tamanho (um `Escritor` para cada estilo e tamanho), então a
//! segunda vez que uma letra aparece custa só a cópia.
//!
//! Sem o pacote (um disco antigo, ou um arquivo estragado), nada aqui
//! funciona e a `Superficie` volta para a fonte de emergência `font8x8`.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::UnsafeCell;

use zinidtech_desenho::{Cor, Escritor, Fonte};

/// Onde o pacote `fontes` põe os arquivos.
pub const PASTA: &str = "/sistema/atual/dados/fontes";

/// O estilo do texto, que escolhe a fonte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estilo {
    /// A Inter Regular, da interface.
    Normal,
    /// A Inter SemiBold, dos títulos.
    Titulo,
    /// A JetBrains Mono, do Terminal: todas as letras com a mesma largura.
    Mono,
}

/// Quantos escritores (estilo e tamanho) ficam guardados. Passando disso,
/// o mais antigo sai.
const LIMITE_DE_ESCRITORES: usize = 12;

/// Uma fonte: ainda não procurada, ou o resultado da procura.
enum Carga {
    Nunca,
    Pronta(Option<&'static Fonte>),
}

impl Carga {
    fn pegar(&mut self, arquivo: &str) -> Option<&'static Fonte> {
        if let Carga::Pronta(f) = self {
            return *f;
        }
        let caminho = alloc::format!("{PASTA}/{arquivo}");
        let fonte = libupaon::arquivos::ler_arquivo(&caminho)
            .ok()
            .and_then(|dados| Fonte::ler(dados).ok())
            // A fonte fica até o programa acabar: vira `'static`.
            .map(|f| &*Box::leak(Box::new(f)));
        *self = Carga::Pronta(fonte);
        fonte
    }
}

struct Estado {
    inter: Carga,
    inter_titulo: Carga,
    noto: Carga,
    mono: Carga,
    /// Os escritores em uso, o mais recente no fim.
    escritores: Vec<(Estilo, u32, Escritor<'static>)>,
}

struct Global(UnsafeCell<Estado>);

// SEGURANÇA: um programa do Upaon tem uma linha de execução só (como o heap
// da `libupaon`), e `com_estado` não é chamado de dentro de si mesmo.
unsafe impl Sync for Global {}

static ESTADO: Global = Global(UnsafeCell::new(Estado {
    inter: Carga::Nunca,
    inter_titulo: Carga::Nunca,
    noto: Carga::Nunca,
    mono: Carga::Nunca,
    escritores: Vec::new(),
}));

fn com_estado<R>(f: impl FnOnce(&mut Estado) -> R) -> R {
    // SEGURANÇA: ver `Global`; a referência não sai daqui.
    f(unsafe { &mut *ESTADO.0.get() })
}

impl Estado {
    /// A fonte principal do estilo e as de reserva.
    fn fontes(&mut self, estilo: Estilo) -> Option<(&'static Fonte, Vec<&'static Fonte>)> {
        let noto = self.noto.pegar("NotoSans-Regular.ttf");
        let inter = self.inter.pegar("Inter-Regular.ttf");
        let (principal, mut reservas) = match estilo {
            Estilo::Normal => (inter?, Vec::new()),
            Estilo::Titulo => match self.inter_titulo.pegar("Inter-SemiBold.ttf") {
                Some(t) => (t, inter.into_iter().collect()),
                None => (inter?, Vec::new()),
            },
            Estilo::Mono => (
                self.mono.pegar("JetBrainsMono-Regular.ttf")?,
                inter.into_iter().collect(),
            ),
        };
        reservas.extend(noto);
        Some((principal, reservas))
    }

    /// O escritor do estilo e do tamanho, criado se preciso.
    fn escritor(&mut self, estilo: Estilo, tamanho: f32) -> Option<&mut Escritor<'static>> {
        let chave = (tamanho * 100.0) as u32;
        if let Some(i) = self
            .escritores
            .iter()
            .position(|(e, t, _)| *e == estilo && *t == chave)
        {
            let usado = self.escritores.remove(i);
            self.escritores.push(usado);
        } else {
            let (principal, reservas) = self.fontes(estilo)?;
            let mut escritor = Escritor::novo(principal, tamanho);
            for r in reservas {
                escritor = escritor.com_reserva(r);
            }
            if self.escritores.len() >= LIMITE_DE_ESCRITORES {
                self.escritores.remove(0);
            }
            self.escritores.push((estilo, chave, escritor));
        }
        self.escritores.last_mut().map(|(_, _, e)| e)
    }
}

/// Se as fontes do pacote estão lá (a Inter, pelo menos).
pub fn disponiveis() -> bool {
    com_estado(|e| e.inter.pegar("Inter-Regular.ttf").is_some())
}

/// O nome da fonte da interface ("Inter Regular"), se ela foi lida.
pub fn fonte_da_interface() -> Option<alloc::string::String> {
    com_estado(|e| {
        let f = e.inter.pegar("Inter-Regular.ttf")?;
        Some(alloc::format!(
            "{} {}",
            f.familia().unwrap_or_default(),
            f.estilo().unwrap_or_default()
        ))
    })
}

/// A largura do texto em pontos, ou `None` sem a fonte do estilo.
pub fn medir(texto: &str, tamanho: f32, estilo: Estilo) -> Option<f32> {
    com_estado(|e| e.escritor(estilo, tamanho).map(|w| w.medir(texto)))
}

/// A distância entre duas linhas, em pontos.
pub fn altura_da_linha(tamanho: f32, estilo: Estilo) -> Option<f32> {
    com_estado(|e| e.escritor(estilo, tamanho).map(|w| w.altura_da_linha()))
}

/// A altura das maiúsculas, em pontos (para centralizar um rótulo).
pub fn altura_maiusculas(tamanho: f32, estilo: Estilo) -> Option<f32> {
    com_estado(|e| e.escritor(estilo, tamanho).map(|w| w.altura_maiusculas()))
}

/// Escreve uma linha com a linha de base em `base`. Devolve a largura, ou
/// `None` sem a fonte do estilo (e aí nada foi desenhado).
pub fn escrever_na_base(
    s: &mut crate::desenho::Superficie,
    texto: &str,
    x: f32,
    base: f32,
    tamanho: f32,
    estilo: Estilo,
    cor: u32,
) -> Option<f32> {
    let cor = Cor::de_xrgb(cor);
    com_estado(|e| {
        e.escritor(estilo, tamanho)
            .map(|w| w.escrever_na_base(s, x, base, texto, cor))
    })
}

/// O mesmo texto encurtado com "…" para caber em `largura` pontos.
pub fn encurtar(
    texto: &str,
    largura: f32,
    tamanho: f32,
    estilo: Estilo,
) -> Option<alloc::string::String> {
    com_estado(|e| {
        e.escritor(estilo, tamanho)
            .map(|w| w.encurtar(texto, largura))
    })
}

impl zinidtech_desenho::Superficie for crate::desenho::Superficie {
    fn largura(&self) -> u32 {
        self.largura.max(0) as u32
    }

    fn altura(&self) -> u32 {
        self.altura.max(0) as u32
    }

    fn misturar(&mut self, x: i32, y: i32, cor: Cor, cobertura: f32) {
        let alfa = cobertura.clamp(0.0, 1.0) * cor.a as f32;
        crate::desenho::Superficie::misturar(self, x, y, cor.para_xrgb(), (alfa + 0.5) as u32);
    }
}
