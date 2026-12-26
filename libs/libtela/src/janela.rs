//! A janela de um app. O `vitral` roda o app com a entrada (descritor 0)
//! ligada a um canal por onde manda as mensagens para ele, e a saída
//! (descritor 1) ligada ao canal que ele lê. A primeira mensagem diz o
//! nome da memória compartilhada da janela e o tamanho dela; o app desenha
//! numa cópia só sua e, em `mostrar`, passa o retângulo que mudou para
//! essa memória e avisa o `vitral`. Assim o `vitral` nunca copia para a
//! tela um desenho pela metade. As mensagens
//! do app para quem o acompanha vão pelos erros (descritor 2).

use libupaon::abi::descritor;

use alloc::vec::Vec;

use crate::desenho::{Retangulo, Superficie};
use crate::protocolo::{Fase, Leitor, Mensagem, Tecla};

/// O que chega para o app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evento {
    /// Um toque (ou clique), nas coordenadas da janela.
    Toque {
        fase: Fase,
        x: i32,
        y: i32,
    },
    Tecla {
        tecla: Tecla,
        apertada: bool,
    },
    /// A pessoa pediu para fechar o app.
    Fechar,
}

pub struct Janela {
    id: u32,
    /// Onde o app desenha.
    superficie: Superficie,
    _pontos: Vec<u32>,
    /// A memória que o `vitral` lê.
    compartilhada: *mut u32,
    leitor: Leitor,
}

impl Janela {
    /// Espera o `vitral` mandar a janela e mapeia a memória dela.
    pub fn abrir() -> Result<Janela, &'static str> {
        let mut leitor = Leitor::novo(descritor::ENTRADA);
        let Some(Mensagem::Janela {
            id,
            largura,
            altura,
            nome,
        }) = leitor.proxima()
        else {
            return Err(
                "este app precisa ser aberto pelo vitral (por exemplo: elevar vitral calculadora)",
            );
        };
        let fim = nome.iter().position(|&b| b == 0).unwrap_or(nome.len());
        let nome = core::str::from_utf8(&nome[..fim]).map_err(|_| "nome de janela inválido")?;
        let bytes = largura as usize * altura as usize * 4;
        let pontos = libupaon::tela::compartilhar(nome, bytes, None)
            .map_err(|_| "não consegui mapear a memória da janela")?;
        let mut copia = alloc::vec![0u32; largura as usize * altura as usize];
        // SEGURANÇA: a cópia tem largura x altura pontos e fica com a janela.
        let superficie = unsafe {
            Superficie::nova(
                copia.as_mut_ptr(),
                largura as i32,
                altura as i32,
                largura as i32,
            )
        };
        Ok(Janela {
            id,
            superficie,
            _pontos: copia,
            compartilhada: pontos as *mut u32,
            leitor,
        })
    }

    pub fn largura(&self) -> i32 {
        self.superficie.largura
    }

    pub fn altura(&self) -> i32 {
        self.superficie.altura
    }

    pub fn superficie(&mut self) -> &mut Superficie {
        &mut self.superficie
    }

    /// Pede ao `vitral` para mostrar o que mudou no retângulo.
    pub fn mostrar(&self, r: Retangulo) {
        let x = r.x.clamp(0, self.largura());
        let y = r.y.clamp(0, self.altura());
        let largura = (r.x + r.largura).clamp(0, self.largura()) - x;
        let altura = (r.y + r.altura).clamp(0, self.altura()) - y;
        if largura <= 0 || altura <= 0 {
            return;
        }
        let passo = self.largura() as usize;
        for linha in y..y + altura {
            let inicio = linha as usize * passo + x as usize;
            // SEGURANÇA: o retângulo está dentro da janela, e a cópia e a
            // memória compartilhada têm o mesmo tamanho.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self._pontos.as_ptr().add(inicio),
                    self.compartilhada.add(inicio),
                    largura as usize,
                )
            };
        }
        let _ = Mensagem::Quadro {
            id: self.id,
            x: x as u32,
            y: y as u32,
            largura: largura as u32,
            altura: altura as u32,
        }
        .enviar(descritor::SAIDA);
    }

    /// Mostra a janela inteira.
    pub fn mostrar_tudo(&self) {
        self.mostrar(Retangulo::novo(0, 0, self.largura(), self.altura()));
    }

    /// Avisa que o primeiro desenho está pronto.
    pub fn pronto(&self) {
        let _ = Mensagem::Pronto { id: self.id }.enviar(descritor::SAIDA);
    }

    /// Espera o próximo evento. `None` se o `vitral` terminou.
    pub fn proximo_evento(&mut self) -> Option<Evento> {
        loop {
            match self.leitor.proxima()? {
                Mensagem::Toque { fase, x, y } => return Some(Evento::Toque { fase, x, y }),
                Mensagem::Tecla { tecla, apertada } => {
                    return Some(Evento::Tecla { tecla, apertada });
                }
                Mensagem::Fechar => return Some(Evento::Fechar),
                _ => {}
            }
        }
    }
}

impl Drop for Janela {
    fn drop(&mut self) {
        let _ = Mensagem::Saiu { id: self.id }.enviar(descritor::SAIDA);
    }
}
