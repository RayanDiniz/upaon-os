//! `calculadora`: a Calculadora ZinidTech no Upaon (Etapa 10). Tem a mesma
//! cara e as mesmas funções da versão web (repositório `calculadora`):
//! histórico das contas, tela, e as teclas AC, apagar, ÷, ×, −, +, ponto e
//! igual, com × e ÷ antes de + e −.
//!
//! Esta primeira versão mora no `upaon-os`, como app de teste da
//! `libtela`. Quando a `libtela` estiver estável, ela passa para a pasta
//! `upaon/` do repositório da calculadora (decisão do Rayan, 26/12/2026).
//!
//! Abre pelo `vitral` (`elevar vitral calculadora`). Responde ao toque (o
//! clique do mouse), às setas e ao Enter (foco nas teclas) e ao teclado
//! (números, + - * x /, ponto ou vírgula, = ou Enter, Backspace e Delete).
//! Cada conta feita sai também nos erros: `calculadora: 7+8 = 15`.

#![no_std]
#![no_main]

extern crate alloc;

mod calculo;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use libtela::desenho::largura_texto;
use libtela::tema::px;
use libtela::{Botao, Evento, Fase, Janela, Retangulo, Superficie, Tecla, cor, tema};
use libupaon::eimprimirln;

libupaon::programa!(principal);

const ERRO: &str = "Erro";
const SINAIS: &str = "+−×÷";
const LIMITE_HISTORICO: usize = 50;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Acao {
    Numero(char),
    Sinal(char),
    Limpar,
    Apagar,
    Ponto,
    Igual,
}

struct Tecla_ {
    botao: Botao,
    acao: Acao,
    /// Linha e coluna na grade (a do começo, para as de duas colunas).
    linha: usize,
    coluna: usize,
}

struct Calculadora {
    tela: String,
    acabou_de_calcular: bool,
    historico: Vec<(String, String)>,
    teclas: Vec<Tecla_>,
    focada: Option<usize>,
    apertada: Option<usize>,
    /// Onde começou um toque no visor, que pode virar um arraste do número.
    no_visor: Option<(i32, i32)>,
    caixa: Retangulo,
    painel: Retangulo,
    visor: Retangulo,
    area_historico: Retangulo,
    limpar_historico: Retangulo,
    /// Onde cada conta do histórico ficou na tela, para o toque.
    itens_historico: Vec<(Retangulo, String)>,
}

