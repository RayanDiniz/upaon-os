//! `configuracoes`: o app Configurações do Upaon (Etapa 12e), com sete
//! seções:
//!
//! - **Aparência:** o tema claro (o padrão) ou o escuro, com uma prévia de
//!   cada um, e o tamanho (a escala, de 100% a 200%). A troca vale na hora
//!   para todas as janelas.
//! - **Tela:** a resolução do monitor principal.
//! - **Monitores:** ligar, desligar e o tamanho dos outros monitores.
//! - **Acessibilidade:** o "Reduzir movimento", que troca as animações por
//!   cortes diretos.
//! - **Apps:** as permissões dos apps de fora (Etapa 15), como a internet:
//!   a pessoa dá ou tira cada uma.
//! - **Desenvolvedor:** o modo desenvolvedor e as chaves confiáveis.
//! - **Sobre:** as fontes do sistema e as licenças delas.
//!
//! O app não muda nada sozinho: pede ao `vitral` (`Mensagem::Preferencia`
//! e `Mensagem::PedirResolucao`), que guarda a escolha em `/config/` e
//! avisa todos os apps.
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
use libtela::permissoes::{self, Permissao, Respostas};
use libtela::tema::px;
use libtela::{Evento, Fase, Janela, Retangulo, Superficie, Tecla, Tema, tema};
use libupaon::eimprimirln;

libupaon::programa!(principal);

const ARQUIVO_ACESSIBILIDADE: &str = "/config/vitral/acessibilidade.toml";
const ARQUIVO_APARENCIA: &str = "/config/vitral/aparencia.toml";
const LARGURA_LADO: i32 = 208;
const MARGEM: i32 = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Secao {
    Aparencia,
    Tela,
    Monitores,
    Acessibilidade,
    Apps,
    Desenvolvedor,
    Sobre,
}

const SECOES: [Secao; 7] = [
    Secao::Aparencia,
    Secao::Tela,
    Secao::Monitores,
    Secao::Acessibilidade,
    Secao::Apps,
    Secao::Desenvolvedor,
    Secao::Sobre,
];

