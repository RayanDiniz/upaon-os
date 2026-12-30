//! `configuracoes`: o app Configurações do Upaon (Etapa 12e). Por
//! enquanto tem três seções:
//!
//! - **Aparência:** o tema claro (o padrão) ou o escuro, com uma prévia de
//!   cada um. A troca vale na hora para todas as janelas.
//! - **Acessibilidade:** o "Reduzir movimento", que troca as animações por
//!   cortes diretos.
//! - **Sobre:** as fontes do sistema e as licenças delas.
//!
//! O app não muda nada sozinho: pede ao `vitral` (`Mensagem::Preferencia`),
//! que guarda a escolha em `/config/vitral/` e avisa todos os apps. A
//! escala, a resolução e os monitores entram aqui nas próximas partes da
//! Etapa 12e.
//!
//! Responde ao toque e ao teclado: as setas para cima e para baixo trocam
//! de seção, as da esquerda e da direita escolhem o tema, e Enter liga ou
//! desliga o "Reduzir movimento". Cada tela sai também nos erros, com o
//! lugar de cada coisa, para os testes:
//! `configuracoes: tela aparencia; aparencia=100,40 ... claro=330,215`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libtela::desenho::misturar;
use libtela::letras::Estilo;
use libtela::{Evento, Fase, Janela, Retangulo, Superficie, Tecla, Tema, tema};
use libupaon::eimprimirln;

libupaon::programa!(principal);

const ARQUIVO_ACESSIBILIDADE: &str = "/config/vitral/acessibilidade.toml";
const LARGURA_LADO: i32 = 208;
const MARGEM: i32 = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Secao {
    Aparencia,
    Acessibilidade,
    Sobre,
}

const SECOES: [Secao; 3] = [Secao::Aparencia, Secao::Acessibilidade, Secao::Sobre];