fn principal() -> i32 {
    let mut janela = match Janela::abrir() {
        Ok(j) => j,
        Err(e) => {
            eimprimirln!("calculadora: {e}");
            return 1;
        }
    };
    let mut c = Calculadora::nova(janela.largura(), janela.altura());
    desenhar_janela(&mut c, &mut janela);
    janela.pronto();
    anunciar(&c);

    while let Some(evento) = janela.proximo_evento() {
        match evento {
            Evento::Fechar => break,
            Evento::Toque { fase, x, y } => {
                // Arrastar o visor leva o número para outro app.
                if c.toque(fase, x, y) {
                    janela.arrastar(&c.tela);
                    continue;
                }
            }
            Evento::Solto { texto, .. } => c.colar(&texto),
            // F1: o aviso "Sobre", preso à janela.
            Evento::Tecla {
                tecla: Tecla::F(1),
                apertada: true,
                ..
            } => {
                janela.avisar(
                    "Calculadora do Upaon. Toque nas teclas ou use o teclado: números, + - * / e Enter.",
                );
                continue;
            }
            // Ctrl+C copia o número da tela (com uma notificação); Ctrl+V
            // pede o texto da área de transferência.
            Evento::Tecla {
                tecla: Tecla::Caractere('c' | 'C'),
                apertada: true,
                modificadores,
            } if modificadores & libtela::modificador::CTRL != 0 => {
                janela.copiar(&c.tela);
                janela.notificar(&alloc::format!("{} copiado", c.tela));
                continue;
            }
            Evento::Tecla {
                tecla: Tecla::Caractere('v' | 'V'),
                apertada: true,
                modificadores,
            } if modificadores & libtela::modificador::CTRL != 0 => {
                janela.pedir_colar();
                continue;
            }
            Evento::Colado(texto) => c.colar(&texto),
            // A calculadora não pede permissões.
            Evento::Permissao { .. } | Evento::LojaFeito { .. } => continue,
            Evento::Tecla {
                tecla,
                apertada: true,
                ..
            } => c.tecla(tecla),
            Evento::Tema => {
                // A escala pode ter mudado: as medidas são refeitas.
                let nova = Calculadora::nova(janela.largura(), janela.altura());
                c = Calculadora {
                    tela: c.tela,
                    acabou_de_calcular: c.acabou_de_calcular,
                    historico: c.historico,
                    focada: c.focada,
                    ..nova
                };
                eimprimirln!(
                    "calculadora: tema {}, escala {}%",
                    tema::nome(tema::atual().escuro),
                    tema::escala()
                );
                desenhar_janela(&mut c, &mut janela);
                anunciar(&c);
                continue;
            }
            Evento::AvisoFechado => {
                eimprimirln!("calculadora: aviso fechado");
                continue;
            }
            Evento::Tecla { .. } | Evento::Texto(_) => continue,
            Evento::Redimensionar { largura, altura } => {
                // A mesma conta e o mesmo histórico, no tamanho novo.
                let nova = Calculadora::nova(largura, altura);
                c = Calculadora {
                    tela: c.tela,
                    acabou_de_calcular: c.acabou_de_calcular,
                    historico: c.historico,
                    focada: c.focada,
                    ..nova
                };
                desenhar_janela(&mut c, &mut janela);
                anunciar(&c);
                continue;
            }
        }
        c.desenhar_tudo(janela.superficie());
        janela.mostrar(c.caixa.dentro(-2));
    }
    0
}

/// As cores de cada tecla, do tema (o vermelho dos sinais e do "=" é da
/// calculadora e não muda).
fn pintar_teclas(teclas: &mut [Tecla_]) {
    let t = tema::atual();
    for tecla in teclas {
        let (fundo, frente) = match tecla.acao {
            Acao::Igual => (cor::VERMELHO, cor::BRANCO),
            Acao::Sinal(_) => (t.controle_forte, cor::VERMELHO),
            Acao::Limpar => (t.controle_forte, t.texto),
            _ => (t.controle, t.texto),
        };
        tecla.botao.fundo = fundo;
        tecla.botao.frente = frente;
    }
}

/// Pinta o fundo e a calculadora e mostra a janela inteira.
fn desenhar_janela(c: &mut Calculadora, janela: &mut Janela) {
    let (l, a) = (janela.largura(), janela.altura());
    janela
        .superficie()
        .preencher(Retangulo::novo(0, 0, l, a), tema::atual().superficie);
    c.desenhar_tudo(janela.superficie());
    janela.mostrar_tudo();
}

/// Escreve nos erros onde cada tecla ficou (para os testes).
fn anunciar(c: &Calculadora) {
    let mut posicoes = String::new();
    for t in &c.teclas {
        let (x, y) = t.botao.area.centro();
        posicoes.push_str(&alloc::format!(" {}={x},{y}", nome_da_tecla(t.acao)));
    }
    let (vx, vy) = c.visor.centro();
    eimprimirln!("calculadora: pronta; teclas:{posicoes} visor={vx},{vy}");
}

/// O nome de uma tecla na lista do começo (para os testes).
fn nome_da_tecla(acao: Acao) -> String {
    match acao {
        Acao::Numero(n) => n.to_string(),
        Acao::Sinal('+') => "mais".into(),
        Acao::Sinal('−') => "menos".into(),
        Acao::Sinal('×') => "vezes".into(),
        Acao::Sinal(_) => "dividir".into(),
        Acao::Limpar => "AC".into(),
        Acao::Apagar => "apagar".into(),
        Acao::Ponto => "ponto".into(),
        Acao::Igual => "igual".into(),
    }
}