impl Secao {
    fn titulo(self) -> &'static str {
        match self {
            Secao::Aparencia => "Aparência",
            Secao::Tela => "Tela",
            Secao::Monitores => "Monitores",
            Secao::Acessibilidade => "Acessibilidade",
            Secao::Apps => "Apps",
            Secao::Desenvolvedor => "Desenvolvedor",
            Secao::Sobre => "Sobre",
        }
    }

    fn nome(self) -> &'static str {
        match self {
            Secao::Aparencia => "aparencia",
            Secao::Tela => "tela",
            Secao::Monitores => "monitores",
            Secao::Acessibilidade => "acessibilidade",
            Secao::Apps => "apps",
            Secao::Desenvolvedor => "desenvolvedor",
            Secao::Sobre => "sobre",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Alvo {
    Secao(usize),
    Tema(bool),
    Escala(u32),
    Resolucao(u32, u32),
    /// Ligar (no tamanho dado) ou desligar (`None`) o monitor da saída de
    /// vídeo `n` (de 1 em diante).
    Monitor(u8, Option<(u32, u32)>),
    /// A tela normal (`false`) ou girada 90° (`true`).
    Girar(bool),
    ReduzirMovimento,
    /// Ligar ou desligar o modo desenvolvedor (Etapa 15).
    Desenvolvedor,
    /// Dar ou tirar a permissão `n` da lista (Etapa 15).
    Permissao(usize),
    /// A área de trabalho: o modo clássico (`true`) ou Ilhas e Trilho
    /// (Etapa 15b).
    AreaDeTrabalho(bool),
    /// No modo clássico, os apps abertos na dock (`true`) ou na barra.
    Dock(bool),
    /// A cor de destaque `n` (o número em `tema::DESTAQUES`).
    Destaque(u32),
}

/// Uma permissão que um app de fora pede, e a resposta da pessoa (`None`:
/// ainda não perguntou).
struct LinhaPermissao {
    programa: String,
    titulo: String,
    permissao: Permissao,
    resposta: Option<bool>,
    /// Uma falha conhecida numa biblioteca do app tirou a permissão até ele
    /// ser atualizado (Etapa 15).
    falha: Option<String>,
}

struct Configuracoes {
    largura: i32,
    altura: i32,
    secao: usize,
    reduzir_movimento: bool,
    desenvolvedor: bool,
    /// A área de trabalho (Etapa 15b): o modo clássico e, nele, a dock.
    classico: bool,
    /// No celular e no tablet (Etapas 13 e 14), sem a escolha da área de
    /// trabalho: o modo clássico só existe no Desktop.
    movel: bool,
    dock: bool,
    permissoes: Vec<LinhaPermissao>,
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
        desenvolvedor: ler_desenvolvedor().0,
        classico: ler_da_aparencia("area_de_trabalho").as_deref() == Some("classico"),
        movel: edicao_movel(),
        dock: ler_da_aparencia("apps_abertos").as_deref() == Some("dock"),
        permissoes: ler_permissoes(),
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
                    Some(Alvo::Escala(e)) => {
                        janela.pedir_escala(e);
                        continue;
                    }
                    Some(Alvo::Resolucao(l, a)) => {
                        janela.pedir_resolucao(l, a);
                        continue;
                    }
                    Some(Alvo::Monitor(n, tamanho)) => {
                        janela.pedir_monitor(n, tamanho);
                        continue;
                    }
                    Some(Alvo::Girar(girada)) => {
                        janela.pedir_girar(girada);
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
                eimprimirln!(
                    "configuracoes: tema {}, escala {}%",
                    tema::nome(tema::atual().escuro),
                    tema::escala()
                );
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
            Alvo::Secao(i) => {
                self.secao = i;
                if SECOES[i] == Secao::Apps {
                    self.permissoes = ler_permissoes();
                }
            }
            Alvo::Tema(escuro) => janela.pedir_tema(escuro),
            Alvo::Escala(e) => janela.pedir_escala(e),
            Alvo::Resolucao(l, a) => janela.pedir_resolucao(l, a),
            Alvo::Monitor(n, tamanho) => janela.pedir_monitor(n, tamanho),
            Alvo::Girar(girada) => janela.pedir_girar(girada),
            Alvo::ReduzirMovimento => {
                self.reduzir_movimento = !self.reduzir_movimento;
                janela.pedir_reduzir_movimento(self.reduzir_movimento);
            }
            Alvo::Desenvolvedor => {
                self.desenvolvedor = !self.desenvolvedor;
                janela.pedir_desenvolvedor(self.desenvolvedor);
            }
            Alvo::AreaDeTrabalho(classico) => {
                self.classico = classico;
                janela.pedir_area_de_trabalho(classico);
            }
            Alvo::Dock(dock) => {
                self.dock = dock;
                janela.pedir_dock(dock);
            }
            Alvo::Destaque(n) => janela.pedir_destaque(n),
            Alvo::Permissao(n) => {
                if let Some(linha) = self.permissoes.get_mut(n)
                    && linha.falha.is_none()
                {
                    let sim = linha.resposta != Some(true);
                    linha.resposta = Some(sim);
                    janela.mudar_permissao(&linha.programa, linha.permissao, sim);
                }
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
        s.preencher(Retangulo::novo(0, 0, px(LARGURA_LADO), a), t.titulo);
        s.preencher(Retangulo::novo(px(LARGURA_LADO), 0, 1, a), t.borda);
        for (i, secao) in SECOES.iter().enumerate() {
            let q = Retangulo::novo(
                px(10),
                px(16) + i as i32 * px(42),
                px(LARGURA_LADO) - px(20),
                px(36),
            );
            if i == self.secao {
                s.arredondado(q, px(6), t.controle_forte, false);
                // A seção escolhida não depende só da cor do fundo.
                s.arredondado(
                    Retangulo::novo(q.x, q.y + px(8), px(3), q.altura - px(16)),
                    1,
                    t.destaque,
                    false,
                );
            }
            s.escrever(
                secao.titulo(),
                q.x + px(14),
                q.y + px(8),
                15.0,
                Estilo::Normal,
                t.texto,
            );
            self.alvos.push((Alvo::Secao(i), q));
        }

        let x = px(LARGURA_LADO) + px(MARGEM);
        let secao = SECOES[self.secao];
        s.escrever(secao.titulo(), x, px(22), 24.0, Estilo::Titulo, t.texto);
        match secao {
            Secao::Aparencia => self.desenhar_aparencia(janela, x),
            Secao::Tela => self.desenhar_tela(janela, x),
            Secao::Monitores => self.desenhar_monitores(janela, x),
            Secao::Acessibilidade => self.desenhar_acessibilidade(janela, x),
            Secao::Apps => self.desenhar_apps(janela, x),
            Secao::Desenvolvedor => self.desenhar_desenvolvedor(janela, x),
            Secao::Sobre => desenhar_sobre(janela.superficie(), x),
        }
        janela.mostrar_tudo();
        self.anunciar(secao);
    }

    fn desenhar_aparencia(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let s = janela.superficie();
        s.escrever("Tema", x, px(78), 15.0, Estilo::Titulo, t.texto);
        s.escrever(
            "As cores da área de trabalho e de todos os apps.",
            x,
            px(102),
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        // Dois cartões lado a lado, menores numa janela estreita.
        let espaco = self.largura - x - px(MARGEM);
        let largura = ((espaco - px(24)) / 2).clamp(px(120), px(196));
        let altura = largura * 2 / 3;
        for (n, (opcao, nome)) in [
            (tema::com_o_destaque(false), "Claro"),
            (tema::com_o_destaque(true), "Escuro"),
        ]
        .into_iter()
        .enumerate()
        {
            let q = Retangulo::novo(x + n as i32 * (largura + px(24)), px(136), largura, altura);
            let escolhido = opcao.escuro == t.escuro;
            if escolhido {
                s.arredondado(q.dentro(-px(4)), px(15), t.destaque, false);
                s.arredondado(q.dentro(-px(2)), px(13), t.superficie, false);
            }
            desenhar_previa(s, q, opcao);
            // O nome, com a bolinha de escolha.
            let base = q.y + altura + px(14);
            let bolinha = Retangulo::novo(q.x + px(2), base + px(2), px(16), px(16));
            s.arredondado(
                bolinha,
                px(8),
                if escolhido { t.destaque } else { t.borda_foco },
                false,
            );
            if escolhido {
                s.arredondado(bolinha.dentro(px(5)), px(3), t.sobre_destaque, false);
            } else {
                s.arredondado(bolinha.dentro(px(2)), px(6), t.superficie, false);
            }
            s.escrever(nome, q.x + px(26), base, 15.0, Estilo::Normal, t.texto);
            let toque = Retangulo::novo(q.x - px(4), q.y - px(4), largura + px(8), altura + px(44));
            self.alvos.push((Alvo::Tema(opcao.escuro), toque));
        }

        // A escala da interface: botões lado a lado, o escolhido na cor de
        // destaque.
        let mut y = px(136) + altura + px(72);
        s.escrever("Tamanho", x, y, 15.0, Estilo::Titulo, t.texto);
        y += px(24);
        s.escrever(
            "Deixa o texto, os botões e as barras maiores.",
            x,
            y,
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        y += px(30);
        let largura_botao = ((espaco - 4 * px(8)) / 5).min(px(76));
        for (n, e) in tema::ESCALAS.into_iter().enumerate() {
            let q = Retangulo::novo(
                x + n as i32 * (largura_botao + px(8)),
                y,
                largura_botao,
                px(36),
            );
            let escolhida = e == tema::escala();
            let (fundo, letra) = if escolhida {
                (t.destaque, t.sobre_destaque)
            } else {
                (t.controle, t.texto)
            };
            s.arredondado(q, px(6), fundo, false);
            let rotulo = format!("{e}%");
            let largura_rotulo =
                libtela::letras::medir(&rotulo, 14.0 * tema::fator(), Estilo::Normal)
                    .map_or(0, |l| l as i32);
            s.escrever(
                &rotulo,
                q.x + (q.largura - largura_rotulo) / 2,
                q.y + px(9),
                14.0,
                Estilo::Normal,
                letra,
            );
            self.alvos.push((Alvo::Escala(e), q));
        }

        // A área de trabalho (só no Desktop).
        if !self.movel {
            // A área de trabalho (Etapa 15b): Ilhas e Trilho ou o modo
            // clássico e, nele, a barra ou a dock, numa linha de botões.
            y += px(36) + px(28);
            s.escrever("Área de trabalho", x, y, 15.0, Estilo::Titulo, t.texto);
            y += px(24);
            s.escrever(
                "O modo clássico tem janelas soltas, ícones e uma barra ou uma dock.",
                x,
                y,
                13.0,
                Estilo::Normal,
                t.texto_suave,
            );
            y += px(30);
            let largura_botao = ((espaco - 3 * px(8) - px(16)) / 4).min(px(132));
            let mut bx = x;
            for (n, (rotulo, alvo, escolhido, ativo)) in [
                (
                    "Ilhas e Trilho",
                    Alvo::AreaDeTrabalho(false),
                    !self.classico,
                    true,
                ),
                ("Clássico", Alvo::AreaDeTrabalho(true), self.classico, true),
                ("Barra", Alvo::Dock(false), !self.dock, self.classico),
                ("Dock", Alvo::Dock(true), self.dock, self.classico),
            ]
            .into_iter()
            .enumerate()
            {
                if n == 2 {
                    bx += px(16);
                }
                let q = Retangulo::novo(bx, y, largura_botao, px(36));
                bx += largura_botao + px(8);
                let (fundo, letra) = match (escolhido, ativo) {
                    (true, true) => (t.destaque, t.sobre_destaque),
                    (true, false) => (t.controle_forte, t.texto_suave),
                    _ => (t.controle, if ativo { t.texto } else { t.texto_suave }),
                };
                s.arredondado(q, px(6), fundo, false);
                let largura_rotulo =
                    libtela::letras::medir(rotulo, 14.0 * tema::fator(), Estilo::Normal)
                        .map_or(0, |l| l as i32);
                s.escrever(
                    rotulo,
                    q.x + (q.largura - largura_rotulo) / 2,
                    q.y + px(9),
                    14.0,
                    Estilo::Normal,
                    letra,
                );
                self.alvos.push((alvo, q));
            }
        }

        // A cor de destaque (Etapa 15b): uma bolinha por cor, a escolhida
        // com um anel em volta e o nome dela ao lado.
        y += px(36) + px(28);
        s.escrever("Cor de destaque", x, y, 15.0, Estilo::Titulo, t.texto);
        y += px(24);
        s.escrever(
            "Os botões principais, a seleção e a listra da janela em foco.",
            x,
            y,
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        y += px(30);
        let lado = px(32);
        for (n, cor) in tema::DESTAQUES.iter().enumerate() {
            let q = Retangulo::novo(x + n as i32 * (lado + px(14)), y, lado, lado);
            let tom = if t.escuro { cor.escuro } else { cor.claro };
            if n as u32 == tema::destaque() {
                s.arredondado(q.dentro(-px(4)), lado / 2 + px(4), tom, false);
                s.arredondado(q.dentro(-px(2)), lado / 2 + px(2), t.superficie, false);
            }
            s.arredondado(q, lado / 2, tom, false);
            self.alvos
                .push((Alvo::Destaque(n as u32), q.dentro(-px(4))));
        }
        let escolhida = tema::DESTAQUES[tema::destaque() as usize].rotulo;
        s.escrever(
            escolhida,
            x + tema::DESTAQUES.len() as i32 * (lado + px(14)) + px(6),
            y + px(7),
            14.0,
            Estilo::Normal,
            t.texto_suave,
        );
    }

    /// A resolução: as que a tela aceita, em botões, a de agora no
    /// azul-maré.
    fn desenhar_tela(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let s = janela.superficie();
        let (modos, na_hora) = libupaon::tela::modos().unwrap_or_default();
        let agora = tema::tela();
        s.escrever("Resolução", x, px(78), 15.0, Estilo::Titulo, t.texto);
        let aviso = if na_hora {
            "Pergunta se a resolução nova fica; sem resposta, volta em 15 s."
        } else {
            "A resolução nova vale depois de reiniciar."
        };
        s.escrever(aviso, x, px(102), 13.0, Estilo::Normal, t.texto_suave);
        let espaco = self.largura - x - px(MARGEM);
        let colunas = 3;
        let largura = ((espaco - (colunas - 1) * px(8)) / colunas).min(px(150));
        let altura = px(36);
        // A orientação: normal ou girada 90° (o celular deitado, ou um
        // monitor em pé).
        let girada = ler_girada();
        s.escrever("Orientação", x, px(132), 13.0, Estilo::Titulo, t.texto);
        for (i, (rotulo, valor)) in [("Normal", false), ("Girada 90°", true)]
            .into_iter()
            .enumerate()
        {
            let q = Retangulo::novo(x + i as i32 * (largura + px(8)), px(154), largura, altura);
            let (fundo, letra) = if girada == valor {
                (t.destaque, t.sobre_destaque)
            } else {
                (t.controle, t.texto)
            };
            s.arredondado(q, px(6), fundo, false);
            let l = libtela::letras::medir(rotulo, 14.0 * tema::fator(), Estilo::Normal)
                .map_or(0, |l| l as i32);
            s.escrever(
                rotulo,
                q.x + (q.largura - l) / 2,
                q.y + px(9),
                14.0,
                Estilo::Normal,
                letra,
            );
            self.alvos.push((Alvo::Girar(valor), q));
        }
        s.escrever("Resoluções", x, px(206), 13.0, Estilo::Titulo, t.texto);
        let topo = px(228);
        let cabem = ((self.altura - topo - px(16)) / (altura + px(8))).max(1) * colunas;
        for (n, &(l, a)) in modos.iter().take(cabem as usize).enumerate() {
            let n = n as i32;
            let q = Retangulo::novo(
                x + (n % colunas) * (largura + px(8)),
                topo + (n / colunas) * (altura + px(8)),
                largura,
                altura,
            );
            let escolhida = (l, a) == agora;
            let (fundo, letra) = if escolhida {
                (t.destaque, t.sobre_destaque)
            } else {
                (t.controle, t.texto)
            };
            s.arredondado(q, px(6), fundo, false);
            let rotulo = format!("{l} x {a}");
            let largura_rotulo =
                libtela::letras::medir(&rotulo, 14.0 * tema::fator(), Estilo::Normal)
                    .map_or(0, |l| l as i32);
            s.escrever(
                &rotulo,
                q.x + (q.largura - largura_rotulo) / 2,
                q.y + px(9),
                14.0,
                Estilo::Normal,
                letra,
            );
            self.alvos.push((Alvo::Resolucao(l, a), q));
        }
    }

    /// Os outros monitores: cada saída de vídeo depois da primeira, com o
    /// que está nela e os botões para ligar num tamanho ou desligar.
    fn desenhar_monitores(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let s = janela.superficie();
        let saidas = libupaon::tela::saidas().unwrap_or_default();
        let (modos, na_hora) = libupaon::tela::modos().unwrap_or_default();
        s.escrever("Outros monitores", x, px(78), 15.0, Estilo::Titulo, t.texto);
        let aviso = if saidas.len() < 2 || !na_hora {
            "Esta placa de vídeo tem um monitor só."
        } else {
            "O monitor 1 é o principal, com a barra. Os outros ficam à direita dele."
        };
        s.escrever(aviso, x, px(102), 13.0, Estilo::Normal, t.texto_suave);
        if saidas.len() < 2 || !na_hora {
            return;
        }
        let largura_linha = self.largura - x - px(MARGEM);
        let principal = tema::tela();
        let mut y = px(136);
        for (n, saida) in saidas.iter().enumerate().skip(1) {
            if y + px(100) > self.altura {
                break;
            }
            let linha = Retangulo::novo(x, y, largura_linha, px(96));
            s.arredondado(linha, px(10), t.borda, false);
            s.arredondado(linha.dentro(1), px(9), t.elevada, false);
            let ligado = saida.largura > 0;
            let estado = if ligado {
                format!("ligado em {} x {}", saida.largura, saida.altura)
            } else if saida.detectada != 0 {
                "desligado".into()
            } else {
                "desligado; o QEMU não diz que há um monitor".into()
            };
            s.escrever(
                &format!("Monitor {}", n + 1),
                linha.x + px(16),
                linha.y + px(12),
                15.0,
                Estilo::Normal,
                t.texto,
            );
            s.escrever(
                &estado,
                linha.x + px(130),
                linha.y + px(13),
                13.0,
                Estilo::Normal,
                t.texto_suave,
            );
            // Os tamanhos: o que o monitor prefere, o do principal e alguns
            // comuns; e "Desligar".
            let mut tamanhos: Vec<(u32, u32)> = Vec::new();
            if saida.preferida_largura > 0 {
                tamanhos.push((saida.preferida_largura, saida.preferida_altura));
            }
            for m in [
                (principal.0 as u32, principal.1 as u32),
                (1024, 768),
                (1280, 800),
                (1920, 1080),
            ] {
                if modos.contains(&m) && !tamanhos.contains(&m) {
                    tamanhos.push(m);
                }
            }
            let mut bx = linha.x + px(16);
            let by = linha.y + px(46);
            let mut botao = |rotulo: &str, alvo: Alvo, escolhido: bool, s: &mut Superficie| {
                let largura = libtela::letras::medir(rotulo, 14.0 * tema::fator(), Estilo::Normal)
                    .map_or(px(80), |l| l as i32)
                    + px(24);
                let q = Retangulo::novo(bx, by, largura, px(34));
                if q.x + q.largura > linha.x + linha.largura - px(8) {
                    return;
                }
                let (fundo, letra) = if escolhido {
                    (t.destaque, t.sobre_destaque)
                } else {
                    (t.controle, t.texto)
                };
                s.arredondado(q, px(6), fundo, false);
                s.escrever(
                    rotulo,
                    q.x + px(12),
                    q.y + px(8),
                    14.0,
                    Estilo::Normal,
                    letra,
                );
                self.alvos.push((alvo, q));
                bx += largura + px(8);
            };
            for (l, a) in tamanhos.into_iter().take(4) {
                let escolhido = ligado && (saida.largura, saida.altura) == (l, a);
                botao(
                    &format!("{l} x {a}"),
                    Alvo::Monitor(n as u8, Some((l, a))),
                    escolhido,
                    s,
                );
            }
            botao("Desligar", Alvo::Monitor(n as u8, None), !ligado, s);
            y += px(108);
        }
    }

    /// As permissões dos apps de fora: um interruptor para cada uma.
    fn desenhar_apps(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let largura = self.largura - x - px(MARGEM);
        if self.permissoes.is_empty() {
            janela.superficie().escrever(
                "Nenhum app instalado pede permissões.",
                x,
                px(84),
                14.0,
                Estilo::Normal,
                t.texto_suave,
            );
            return;
        }
        let mut y = px(78);
        for n in 0..self.permissoes.len() {
            if y + px(68) > self.altura {
                break;
            }
            let linha = &self.permissoes[n];
            let titulo = format!("{}: {}", linha.titulo, linha.permissao.titulo());
            let sem_acesso;
            let explicacao = match (&linha.falha, linha.resposta) {
                (Some(motivo), _) => {
                    sem_acesso = format!("Sem acesso até o app ser atualizado: {motivo}.");
                    sem_acesso.as_str()
                }
                (None, Some(true)) => "Permitida.",
                (None, Some(false)) => "Negada. O app pede de novo só se você ligar aqui.",
                (None, None) => "O app ainda não pediu.",
            };
            let ligado = linha.resposta == Some(true) && linha.falha.is_none();
            let q = Retangulo::novo(x, y, largura, px(68));
            self.interruptor(janela.superficie(), q, &titulo, explicacao, ligado);
            self.alvos.push((Alvo::Permissao(n), q));
            y += px(80);
        }
    }

    /// O modo desenvolvedor: o interruptor e as chaves confiáveis.
    fn desenhar_desenvolvedor(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let largura = self.largura - x - px(MARGEM);
        let linha = Retangulo::novo(x, px(78), largura, px(68));
        let ligado = self.desenvolvedor;
        self.interruptor(
            janela.superficie(),
            linha,
            "Modo desenvolvedor",
            "Instala apps de teste assinados pela chave de um desenvolvedor.",
            ligado,
        );
        self.alvos.push((Alvo::Desenvolvedor, linha));
        let s = janela.superficie();
        let (_, chaves) = ler_desenvolvedor();
        s.escrever(
            "Chaves confiáveis",
            x,
            px(170),
            15.0,
            Estilo::Titulo,
            t.texto,
        );
        let mut y = px(198);
        if chaves.is_empty() {
            s.escrever(
                "Nenhuma. O emulador do SDK traz a do desenvolvedor; num aparelho, use elevar upa desenvolvedor confiar.",
                x,
                y,
                13.0,
                Estilo::Normal,
                t.texto_suave,
            );
        }
        for nome in chaves {
            if y + px(24) > self.altura {
                break;
            }
            s.escrever(&nome, x, y, 14.0, Estilo::Normal, t.texto);
            y += px(24);
        }
    }

    /// Uma linha com um interruptor à direita: azul-maré e a bolinha à
    /// direita quando ligado.
    fn interruptor(
        &self,
        s: &mut Superficie,
        linha: Retangulo,
        titulo: &str,
        explicacao: &str,
        ligado: bool,
    ) {
        let t = tema::atual();
        s.arredondado(linha, px(10), t.borda, false);
        s.arredondado(linha.dentro(1), px(9), t.elevada, false);
        s.escrever(
            titulo,
            linha.x + px(16),
            linha.y + px(13),
            15.0,
            Estilo::Normal,
            t.texto,
        );
        s.escrever(
            explicacao,
            linha.x + px(16),
            linha.y + px(38),
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        let chave = Retangulo::novo(
            linha.x + linha.largura - px(16) - px(44),
            linha.y + px(22),
            px(44),
            px(24),
        );
        s.arredondado(
            chave,
            px(12),
            if ligado { t.destaque } else { t.controle_forte },
            false,
        );
        let bolinha_x = if ligado {
            chave.x + px(22)
        } else {
            chave.x + px(2)
        };
        let bolinha = Retangulo::novo(bolinha_x, chave.y + px(2), px(20), px(20));
        s.arredondado(
            bolinha.dentro(-1),
            px(11),
            misturar(t.borda, 0x000000, 20),
            false,
        );
        s.arredondado(bolinha, px(10), 0xffffff, false);
    }

    fn desenhar_acessibilidade(&mut self, janela: &mut Janela, x: i32) {
        let t = tema::atual();
        let s = janela.superficie();
        let linha = Retangulo::novo(x, px(78), self.largura - x - px(MARGEM), px(68));
        s.arredondado(linha, px(10), t.borda, false);
        s.arredondado(linha.dentro(1), px(9), t.elevada, false);
        s.escrever(
            "Reduzir movimento",
            linha.x + px(16),
            linha.y + px(13),
            15.0,
            Estilo::Normal,
            t.texto,
        );
        s.escrever(
            "Troca as animações das janelas por cortes diretos.",
            linha.x + px(16),
            linha.y + px(38),
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        // O interruptor: azul-maré e a bolinha à direita quando ligado.
        let chave = Retangulo::novo(
            linha.x + linha.largura - px(16) - px(44),
            linha.y + px(22),
            px(44),
            px(24),
        );
        let ligado = self.reduzir_movimento;
        s.arredondado(
            chave,
            px(12),
            if ligado { t.destaque } else { t.controle_forte },
            false,
        );
        let bolinha_x = if ligado {
            chave.x + px(22)
        } else {
            chave.x + px(2)
        };
        let bolinha = Retangulo::novo(bolinha_x, chave.y + px(2), px(20), px(20));
        s.arredondado(
            bolinha.dentro(-1),
            px(11),
            misturar(t.borda, 0x000000, 20),
            false,
        );
        s.arredondado(bolinha, px(10), 0xffffff, false);
        self.alvos.push((Alvo::ReduzirMovimento, linha));
    }

    fn anunciar(&self, secao: Secao) {
        let mut lugares = String::new();
        for (alvo, r) in &self.alvos {
            let nome = match alvo {
                Alvo::Secao(i) => SECOES[*i].nome(),
                Alvo::Tema(false) => "claro",
                Alvo::Tema(true) => "escuro",
                Alvo::Escala(e) => {
                    let (x, y) = r.centro();
                    lugares += &format!(" escala{e}={x},{y}");
                    continue;
                }
                Alvo::Resolucao(l, a) => {
                    let (x, y) = r.centro();
                    lugares += &format!(" {l}x{a}={x},{y}");
                    continue;
                }
                Alvo::Girar(false) => "normal",
                Alvo::Girar(true) => "girada",
                Alvo::Monitor(n, None) => {
                    let (x, y) = r.centro();
                    lugares += &format!(" desligar{}={x},{y}", n + 1);
                    continue;
                }
                Alvo::Monitor(n, Some((l, a))) => {
                    let (x, y) = r.centro();
                    lugares += &format!(" monitor{}-{l}x{a}={x},{y}", n + 1);
                    continue;
                }
                Alvo::ReduzirMovimento => "reduzir",
                Alvo::AreaDeTrabalho(false) => "ilhas",
                Alvo::AreaDeTrabalho(true) => "classico",
                Alvo::Dock(false) => "barra",
                Alvo::Dock(true) => "dock",
                Alvo::Destaque(n) => {
                    let (x, y) = r.centro();
                    let nome = tema::DESTAQUES.get(*n as usize).map_or("?", |d| d.nome);
                    lugares += &format!(" destaque-{nome}={x},{y}");
                    continue;
                }
                Alvo::Desenvolvedor => "desenvolvedor-chave",
                Alvo::Permissao(n) => {
                    let Some(linha) = self.permissoes.get(*n) else {
                        continue;
                    };
                    let (x, y) = r.centro();
                    lugares += &format!(" {}-{}={x},{y}", linha.programa, linha.permissao.nome());
                    continue;
                }
            };
            let (x, y) = r.centro();
            lugares += &format!(" {nome}={x},{y}");
        }
        let apps: String;
        let extra = match secao {
            Secao::Acessibilidade if self.reduzir_movimento => " (reduzir ligado)",
            Secao::Acessibilidade => " (reduzir desligado)",
            Secao::Desenvolvedor if self.desenvolvedor => " (desenvolvedor ligado)",
            Secao::Desenvolvedor => " (desenvolvedor desligado)",
            Secao::Apps => {
                let lista: Vec<String> = self
                    .permissoes
                    .iter()
                    .map(|l| {
                        let resposta = match l.resposta {
                            Some(true) => "sim",
                            Some(false) => "não",
                            None => "sem resposta",
                        };
                        let falha = if l.falha.is_some() { " (falha)" } else { "" };
                        format!("{} {} {resposta}{falha}", l.programa, l.permissao.nome())
                    })
                    .collect();
                apps = format!(" ({})", lista.join(", "));
                &apps
            }
            _ => "",
        };
        eimprimirln!(
            "configuracoes: tela {}{extra};{lugares} escala={}",
            secao.nome(),
            tema::escala()
        );
    }
}

/// Uma miniatura da área de trabalho no tema `opcao`: o fundo, uma janela
/// com a barra de título e a barra de baixo.
fn desenhar_previa(s: &mut Superficie, q: Retangulo, opcao: &Tema) {
    s.arredondado(q, px(12), opcao.borda, false);
    let dentro = q.dentro(1);
    s.arredondado(dentro, px(11), opcao.fundo_topo, false);
    let barra = Retangulo::novo(
        dentro.x,
        dentro.y + dentro.altura - px(18),
        dentro.largura,
        px(18),
    );
    s.arredondado(
        barra,
        px(11),
        misturar(opcao.fundo_base, opcao.barra, 220),
        false,
    );
    s.preencher(
        Retangulo::novo(barra.x, barra.y, barra.largura, px(8)),
        misturar(opcao.fundo_base, opcao.barra, 220),
    );
    s.preencher(
        Retangulo::novo(barra.x, barra.y, barra.largura, 1),
        opcao.borda,
    );
    // O "Upaon." na barra e uma janela em foco.
    s.arredondado(
        Retangulo::novo(barra.x + px(8), barra.y + px(5), px(26), px(8)),
        px(3),
        opcao.controle,
        false,
    );
    let janela = Retangulo::novo(
        dentro.x + px(18),
        dentro.y + px(16),
        dentro.largura - px(64),
        px(70),
    );
    s.arredondado(janela.dentro(-1), px(5), opcao.borda_foco, false);
    s.arredondado(janela, px(4), opcao.superficie, false);
    s.arredondado(
        Retangulo::novo(janela.x, janela.y, janela.largura, px(14)),
        px(4),
        opcao.titulo_foco,
        true,
    );
    s.preencher(
        Retangulo::novo(janela.x, janela.y + px(10), janela.largura, px(4)),
        opcao.titulo_foco,
    );
    for (i, largura) in [px(64), px(44)].into_iter().enumerate() {
        let linha = Retangulo::novo(
            janela.x + px(10),
            janela.y + px(24) + i as i32 * px(12),
            largura,
            px(5),
        );
        s.arredondado(linha, px(2), opcao.texto_suave, false);
    }
    let botao = Retangulo::novo(
        janela.x + janela.largura - px(46),
        janela.y + janela.altura - px(20),
        px(36),
        px(12),
    );
    s.arredondado(botao, px(4), opcao.destaque, false);
}

fn desenhar_sobre(s: &mut Superficie, x: i32) {
    let t = tema::atual();
    s.escrever(
        "Upaon, o sistema operacional da ZinidTech.",
        x,
        px(76),
        15.0,
        Estilo::Normal,
        t.texto,
    );
    s.escrever("Fontes", x, px(120), 15.0, Estilo::Titulo, t.texto);
    let fontes = [
        ("Inter", "a interface"),
        ("Noto Sans", "acentos raros e outras línguas"),
        ("JetBrains Mono", "o Terminal"),
    ];
    let mut y = px(150);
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
            y + px(21),
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        y += px(52);
    }
    s.escrever(
        "As licenças inteiras estão em /sistema/atual/dados/fontes.",
        x,
        y + px(8),
        13.0,
        Estilo::Normal,
        t.texto_suave,
    );
}

/// `reduzir_movimento = true` em `/config/vitral/acessibilidade.toml`.
/// `girada = true` em `/config/vitral/tela-girada.toml` (o `vitral`
/// guarda).
fn ler_girada() -> bool {
    libupaon::arquivos::ler_arquivo("/config/vitral/tela-girada.toml")
        .ok()
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .is_some_and(|t| {
            t.lines().any(|l| {
                l.split('#')
                    .next()
                    .and_then(|l| l.split_once('='))
                    .is_some_and(|(c, v)| c.trim() == "girada" && v.trim() == "true")
            })
        })
}

/// As permissões que os apps instalados pedem (nas entradas do Início que
/// os pacotes trazem) e as respostas da pessoa, em ordem alfabética.
fn ler_permissoes() -> Vec<LinhaPermissao> {
    const PASTA: &str = "/sistema/atual/dados/apps";
    let respostas = Respostas::ler();
    let restricoes = permissoes::Restricoes::ler();
    let mut nomes: Vec<String> = libupaon::arquivos::listar(PASTA)
        .map(|l| {
            l.into_iter()
                .filter(|e| !e.e_pasta() && e.nome.ends_with(".toml"))
                .map(|e| e.nome)
                .collect()
        })
        .unwrap_or_default();
    nomes.sort();
    let mut linhas = Vec::new();
    for nome in nomes {
        let pacote = nome.trim_end_matches(".toml");
        let Some(texto) = libupaon::arquivos::ler_arquivo(&format!("{PASTA}/{nome}"))
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
        else {
            continue;
        };
        let (mut titulo, mut programa, mut pedidas) = (String::new(), String::new(), Vec::new());
        for linha in texto.lines() {
            let linha = linha.split('#').next().unwrap_or("").trim();
            let Some((chave, valor)) = linha.split_once('=') else {
                continue;
            };
            let valor = valor.trim();
            match chave.trim() {
                "nome" => titulo = String::from(valor.trim_matches('"')),
                "programa" => programa = String::from(valor.trim_matches('"')),
                "permissoes" => pedidas = permissoes::ler_lista(valor),
                _ => {}
            }
        }
        // Como no vitral: a entrada só vale para o programa do pacote.
        if programa != pacote {
            continue;
        }
        let restricao = restricoes.do_app(&programa);
        for permissao in pedidas {
            linhas.push(LinhaPermissao {
                falha: restricao
                    .filter(|r| r.bloqueado || r.tira.contains(&permissao))
                    .map(|r| r.motivo.clone()),
                resposta: respostas.resposta(&programa, permissao),
                titulo: if titulo.is_empty() {
                    programa.clone()
                } else {
                    titulo.clone()
                },
                programa: programa.clone(),
                permissao,
            });
        }
    }
    linhas
}

/// O modo desenvolvedor de `/config/desenvolvedor.toml` (o `vitral` e o
/// `upa` gravam): se está ligado e os nomes das chaves confiáveis.
fn ler_desenvolvedor() -> (bool, Vec<String>) {
    let texto = libupaon::arquivos::ler_arquivo("/config/desenvolvedor.toml")
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let mut ligado = false;
    let mut chaves = Vec::new();
    let mut na_raiz = true;
    for linha in texto.lines() {
        let linha = linha.split('#').next().unwrap_or("").trim();
        if linha.starts_with('[') {
            na_raiz = false;
            continue;
        }
        let Some((chave, valor)) = linha.split_once('=') else {
            continue;
        };
        let (chave, valor) = (chave.trim(), valor.trim());
        if na_raiz && chave == "ligado" {
            ligado = valor == "true";
        } else if !na_raiz && chave == "nome" {
            chaves.push(String::from(valor.trim_matches('"')));
        }
    }
    (ligado, chaves)
}

/// Um texto de `/config/vitral/aparencia.toml` (o `vitral` grava), sem as
/// aspas.
/// Se o aparelho é um celular ou um tablet: `edicao=movel` ou
/// `edicao=tablet` na linha de comando do núcleo, ou em
/// `/config/edicao.toml` (como o `vitral` lê).
fn edicao_movel() -> bool {
    let movel = |v: &str| matches!(v, "movel" | "tablet");
    let na_partida = libupaon::arquivos::ler_arquivo("/info/partida")
        .ok()
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .is_some_and(|t| {
            t.split_whitespace()
                .any(|o| o.strip_prefix("edicao=").is_some_and(movel))
        });
    na_partida
        || libupaon::arquivos::ler_arquivo("/config/edicao.toml")
            .ok()
            .map(|t| String::from_utf8_lossy(&t).into_owned())
            .is_some_and(|t| {
                t.lines().any(|l| {
                    l.split('#')
                        .next()
                        .and_then(|l| l.split_once('='))
                        .is_some_and(|(c, v)| {
                            c.trim() == "edicao" && movel(v.trim().trim_matches('"'))
                        })
                })
            })
}

fn ler_da_aparencia(nome: &str) -> Option<String> {
    let texto = libupaon::arquivos::ler_arquivo(ARQUIVO_APARENCIA).ok()?;
    let texto = String::from_utf8(texto).ok()?;
    texto.lines().find_map(|l| {
        let (chave, valor) = l.split('#').next()?.split_once('=')?;
        (chave.trim() == nome).then(|| valor.trim().trim_matches('"').into())
    })
}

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
