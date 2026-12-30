//! Um botão: área, rótulo e cores. Desenha-se com foco (a borda vermelha,
//! para as setas do teclado e o controle remoto) e apertado (um pouco mais
//! claro e menor, como na calculadora da web).

use alloc::string::String;

use crate::desenho::{Retangulo, Superficie, cor, misturar};

pub struct Botao {
    pub area: Retangulo,
    pub rotulo: String,
    pub fundo: u32,
    pub frente: u32,
    pub raio: i32,
}

impl Botao {
    pub fn novo(area: Retangulo, rotulo: &str, fundo: u32, frente: u32) -> Self {
        Self {
            area,
            rotulo: rotulo.into(),
            fundo,
            frente,
            raio: 18,
        }
    }

    /// Desenha sobre `atras` (a cor do que fica em volta).
    pub fn desenhar(
        &self,
        s: &mut Superficie,
        atras: u32,
        escala: i32,
        focado: bool,
        apertado: bool,
    ) {
        s.preencher(self.area, atras);
        let mut area = self.area;
        let mut fundo = self.fundo;
        if apertado {
            area = area.dentro(area.altura.min(area.largura) * 3 / 100 + 1);
            fundo = misturar(fundo, cor::BRANCO, 38);
        }
        // O raio e o anel do foco seguem a escala da interface.
        let raio = crate::tema::px(self.raio);
        let anel = crate::tema::px(3);
        if focado {
            s.arredondado(area, raio, crate::tema::atual().destaque, false);
            area = area.dentro(anel);
        }
        s.arredondado(area, raio - if focado { anel } else { 0 }, fundo, false);
        s.texto_centrado(&self.rotulo, area, escala, self.frente);
    }
}