impl Calculadora {
    fn nova(largura: i32, altura: i32) -> Self {
        // Numa tela larga, a calculadora fica numa caixa no meio, como no
        // site no computador.
        // As medidas são as de 100%, passadas pela escala da interface.
        let cl = px(420).min(largura - px(32));
        let ca = px(820).min(altura - px(48));
        let caixa = Retangulo::novo((largura - cl) / 2, (altura - ca) / 2, cl, ca);
        let altura_painel = px(470).min(ca * 64 / 100);
        let painel = Retangulo::novo(caixa.x, caixa.y + ca - altura_painel, cl, altura_painel);
        let visor = Retangulo::novo(
            caixa.x + px(20),
            painel.y - px(16) - px(56),
            cl - px(40),
            px(56),
        );
        let area_historico = Retangulo::novo(
            caixa.x + px(20),
            caixa.y + px(16),
            cl - px(40),
            visor.y - caixa.y - px(24),
        );
        let limpar_historico = Retangulo::novo(
            caixa.x + cl - px(20) - px(6 * 16),
            caixa.y + px(10),
            px(6 * 16),
            px(28),
        );

        // A grade das teclas: 4 colunas, 5 linhas, espaço de 10 e borda de 16.
        let (borda, espaco) = (px(16), px(10));
        let lt = (cl - 2 * borda - 3 * espaco) / 4;
        let at = (altura_painel - 2 * borda - 4 * espaco) / 5;
        let celula = |linha: usize, coluna: usize, colunas: i32| {
            Retangulo::novo(
                painel.x + borda + coluna as i32 * (lt + espaco),
                painel.y + borda + linha as i32 * (at + espaco),
                lt * colunas + espaco * (colunas - 1),
                at,
            )
        };
        let mut teclas = Vec::new();
        let mut por = |linha, coluna, colunas, rotulo: &str, acao, fundo, frente| {
            teclas.push(Tecla_ {
                botao: Botao::novo(celula(linha, coluna, colunas), rotulo, fundo, frente),
                acao,
                linha,
                coluna,
            });
        };
        por(0, 0, 2, "AC", Acao::Limpar, 0, 0);
        por(0, 2, 1, "", Acao::Apagar, 0, 0);
        por(0, 3, 1, "÷", Acao::Sinal('÷'), 0, 0);
        for (linha, digitos, s) in [(1, "789", '×'), (2, "456", '−'), (3, "123", '+')] {
            for (coluna, d) in digitos.chars().enumerate() {
                por(linha, coluna, 1, &d.to_string(), Acao::Numero(d), 0, 0);
            }
            por(linha, 3, 1, &s.to_string(), Acao::Sinal(s), 0, 0);
        }
        por(4, 0, 1, "0", Acao::Numero('0'), 0, 0);
        por(4, 1, 1, ".", Acao::Ponto, 0, 0);
        por(4, 2, 2, "=", Acao::Igual, 0, 0);
        pintar_teclas(&mut teclas);

        Self {
            tela: "0".into(),
            acabou_de_calcular: false,
            historico: Vec::new(),
            teclas,
            focada: None,
            apertada: None,
            no_visor: None,
            caixa,
            painel,
            visor,
            area_historico,
            limpar_historico,
            itens_historico: Vec::new(),
        }
    }

    // ---------- As regras da tela (as mesmas do app.js) ----------

    fn vazia(&self) -> bool {
        self.tela == "0" || self.tela == ERRO
    }

    fn ultimo_e_sinal(&self) -> bool {
        self.tela.chars().last().is_some_and(|c| SINAIS.contains(c))
    }

    /// O número que está sendo digitado (o trecho depois do último sinal).
    fn numero_atual(&self) -> &str {
        self.tela
            .rsplit(|c| SINAIS.contains(c))
            .next()
            .unwrap_or("")
    }

    fn digitar(&mut self, n: char) {
        if self.vazia() || self.acabou_de_calcular {
            self.tela = n.to_string();
        } else {
            self.tela.push(n);
        }
        self.acabou_de_calcular = false;
    }