impl Secao {
    fn titulo(self) -> &'static str {
        match self {
            Secao::Aparencia => "Aparência",
            Secao::Acessibilidade => "Acessibilidade",
            Secao::Sobre => "Sobre",
        }
    }

    fn nome(self) -> &'static str {
        match self {
            Secao::Aparencia => "aparencia",
            Secao::Acessibilidade => "acessibilidade",
            Secao::Sobre => "sobre",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Alvo {
    Secao(usize),
    Tema(bool),
    ReduzirMovimento,
}

struct Configuracoes {
    largura: i32,
    altura: i32,
    secao: usize,
    reduzir_movimento: bool,
    /// Onde cada coisa tocável ficou no último desenho.
    alvos: Vec<(Alvo, Retangulo)>,
}

fn principal() -> i32 {
    let mut janela = match Janela::abrir() {
        Ok(j) => j,
        Err(e) => {
            eimprimirln!("configuracoes: {e}");
            return 1;
        }
    };
    let mut c = Configuracoes {
        largura: janela.largura(),
        altura: janela.altura(),
        secao: 0,
        reduzir_movimento: ler_reduzir_movimento(),
        alvos: Vec::new(),
    };
    c.desenhar(&mut janela);
    janela.pronto();

    while let Some(evento) = janela.proximo_evento() {
        match evento {
            Evento::Fechar => break,
            Evento::Toque {
                fase: Fase::Fim,
                x,
                y,
            } => {
                let alvo = c
                    .alvos
                    .iter()
                    .find(|(_, r)| r.contem(x, y))
                    .map(|(a, _)| *a);
                match alvo {
                    // O desenho novo vem com o `Evento::Tema`.
                    Some(Alvo::Tema(escuro)) => {
                        janela.pedir_tema(escuro);
                        continue;
                    }
                    Some(alvo) => c.escolher(alvo, &mut janela),
                    None => continue,
                }
            }
            Evento::Tecla {
                tecla,
                apertada: true,
                ..
            } => match tecla {
                Tecla::Cima if c.secao > 0 => c.secao -= 1,
                Tecla::Baixo if c.secao + 1 < SECOES.len() => c.secao += 1,
                Tecla::Esquerda | Tecla::Direita if SECOES[c.secao] == Secao::Aparencia => {
                    janela.pedir_tema(tecla == Tecla::Direita);
                    continue;
                }
                Tecla::Ok if SECOES[c.secao] == Secao::Acessibilidade => {
                    c.escolher(Alvo::ReduzirMovimento, &mut janela);
                }
                _ => continue,
            },
            Evento::Tema => {
                eimprimirln!("configuracoes: tema {}", tema::nome(tema::atual().escuro));
            }
            Evento::Redimensionar { largura, altura } => {
                c.largura = largura;
                c.altura = altura;
            }
            _ => continue,
        }
        c.desenhar(&mut janela);
    }
    0
}

impl Configuracoes {
    fn escolher(&mut self, alvo: Alvo, janela: &mut Janela) {
        match alvo {
            Alvo::Secao(i) => self.secao = i,
            Alvo::Tema(escuro) => janela.pedir_tema(escuro),
            Alvo::ReduzirMovimento => {
                self.reduzir_movimento = !self.reduzir_movimento;
                janela.pedir_reduzir_movimento(self.reduzir_movimento);
            }
        }
    }

    fn desenhar(&mut self, janela: &mut Janela) {
        let t = tema::atual();
        let (l, a) = (self.largura, self.altura);
        self.alvos.clear();
        let s = janela.superficie();
        s.preencher(Retangulo::novo(0, 0, l, a), t.superficie);

        // A coluna das seções.
        s.preencher(Retangulo::novo(0, 0, LARGURA_LADO, a), t.titulo);
        s.preencher(Retangulo::novo(LARGURA_LADO, 0, 1, a), t.borda);
        for (i, secao) in SECOES.iter().enumerate() {
            let q = Retangulo::novo(10, 16 + i as i32 * 42, LARGURA_LADO - 20, 36);
            if i == self.secao {
                s.arredondado(q, 6, t.controle_forte, false);
                // A seção escolhida não depende só da cor do fundo.
                s.arredondado(
                    Retangulo::novo(q.x, q.y + 8, 3, q.altura - 16),
                    1,
                    t.destaque,
                    false,
                );
            }
            s.escrever(
                secao.titulo(),
                q.x + 14,
                q.y + 8,
                15.0,
                Estilo::Normal,
                t.texto,
            );
            self.alvos.push((Alvo::Secao(i), q));
        }

        let x = LARGURA_LADO + MARGEM;
        let secao = SECOES[self.secao];
        s.escrever(secao.titulo(), x, 22, 24.0, Estilo::Titulo, t.texto);
        match secao {
            Secao::Aparencia => self.desenhar_aparencia(janela, x),
            Secao::Acessibilidade => self.desenhar_acessibilidade(janela, x),
            Secao::Sobre => desenhar_sobre(janela.superficie(), x),
        }
        janela.mostrar_tudo();
        self.anunciar(secao);
    }

    fn desenhar_aparencia(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let s = janela.superficie();
        s.escrever("Tema", x, 78, 15.0, Estilo::Titulo, t.texto);
        s.escrever(
            "As cores da área de trabalho e de todos os apps.",
            x,
            102,
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        // Dois cartões lado a lado, menores numa janela estreita.
        let espaco = self.largura - x - MARGEM;
        let largura = ((espaco - 24) / 2).clamp(120, 196);
        let altura = largura * 2 / 3;
        for (n, (opcao, nome)) in [(&tema::CLARO, "Claro"), (&tema::ESCURO, "Escuro")]
            .into_iter()
            .enumerate()
        {
            let q = Retangulo::novo(x + n as i32 * (largura + 24), 136, largura, altura);
            let escolhido = opcao.escuro == t.escuro;
            if escolhido {
                s.arredondado(q.dentro(-4), 15, t.destaque, false);
                s.arredondado(q.dentro(-2), 13, t.superficie, false);
            }
            desenhar_previa(s, q, opcao);
            // O nome, com a bolinha de escolha.
            let base = q.y + altura + 14;
            let bolinha = Retangulo::novo(q.x + 2, base + 2, 16, 16);
            s.arredondado(
                bolinha,
                8,
                if escolhido { t.destaque } else { t.borda_foco },
                false,
            );
            if escolhido {
                s.arredondado(bolinha.dentro(5), 3, t.sobre_destaque, false);
            } else {
                s.arredondado(bolinha.dentro(2), 6, t.superficie, false);
            }
            s.escrever(nome, q.x + 26, base, 15.0, Estilo::Normal, t.texto);
            let toque = Retangulo::novo(q.x - 4, q.y - 4, largura + 8, altura + 44);
            self.alvos.push((Alvo::Tema(opcao.escuro), toque));
        }
    }

    fn desenhar_acessibilidade(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let s = janela.superficie();
        let linha = Retangulo::novo(x, 78, self.largura - x - MARGEM, 68);
        s.arredondado(linha, 10, t.borda, false);
        s.arredondado(linha.dentro(1), 9, t.elevada, false);
        s.escrever(
            "Reduzir movimento",
            linha.x + 16,
            linha.y + 13,
            15.0,
            Estilo::Normal,
            t.texto,
        );
        s.escrever(
            "Troca as animações das janelas por cortes diretos.",
            linha.x + 16,
            linha.y + 38,
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        // O interruptor: azul-maré e a bolinha à direita quando ligado.
        let chave = Retangulo::novo(linha.x + linha.largura - 16 - 44, linha.y + 22, 44, 24);
        let ligado = self.reduzir_movimento;
        s.arredondado(
            chave,
            12,
            if ligado { t.destaque } else { t.controle_forte },
            false,
        );
        let bolinha_x = if ligado { chave.x + 22 } else { chave.x + 2 };
        let bolinha = Retangulo::novo(bolinha_x, chave.y + 2, 20, 20);
        s.arredondado(
            bolinha.dentro(-1),
            11,
            misturar(t.borda, 0x000000, 20),
            false,
        );
        s.arredondado(bolinha, 10, 0xffffff, false);
        self.alvos.push((Alvo::ReduzirMovimento, linha));
    }

    fn anunciar(&self, secao: Secao) {
        let mut lugares = String::new();
        for (alvo, r) in &self.alvos {
            let nome = match alvo {
                Alvo::Secao(i) => SECOES[*i].nome(),
                Alvo::Tema(false) => "claro",
                Alvo::Tema(true) => "escuro",
                Alvo::ReduzirMovimento => "reduzir",
            };
            let (x, y) = r.centro();
            lugares += &format!(" {nome}={x},{y}");
        }
        let extra = match secao {
            Secao::Acessibilidade if self.reduzir_movimento => " (reduzir ligado)",
            Secao::Acessibilidade => " (reduzir desligado)",
            _ => "",
        };
        eimprimirln!("configuracoes: tela {}{extra};{lugares}", secao.nome());
    }
}

/// Uma miniatura da área de trabalho no tema `opcao`: o fundo, uma janela
/// com a barra de título e a barra de baixo.
fn desenhar_previa(s: &mut Superficie, q: Retangulo, opcao: &Tema) {
    s.arredondado(q, 12, opcao.borda, false);
    let dentro = q.dentro(1);
    s.arredondado(dentro, 11, opcao.fundo_topo, false);
    let barra = Retangulo::novo(dentro.x, dentro.y + dentro.altura - 18, dentro.largura, 18);
    s.arredondado(
        barra,
        11,
        misturar(opcao.fundo_base, opcao.barra, 220),
        false,
    );
    s.preencher(
        Retangulo::novo(barra.x, barra.y, barra.largura, 8),
        misturar(opcao.fundo_base, opcao.barra, 220),
    );
    s.preencher(
        Retangulo::novo(barra.x, barra.y, barra.largura, 1),
        opcao.borda,
    );
    // O "Upaon." na barra e uma janela em foco.
    s.arredondado(
        Retangulo::novo(barra.x + 8, barra.y + 5, 26, 8),
        3,
        opcao.controle,
        false,
    );
    let janela = Retangulo::novo(dentro.x + 18, dentro.y + 16, dentro.largura - 64, 70);
    s.arredondado(janela.dentro(-1), 5, opcao.borda_foco, false);
    s.arredondado(janela, 4, opcao.superficie, false);
    s.arredondado(
        Retangulo::novo(janela.x, janela.y, janela.largura, 14),
        4,
        opcao.titulo_foco,
        true,
    );
    s.preencher(
        Retangulo::novo(janela.x, janela.y + 10, janela.largura, 4),
        opcao.titulo_foco,
    );
    for (i, largura) in [64, 44].into_iter().enumerate() {
        let linha = Retangulo::novo(janela.x + 10, janela.y + 24 + i as i32 * 12, largura, 5);
        s.arredondado(linha, 2, opcao.texto_suave, false);
    }
    let botao = Retangulo::novo(
        janela.x + janela.largura - 46,
        janela.y + janela.altura - 20,
        36,
        12,
    );
    s.arredondado(botao, 4, opcao.destaque, false);
}

fn desenhar_sobre(s: &mut Superficie, x: i32) {
    let t = tema::atual();
    s.escrever(
        "Upaon, o sistema operacional da ZinidTech.",
        x,
        76,
        15.0,
        Estilo::Normal,
        t.texto,
    );
    s.escrever("Fontes", x, 120, 15.0, Estilo::Titulo, t.texto);
    let fontes = [
        ("Inter", "a interface"),
        ("Noto Sans", "acentos raros e outras línguas"),
        ("JetBrains Mono", "o Terminal"),
    ];
    let mut y = 150;
    for (nome, uso) in fontes {
        let fim = s.escrever(nome, x, y, 14.0, Estilo::Titulo, t.texto);
        s.escrever(
            &format!(", {uso}"),
            x + fim,
            y,
            14.0,
            Estilo::Normal,
            t.texto,
        );
        s.escrever(
            "SIL Open Font License 1.1",
            x,
            y + 21,
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        y += 52;
    }
    s.escrever(
        "As licenças inteiras estão em /sistema/atual/dados/fontes.",
        x,
        y + 8,
        13.0,
        Estilo::Normal,
        t.texto_suave,
    );
}

/// `reduzir_movimento = true` em `/config/vitral/acessibilidade.toml`.
fn ler_reduzir_movimento() -> bool {
    libupaon::arquivos::ler_arquivo(ARQUIVO_ACESSIBILIDADE)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .is_some_and(|t| {
            t.lines().any(|l| {
                let l = l.split('#').next().unwrap_or("");
                l.split_once('=').is_some_and(|(chave, valor)| {
                    chave.trim() == "reduzir_movimento" && valor.trim() == "true"
                })
            })
        })
}
