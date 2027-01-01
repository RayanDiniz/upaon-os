//! `libtela`: a interface gráfica dos apps do Upaon (Etapa 10).
//!
//! - `protocolo`: as mensagens entre o `vitral`, o serviço `entrada` e os
//!   apps, todas de 32 bytes.
//! - `desenho`: uma superfície de pontos (a imagem da janela) com
//!   retângulos, cantos arredondados e texto.
//! - `janela`: o app pede a janela ao `vitral`, desenha nela e recebe o
//!   toque e as teclas.
//! - `botao`: um botão com rótulo, foco e toque.
//! - `tema`: as cores dos temas claro e escuro.
//! - `permissoes`: o que um app de fora pede (a internet) e as respostas
//!   da pessoa (Etapa 15).
//! - `letras`: as fontes do pacote `fontes` (Inter, Noto Sans, JetBrains
//!   Mono), desenhadas pela `zinidtech-desenho`.
//!
//! Tudo é desenhado no processador. A GPU entra na Etapa 19.

#![no_std]
// As funções `unsafe` explicam o que garantir numa seção "# Segurança",
// em português; o clippy só reconhece o título em inglês.
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

pub mod botao;
pub mod desenho;
pub mod janela;
pub mod letras;
pub mod permissoes;
pub mod protocolo;
pub mod tema;

pub use botao::Botao;
pub use desenho::{Retangulo, Superficie, cor};
pub use janela::{Evento, Janela};
pub use permissoes::Permissao;
pub use protocolo::{Fase, Mensagem, Tecla, modificador};
pub use tema::Tema;