    fn colocar_sinal(&mut self, s: char) {
        self.acabou_de_calcular = false;
        if self.vazia() {
            // Começar com menos deixa fazer conta com número negativo.
            if s == '−' {
                self.tela = "−".into();
            }
            return;
        }
        if self.tela == "−" {
            return;
        }
        if self.ultimo_e_sinal() {
            // Dois sinais seguidos: troca o último pelo novo.
            self.tela.pop();
        }
        self.tela.push(s);
    }

    fn colocar_ponto(&mut self) {
        if self.tela == ERRO || self.acabou_de_calcular {
            self.tela = "0".into();
        }
        self.acabou_de_calcular = false;
        // Cada número aceita um ponto só.
        if self.numero_atual().contains('.') {
            return;
        }
        if self.numero_atual().is_empty() || self.numero_atual() == "−" {
            self.tela.push('0');
        }
        self.tela.push('.');
    }

    fn apagar(&mut self) {
        self.acabou_de_calcular = false;
        if self.tela.chars().count() <= 1 || self.vazia() {
            self.tela = "0".into();
        } else {
            self.tela.pop();
        }
    }

    fn limpar_tela(&mut self) {
        self.acabou_de_calcular = false;
        self.tela = "0".into();
    }

    /// O que veio da área de transferência: os números e a vírgula, como
    /// se fossem digitados.
    fn colar(&mut self, texto: &str) {
        for c in texto.chars() {
            match c {
                '0'..='9' => self.digitar(c),
                '.' | ',' => self.colocar_ponto(),
                _ => {}
            }
        }
    }

    fn calcular(&mut self) {
        if self.vazia() {
            return;
        }
        let conta = self.tela.clone();
        match calculo::avaliar(&conta) {
            Ok(total) => {
                let resultado = calculo::formatar(total);
                self.tela = para_tela(&resultado);
                eimprimirln!("calculadora: {conta} = {}", self.tela);
                if conta != resultado {
                    self.historico.push((conta, resultado));
                    if self.historico.len() > LIMITE_HISTORICO {
                        self.historico.remove(0);
                    }
                }
            }
            Err(_) => {
                self.tela = ERRO.into();
                eimprimirln!("calculadora: {conta} = {ERRO}");
            }
        }
        self.acabou_de_calcular = true;
    }

    fn fazer(&mut self, acao: Acao) {
        match acao {
            Acao::Numero(n) => self.digitar(n),
            Acao::Sinal(s) => self.colocar_sinal(s),
            Acao::Limpar => self.limpar_tela(),
            Acao::Apagar => self.apagar(),
            Acao::Ponto => self.colocar_ponto(),
            Acao::Igual => self.calcular(),
        }
    }

    // ---------- Toque e teclado ----------

    fn tecla_em(&self, x: i32, y: i32) -> Option<usize> {
        self.teclas.iter().position(|t| t.botao.area.contem(x, y))
    }

    /// Devolve `true` quando o toque virou um arraste do número do visor.
    fn toque(&mut self, fase: Fase, x: i32, y: i32) -> bool {
        match fase {
            Fase::Comeco => {
                self.apertada = self.tecla_em(x, y);
                self.no_visor = self.visor.contem(x, y).then_some((x, y));
            }
            Fase::Movendo if self.no_visor.is_some() => {
                let (x0, y0) = self.no_visor.unwrap_or((x, y));
                if (x - x0).abs().max((y - y0).abs()) >= 8 {
                    self.no_visor = None;
                    return true;
                }
            }
            Fase::Movendo => {
                if self.apertada != self.tecla_em(x, y) {
                    self.apertada = None;
                }
            }
            Fase::Fim => {
                if let Some(i) = self.apertada.take() {
                    if self.tecla_em(x, y) == Some(i) {
                        self.fazer(self.teclas[i].acao);
                    }
                } else if self.limpar_historico.contem(x, y) {
                    self.historico.clear();
                } else if let Some((_, resultado)) =
                    self.itens_historico.iter().find(|(r, _)| r.contem(x, y))
                {
                    // Tocar numa conta do histórico põe o resultado na tela.
                    self.tela = para_tela(resultado);
                    self.acabou_de_calcular = true;
                }
            }
        }
        false
    }

    fn tecla(&mut self, tecla: Tecla) {
        match tecla {
            Tecla::Cima | Tecla::Baixo | Tecla::Esquerda | Tecla::Direita => self.mover_foco(tecla),
            Tecla::Ok => match self.focada {
                Some(i) => self.fazer(self.teclas[i].acao),
                None => self.calcular(),
            },
            Tecla::Apagar => self.apagar(),
            Tecla::Excluir => self.limpar_tela(),
            Tecla::Caractere(c) => match c {
                '0'..='9' => self.digitar(c),
                '+' => self.colocar_sinal('+'),
                '-' => self.colocar_sinal('−'),
                '*' | 'x' => self.colocar_sinal('×'),
                '/' => self.colocar_sinal('÷'),
                '.' | ',' => self.colocar_ponto(),
                '=' => self.calcular(),
                _ => {}
            },
            _ => {}
        }
    }

    /// As setas andam pela grade de teclas. A primeira seta mostra o foco
    /// no 7.
    fn mover_foco(&mut self, tecla: Tecla) {
        let Some(atual) = self.focada else {
            self.focada = self.teclas.iter().position(|t| t.acao == Acao::Numero('7'));
            return;
        };
        let (linha, coluna) = (
            self.teclas[atual].linha as i32,
            self.teclas[atual].coluna as i32,
        );
        let largura = |t: &Tecla_| {
            if t.botao.area.largura > self.teclas[1].botao.area.largura {
                2
            } else {
                1
            }
        };
        let (dl, dc) = match tecla {
            Tecla::Cima => (-1, 0),
            Tecla::Baixo => (1, 0),
            Tecla::Esquerda => (0, -1),
            _ => (0, largura(&self.teclas[atual])),
        };
        let (nl, nc) = ((linha + dl).clamp(0, 4), (coluna + dc).clamp(0, 3));
        // A tecla que cobre (nl, nc), contando as de duas colunas.
        if let Some(i) = self.teclas.iter().position(|t| {
            t.linha as i32 == nl && (t.coluna as i32..t.coluna as i32 + largura(t)).contains(&nc)
        }) {
            self.focada = Some(i);
        }
    }

    // ---------- Desenho ----------

    /// Desenha a caixa da calculadora (o fundo em volta é desenhado uma vez,
    /// no começo).
    fn desenhar_tudo(&mut self, s: &mut Superficie) {
        let t = tema::atual();
        s.preencher(self.caixa.dentro(-2), t.superficie);
        // A caixa, com a borda fina.
        s.arredondado(self.caixa.dentro(-1), px(29), t.borda, false);
        s.arredondado(self.caixa, px(28), t.superficie, false);
        self.desenhar_historico(s);
        self.desenhar_visor(s);
        // O painel das teclas: cantos de 24 em cima e os da caixa embaixo.
        s.arredondado(self.painel, px(28), t.elevada, false);
        let faixa = Retangulo::novo(self.painel.x, self.painel.y, self.painel.largura, px(56));
        s.preencher(
            Retangulo::novo(faixa.x, faixa.y, faixa.largura, px(28)),
            t.superficie,
        );
        s.arredondado(faixa, px(24), t.elevada, true);
        for (i, tecla) in self.teclas.iter().enumerate() {
            tecla.botao.desenhar(
                s,
                t.elevada,
                4,
                self.focada == Some(i),
                self.apertada == Some(i),
            );
            if tecla.acao == Acao::Apagar {
                desenhar_apagar(s, tecla.botao.area, t.texto);
            }
        }
    }

    fn desenhar_visor(&self, s: &mut Superficie) {
        // A maior letra que cabe.
        let escala = [6, 5, 4, 3, 2]
            .into_iter()
            .find(|&e| largura_texto(&self.tela, e) <= self.visor.largura)
            .unwrap_or(2);
        let x = self.visor.x + self.visor.largura - largura_texto(&self.tela, escala);
        let y = self.visor.y + self.visor.altura - px(8 * escala);
        s.texto(&self.tela, x, y, escala, tema::atual().texto);
    }

    fn desenhar_historico(&mut self, s: &mut Superficie) {
        let r = self.area_historico;
        s.texto(
            "Histórico",
            r.x,
            self.caixa.y + px(16),
            2,
            tema::atual().texto_suave,
        );
        s.texto_centrado("Limpar", self.limpar_historico, 2, cor::VERMELHO);
        self.itens_historico.clear();
        let altura_linha = px(30);
        let fundo_lista = r.y + r.altura;
        if self.historico.is_empty() {
            let x = r.x + r.largura - largura_texto("aparecem aqui.", 2);
            s.texto(
                "As contas que você fizer",
                r.x + r.largura - largura_texto("As contas que você fizer", 2),
                fundo_lista - 2 * altura_linha,
                2,
                tema::atual().texto_apagado,
            );
            s.texto(
                "aparecem aqui.",
                x,
                fundo_lista - altura_linha,
                2,
                tema::atual().texto_apagado,
            );
            return;
        }
        let cabem = ((r.altura - px(40)) / altura_linha).max(0) as usize;
        let inicio = self.historico.len().saturating_sub(cabem);
        for (n, (conta, resultado)) in self.historico[inicio..].iter().enumerate() {
            let y = fundo_lista - (self.historico.len() - inicio - n) as i32 * altura_linha;
            let resultado_tela = alloc::format!("= {}", para_tela(resultado));
            let lr = largura_texto(&resultado_tela, 2);
            let x_resultado = r.x + r.largura - lr;
            // A conta, cortada se não couber.
            let espaco = r.largura - lr - px(16);
            let mut conta_tela: String = conta.clone();
            while largura_texto(&conta_tela, 2) > espaco && conta_tela.chars().count() > 2 {
                conta_tela.remove(0);
            }
            let x_conta = x_resultado - px(16) - largura_texto(&conta_tela, 2);
            s.texto(&conta_tela, x_conta, y, 2, tema::atual().texto_suave);
            s.texto(&resultado_tela, x_resultado, y, 2, tema::atual().texto);
            self.itens_historico.push((
                Retangulo::novo(r.x, y - px(6), r.largura, altura_linha),
                resultado.clone(),
            ));
        }
    }
}

/// Na tela, o menos de um resultado negativo aparece como o sinal da tecla.
fn para_tela(resultado: &str) -> String {
    match resultado.strip_prefix('-') {
        Some(resto) => alloc::format!("−{resto}"),
        None => resultado.into(),
    }
}

/// O símbolo de apagar (uma etiqueta apontando para a esquerda com um x),
/// desenhado com linhas.
fn desenhar_apagar(s: &mut Superficie, area: Retangulo, cor: u32) {
    let (cx, cy) = area.centro();
    let (l, a) = (px(30), px(22));
    let (x0, y0) = (cx - l / 2, cy - a / 2);
    let linha = |s: &mut Superficie, (ax, ay): (i32, i32), (bx, by): (i32, i32)| {
        let passos = (bx - ax).abs().max((by - ay).abs()).max(1);
        for i in 0..=passos {
            let x = ax + (bx - ax) * i / passos;
            let y = ay + (by - ay) * i / passos;
            s.preencher(Retangulo::novo(x - 1, y - 1, px(2), px(2)), cor);
        }
    };
    let ponta = (x0, cy);
    let (sup_e, sup_d) = ((x0 + px(9), y0), (x0 + l, y0));
    let (inf_e, inf_d) = ((x0 + px(9), y0 + a), (x0 + l, y0 + a));
    linha(s, ponta, sup_e);
    linha(s, sup_e, sup_d);
    linha(s, sup_d, inf_d);
    linha(s, inf_d, inf_e);
    linha(s, inf_e, ponta);
    let (mx, my) = (x0 + px(19), cy);
    let d = px(5);
    linha(s, (mx - d, my - d), (mx + d, my + d));
    linha(s, (mx - d, my + d), (mx + d, my - d));
}
