//! `instalador`: instala o Upaon com telas (Etapa 12d).
//!
//! O `vitral` o abre pelo ícone "Instalar o Upaon" da área de trabalho de
//! teste, ou na tela inteira quando a imagem liga em "Instalar o Upaon". Ele
//! roda como a raiz (só na imagem de instalação) e vai em passos, com
//! Voltar e Avançar:
//!
//! 1. boas-vindas;
//! 2. idioma e teclado;
//! 3. fuso horário;
//! 4. o disco, avisando que tudo nele será apagado, com a confirmação;
//! 5. a conta da pessoa: nome, usuário e senha (duas vezes);
//! 6. o resumo, com o botão Instalar;
//! 7. o andamento, e no fim o pedido de tirar a imagem e reiniciar.
//!
//! O trabalho de instalar é o da `libinstalar`, o mesmo do `instalar` do
//! Terminal, mais a conta da pessoa e a região no disco de dados.
//!
//! Para os testes, a cada tela ele escreve nos erros onde ficou cada coisa
//! que se toca (`instalador: tela <nome>; avancar=x,y ...`).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libinstalar::{MIB_MINIMO, Pessoa, Regiao};
use libtela::desenho::largura_texto;
use libtela::tema::px;
use libtela::{Evento, Fase, Janela, Retangulo, Superficie, Tecla, tema};
use libupaon::eimprimirln;

libupaon::programa!(principal);

const IDIOMAS: &[(&str, &str)] = &[("pt-BR", "Português (Brasil)")];
const TECLADOS: &[(&str, &str)] = &[("us", "Americano (US)")];
/// Os fusos do Brasil, sem horário de verão desde 2019, e o UTC.
const FUSOS: &[(&str, &str)] = &[
    ("America/Sao_Paulo", "Brasília (UTC-3)"),
    ("America/Manaus", "Manaus (UTC-4)"),
    ("America/Rio_Branco", "Rio Branco (UTC-5)"),
    ("America/Noronha", "Fernando de Noronha (UTC-2)"),
    ("UTC", "UTC"),
];
const MENOR_SENHA: usize = 4;
const MAIOR_CAMPO: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Passo {
    BoasVindas,
    Idioma,
    Fuso,
    Disco,
    Conta,
    Resumo,
    Instalando,
    Pronto,
    Erro,
}

impl Passo {
    fn nome(self) -> &'static str {
        match self {
            Passo::BoasVindas => "boas-vindas",
            Passo::Idioma => "idioma",
            Passo::Fuso => "fuso",
            Passo::Disco => "disco",
            Passo::Conta => "conta",
            Passo::Resumo => "resumo",
            Passo::Instalando => "instalando",
            Passo::Pronto => "pronto",
            Passo::Erro => "erro",
        }
    }

    fn proximo(self) -> Passo {
        match self {
            Passo::BoasVindas => Passo::Idioma,
            Passo::Idioma => Passo::Fuso,
            Passo::Fuso => Passo::Disco,
            Passo::Disco => Passo::Conta,
            Passo::Conta => Passo::Resumo,
            outro => outro,
        }
    }

    fn anterior(self) -> Passo {
        match self {
            Passo::Idioma => Passo::BoasVindas,
            Passo::Fuso => Passo::Idioma,
            Passo::Disco => Passo::Fuso,
            Passo::Conta => Passo::Disco,
            Passo::Resumo | Passo::Erro => Passo::Conta,
            outro => outro,
        }
    }
}

/// Um disco inteiro em que dá para instalar.
struct DiscoBom {
    nome: String,
    mib: u64,
    descricao: String,
}

/// O que se toca numa tela.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Alvo {
    Avancar,
    Voltar,
    Opcao(usize),
    Confirmar,
    Campo(usize),
    Reiniciar,
}

struct Instalador {
    largura: i32,
    altura: i32,
    passo: Passo,
    idioma: usize,
    teclado: usize,
    fuso: usize,
    discos: Vec<DiscoBom>,
    disco: usize,
    confirmado: bool,
    /// Nome, usuário, senha e a senha de novo.
    campos: [String; 4],
    usuario_mexido: bool,
    campo: usize,
    erro: String,
    andamento: (usize, usize, String),
    alvos: Vec<(Alvo, Retangulo)>,
}

fn principal() -> i32 {
    let mut janela = match Janela::abrir() {
        Ok(j) => j,
        Err(e) => {
            eimprimirln!("instalador: {e}");
            return 1;
        }
    };
    let mut i = Instalador::novo(janela.largura(), janela.altura());
    if !libinstalar::ligado_pela_imagem() {
        i.erro = String::from(
            "O Upaon não ligou pela imagem de instalação (o pendrive ou a ISO), então não há o que instalar.",
        );
        i.passo = Passo::Erro;
    }
    i.desenhar(&mut janela);
    janela.pronto();

    while let Some(evento) = janela.proximo_evento() {
        match evento {
            Evento::Fechar => {
                if i.passo == Passo::Instalando {
                    continue;
                }
                break;
            }
            Evento::Toque {
                fase: Fase::Fim,
                x,
                y,
            } => {
                let alvo = i
                    .alvos
                    .iter()
                    .find(|(_, r)| r.contem(x, y))
                    .map(|(a, _)| *a);
                if let Some(alvo) = alvo {
                    i.tocar(alvo, &mut janela);
                }
            }
            Evento::Tecla {
                tecla,
                apertada: true,
                ..
            } => i.tecla(tecla, &mut janela),
            Evento::Tema => {}
            Evento::Redimensionar { largura, altura } => {
                i.largura = largura;
                i.altura = altura;
            }
            _ => continue,
        }
        i.desenhar(&mut janela);
    }
    0
}

impl Instalador {
    fn novo(largura: i32, altura: i32) -> Self {
        let discos = libinstalar::discos()
            .into_iter()
            .filter(|d| {
                libinstalar::inteiro(&d.nome)
                    && d.mib >= MIB_MINIMO
                    && !d.resto.contains("só-leitura")
            })
            .map(|d| DiscoBom {
                nome: d.nome,
                mib: d.mib,
                descricao: d.resto,
            })
            .collect();
        Self {
            largura,
            altura,
            passo: Passo::BoasVindas,
            idioma: 0,
            teclado: 0,
            fuso: 0,
            discos,
            disco: 0,
            confirmado: false,
            campos: Default::default(),
            usuario_mexido: false,
            campo: 0,
            erro: String::new(),
            andamento: (0, 0, String::new()),
            alvos: Vec::new(),
        }
    }

    fn tocar(&mut self, alvo: Alvo, janela: &mut Janela) {
        match alvo {
            Alvo::Avancar => self.avancar(janela),
            Alvo::Voltar => {
                self.erro.clear();
                self.passo = self.passo.anterior();
            }
            Alvo::Opcao(n) => match self.passo {
                _ if !self.erro.is_empty() && self.passo == Passo::Disco => {
                    self.erro.clear();
                    if n != self.disco {
                        self.confirmado = false;
                    }
                    self.disco = n;
                }
                Passo::Fuso => self.fuso = n,
                Passo::Disco => {
                    if n != self.disco {
                        self.confirmado = false;
                    }
                    self.disco = n;
                }
                _ => {}
            },
            Alvo::Confirmar => {
                self.erro.clear();
                self.confirmado = !self.confirmado;
            }
            Alvo::Campo(n) => self.campo = n,
            Alvo::Reiniciar => {
                eimprimirln!("instalador: reiniciando");
                let erro = libupaon::reiniciar();
                eimprimirln!("instalador: não consegui reiniciar: {erro}");
            }
        }
    }

    fn tecla(&mut self, tecla: Tecla, janela: &mut Janela) {
        if self.passo == Passo::Conta {
            match tecla {
                Tecla::Caractere(c) if !c.is_control() => {
                    let campo = &mut self.campos[self.campo];
                    if campo.chars().count() < MAIOR_CAMPO {
                        campo.push(c);
                    }
                    if self.campo == 1 {
                        self.usuario_mexido = true;
                    }
                    if self.campo == 0 && !self.usuario_mexido {
                        self.campos[1] = sugerir_usuario(&self.campos[0]);
                    }
                    return;
                }
                Tecla::Apagar => {
                    self.campos[self.campo].pop();
                    if self.campo == 0 && !self.usuario_mexido {
                        self.campos[1] = sugerir_usuario(&self.campos[0]);
                    }
                    return;
                }
                Tecla::Tab | Tecla::Baixo => {
                    self.campo = (self.campo + 1) % 4;
                    return;
                }
                Tecla::Cima => {
                    self.campo = (self.campo + 3) % 4;
                    return;
                }
                Tecla::Ok if self.campo < 3 => {
                    self.campo += 1;
                    return;
                }
                _ => {}
            }
        }
        match tecla {
            Tecla::Ok => self.avancar(janela),
            Tecla::Voltar => {
                self.erro.clear();
                self.passo = self.passo.anterior();
            }
            Tecla::Cima | Tecla::Baixo => {
                let (atual, total) = match self.passo {
                    Passo::Fuso => (&mut self.fuso, FUSOS.len()),
                    Passo::Disco => (&mut self.disco, self.discos.len()),
                    _ => return,
                };
                if total == 0 {
                    return;
                }
                *atual = if tecla == Tecla::Cima {
                    (*atual + total - 1) % total
                } else {
                    (*atual + 1) % total
                };
                if self.passo == Passo::Disco {
                    self.confirmado = false;
                }
            }
            Tecla::Caractere(' ') if self.passo == Passo::Disco => {
                self.confirmado = !self.confirmado;
            }
            _ => {}
        }
    }

    fn avancar(&mut self, janela: &mut Janela) {
        self.erro.clear();
        match self.passo {
            Passo::Disco => {
                if self.discos.is_empty() {
                    self.erro = format!(
                        "Nenhum disco serve: o Upaon precisa de um disco de pelo menos {MIB_MINIMO} MiB."
                    );
                    return;
                }
                if !self.confirmado {
                    self.erro =
                        String::from("Marque a confirmação de que o disco pode ser apagado.");
                    return;
                }
            }
            Passo::Conta => {
                if let Err(e) = self.conferir_conta() {
                    self.erro = e;
                    return;
                }
            }
            Passo::Resumo => {
                self.instalar(janela);
                return;
            }
            Passo::Pronto | Passo::Instalando | Passo::Erro => return,
            _ => {}
        }
        self.passo = self.passo.proximo();
    }

    fn conferir_conta(&self) -> Result<(), String> {
        let [nome, usuario, senha, de_novo] = &self.campos;
        if nome.trim().is_empty() {
            return Err(String::from("Escreva o seu nome."));
        }
        if !libcontas::nome_valido(usuario) || usuario == "raiz" || usuario == "upaon" {
            return Err(String::from(
                "O usuário começa com letra e tem só letras minúsculas, números, - e _.",
            ));
        }
        if senha.chars().count() < MENOR_SENHA {
            return Err(format!(
                "A senha precisa de pelo menos {MENOR_SENHA} letras."
            ));
        }
        if senha != de_novo {
            return Err(String::from("As duas senhas estão diferentes."));
        }
        Ok(())
    }

    fn instalar(&mut self, janela: &mut Janela) {
        let Some(disco) = self.discos.get(self.disco) else {
            return;
        };
        let nome_disco = disco.nome.clone();
        self.passo = Passo::Instalando;
        self.andamento = (0, 6, String::from("Gerando a senha"));
        self.desenhar(janela);
        let hash = libcontas::senhas::gerar(&self.campos[2]);
        let pessoa = Pessoa {
            nome: self.campos[0].trim(),
            usuario: &self.campos[1],
            hash_da_senha: &hash,
        };
        let regiao = Regiao {
            idioma: IDIOMAS[self.idioma].0,
            teclado: TECLADOS[self.teclado].0,
            fuso: FUSOS[self.fuso].0,
        };
        eimprimirln!(
            "instalador: instalando no {nome_disco}, com a conta {}",
            pessoa.usuario
        );
        let total = libinstalar::passos(Some(&pessoa));
        let resultado = {
            let andamento = &mut self.andamento;
            libinstalar::instalar(
                &nome_disco,
                Some(&pessoa),
                Some(&regiao),
                &mut |n, texto| {
                    eimprimirln!("instalador: {n}/{total} {texto}");
                    *andamento = (n, total, texto.into());
                    desenhar_andamento(janela, andamento);
                },
            )
        };
        match resultado {
            Ok(()) => {
                eimprimirln!("instalador: pronto, o Upaon está instalado no {nome_disco}");
                self.passo = Passo::Pronto;
            }
            Err(e) => {
                eimprimirln!("instalador: {e}");
                self.erro = format!("A instalação parou: {e}");
                self.passo = Passo::Erro;
            }
        }
    }

    // ---- Desenho ----

    fn desenhar(&mut self, janela: &mut Janela) {
        self.alvos.clear();
        let (l, a) = (self.largura, self.altura);
        let s = janela.superficie();
        s.preencher(Retangulo::novo(0, 0, l, a), tema::atual().superficie);
        let margem = px(32);
        let largura_util = l - 2 * margem;
        let titulo = match self.passo {
            Passo::BoasVindas => "Instalar o Upaon",
            Passo::Idioma => "Idioma e teclado",
            Passo::Fuso => "Fuso horário",
            Passo::Disco => "Onde instalar",
            Passo::Conta => "A sua conta",
            Passo::Resumo => "Tudo pronto para instalar",
            Passo::Instalando => "Instalando o Upaon",
            Passo::Pronto => "O Upaon está instalado",
            Passo::Erro => "Não deu para instalar",
        };
        s.texto(titulo, margem, margem, 3, tema::atual().texto);
        let mut y = margem + px(48);
        let paragrafo = |s: &mut Superficie, texto: &str, y: &mut i32, cor_texto: u32| {
            for linha in quebrar(texto, largura_util, 2) {
                s.texto(&linha, margem, *y, 2, cor_texto);
                *y += px(22);
            }
            *y += px(10);
        };
        let linha_opcao = px(44);
        match self.passo {
            Passo::BoasVindas => {
                paragrafo(
                    s,
                    "Este instalador põe o Upaon no disco do computador, para ele ligar sem o pendrive ou a ISO.",
                    &mut y,
                    tema::atual().texto,
                );
                paragrafo(
                    s,
                    "Ele usa o disco inteiro e apaga o que houver nele. Antes de apagar, ele pergunta.",
                    &mut y,
                    tema::atual().texto_suave,
                );
            }
            Passo::Idioma => {
                paragrafo(s, "Idioma", &mut y, tema::atual().texto_suave);
                let r = Retangulo::novo(margem, y, largura_util, linha_opcao - px(6));
                opcao(s, r, IDIOMAS[self.idioma].1, true);
                y += linha_opcao + px(12);
                paragrafo(s, "Teclado", &mut y, tema::atual().texto_suave);
                let r = Retangulo::novo(margem, y, largura_util, linha_opcao - px(6));
                opcao(s, r, TECLADOS[self.teclado].1, true);
                y += linha_opcao + px(12);
                paragrafo(
                    s,
                    "Por enquanto, o Upaon fala português e lê o teclado americano. O teclado ABNT2 chega depois.",
                    &mut y,
                    tema::atual().texto_suave,
                );
            }
            Passo::Fuso => {
                for (n, (_, nome)) in FUSOS.iter().enumerate() {
                    let r = Retangulo::novo(margem, y, largura_util, linha_opcao - px(6));
                    opcao(s, r, nome, n == self.fuso);
                    self.alvos.push((Alvo::Opcao(n), r));
                    y += linha_opcao;
                }
            }
            Passo::Disco => {
                if self.discos.is_empty() {
                    paragrafo(
                        s,
                        &format!(
                            "Nenhum disco serve: o Upaon precisa de um disco de pelo menos {MIB_MINIMO} MiB."
                        ),
                        &mut y,
                        tema::atual().texto,
                    );
                }
                for (n, d) in self.discos.iter().enumerate() {
                    let r = Retangulo::novo(margem, y, largura_util, linha_opcao - px(6));
                    let texto = if d.descricao.is_empty() {
                        format!("{}  {} MiB", d.nome, d.mib)
                    } else {
                        format!("{}  {} MiB  {}", d.nome, d.mib, d.descricao)
                    };
                    opcao(s, r, &texto, n == self.disco);
                    self.alvos.push((Alvo::Opcao(n), r));
                    y += linha_opcao;
                }
                if let Some(d) = self.discos.get(self.disco) {
                    y += px(8);
                    let perdidas = libinstalar::o_que_se_perde(&d.nome);
                    let aviso = if perdidas.is_empty() {
                        format!("Tudo o que estiver no {} vai ser apagado.", d.nome)
                    } else {
                        format!(
                            "O {} tem {} partições, que vão ser apagadas com tudo o que há nelas.",
                            d.nome,
                            perdidas.len()
                        )
                    };
                    paragrafo(s, &aviso, &mut y, tema::atual().texto);
                    let caixa = Retangulo::novo(margem, y, px(28), px(28));
                    s.arredondado(caixa, px(6), tema::atual().borda, false);
                    if self.confirmado {
                        s.arredondado(caixa.dentro(px(5)), px(4), tema::atual().destaque, false);
                    }
                    let rotulo = format!("Apagar o {} e instalar o Upaon nele", d.nome);
                    s.texto(&rotulo, margem + px(40), y + px(6), 2, tema::atual().texto);
                    let toque = Retangulo::novo(
                        margem,
                        y - px(6),
                        px(48) + largura_texto(&rotulo, 2),
                        px(40),
                    );
                    self.alvos.push((Alvo::Confirmar, toque));
                    y += px(48);
                }
            }
            Passo::Conta => {
                let rotulos = ["Seu nome", "Nome de usuário", "Senha", "A senha de novo"];
                for (n, rotulo) in rotulos.iter().enumerate() {
                    s.texto(rotulo, margem, y, 2, tema::atual().texto_suave);
                    y += px(22);
                    let r = Retangulo::novo(margem, y, largura_util.min(px(480)), px(36));
                    s.arredondado(
                        r,
                        8,
                        if n == self.campo {
                            tema::atual().destaque
                        } else {
                            tema::atual().borda
                        },
                        false,
                    );
                    s.arredondado(r.dentro(px(2)), px(6), tema::atual().elevada, false);
                    let valor = if n >= 2 {
                        "*".repeat(self.campos[n].chars().count())
                    } else {
                        self.campos[n].clone()
                    };
                    let mut mostrado = valor;
                    if n == self.campo {
                        mostrado.push('_');
                    }
                    s.texto(
                        &mostrado,
                        r.x + px(12),
                        r.y + px(10),
                        2,
                        tema::atual().texto,
                    );
                    self.alvos.push((Alvo::Campo(n), r));
                    y += px(48);
                }
            }
            Passo::Resumo => {
                let disco = self
                    .discos
                    .get(self.disco)
                    .map(|d| format!("{} ({} MiB), apagado inteiro", d.nome, d.mib))
                    .unwrap_or_default();
                for (rotulo, valor) in [
                    ("Idioma", String::from(IDIOMAS[self.idioma].1)),
                    ("Teclado", String::from(TECLADOS[self.teclado].1)),
                    ("Fuso horário", String::from(FUSOS[self.fuso].1)),
                    ("Disco", disco),
                    (
                        "Conta",
                        format!("{} ({})", self.campos[1], self.campos[0].trim()),
                    ),
                ] {
                    s.texto(rotulo, margem, y, 2, tema::atual().texto_suave);
                    s.texto(&valor, margem + px(240), y, 2, tema::atual().texto);
                    y += px(30);
                }
                y += px(10);
                paragrafo(
                    s,
                    "Toque em Instalar para começar. O disco é apagado nesse momento.",
                    &mut y,
                    tema::atual().texto,
                );
            }
            Passo::Instalando => {}
            Passo::Pronto => {
                paragrafo(
                    s,
                    &format!(
                        "A sua conta {} já está no disco. Tire o pendrive ou a ISO e reinicie: o Upaon vai ligar pelo disco e, na primeira vez, preparar o sistema.",
                        self.campos[1]
                    ),
                    &mut y,
                    tema::atual().texto,
                );
            }
            Passo::Erro => {}
        }
        if !self.erro.is_empty() {
            let erro = self.erro.clone();
            paragrafo(s, &erro, &mut y, tema::atual().perigo);
        }

        // Os botões de baixo.
        let (lb, ab) = (px(180), px(48));
        let baixo = a - margem - ab;
        let direita = Retangulo::novo(l - margem - lb, baixo, lb, ab);
        let esquerda = Retangulo::novo(l - margem - 2 * lb - px(16), baixo, lb, ab);
        let principal = match self.passo {
            Passo::Resumo => Some((Alvo::Avancar, "Instalar")),
            Passo::Pronto => Some((Alvo::Reiniciar, "Reiniciar")),
            Passo::Instalando | Passo::Erro => None,
            _ => Some((Alvo::Avancar, "Avançar")),
        };
        if let Some((alvo, rotulo)) = principal {
            s.arredondado(direita, px(14), tema::atual().destaque, false);
            s.texto_centrado(rotulo, direita, 2, tema::atual().sobre_destaque);
            self.alvos.push((alvo, direita));
        }
        let voltar = !matches!(
            self.passo,
            Passo::BoasVindas | Passo::Instalando | Passo::Pronto
        ) && libinstalar::ligado_pela_imagem();
        if voltar {
            s.arredondado(esquerda, px(14), tema::atual().controle, false);
            s.texto_centrado("Voltar", esquerda, 2, tema::atual().texto);
            self.alvos.push((Alvo::Voltar, esquerda));
        }
        if self.passo == Passo::Instalando {
            let andamento = self.andamento.clone();
            desenhar_andamento(janela, &andamento);
        } else {
            janela.mostrar_tudo();
        }
        self.anunciar();
    }

    /// Escreve nos erros onde fica cada coisa da tela (para os testes).
    fn anunciar(&self) {
        let mut lugares = String::new();
        for (alvo, r) in &self.alvos {
            let nome = match alvo {
                Alvo::Avancar => String::from("avancar"),
                Alvo::Voltar => String::from("voltar"),
                Alvo::Opcao(n) => format!("opcao{n}"),
                Alvo::Confirmar => String::from("confirmar"),
                Alvo::Campo(n) => format!("campo{n}"),
                Alvo::Reiniciar => String::from("reiniciar"),
            };
            let (x, y) = r.centro();
            lugares += &format!(" {nome}={x},{y}");
        }
        eimprimirln!("instalador: tela {};{lugares}", self.passo.nome());
    }
}

/// A barra de andamento e o passo, no meio da janela.
fn desenhar_andamento(janela: &mut Janela, (n, total, texto): &(usize, usize, String)) {
    let (l, a) = (janela.largura(), janela.altura());
    let s = janela.superficie();
    let margem = px(32);
    let barra = Retangulo::novo(margem, a / 2 - px(12), l - 2 * margem, px(24));
    s.preencher(
        Retangulo::novo(0, barra.y - px(60), l, barra.altura + px(120)),
        tema::atual().superficie,
    );
    s.arredondado(barra, px(12), tema::atual().elevada, false);
    if *total > 0 && *n > 0 {
        let cheia = barra.largura * *n as i32 / *total as i32;
        s.arredondado(
            Retangulo::novo(barra.x, barra.y, cheia.max(px(24)), barra.altura),
            12,
            tema::atual().destaque,
            false,
        );
    }
    let linha = if *total > 0 && *n > 0 {
        format!("{n} de {total}: {texto}")
    } else {
        texto.clone()
    };
    s.texto(&linha, margem, barra.y - px(40), 2, tema::atual().texto);
    s.texto(
        "Não desligue o computador.",
        margem,
        barra.y + px(44),
        2,
        tema::atual().texto_suave,
    );
    janela.mostrar_tudo();
}

/// Uma linha de escolha: a marcada tem a borda vermelha.
fn opcao(s: &mut Superficie, r: Retangulo, texto: &str, marcada: bool) {
    s.arredondado(
        r,
        px(10),
        if marcada {
            tema::atual().destaque
        } else {
            tema::atual().borda
        },
        false,
    );
    s.arredondado(r.dentro(px(2)), px(8), tema::atual().elevada, false);
    let bolinha = Retangulo::novo(r.x + px(14), r.y + r.altura / 2 - px(7), px(14), px(14));
    s.arredondado(bolinha, px(7), tema::atual().texto_suave, false);
    if marcada {
        s.arredondado(bolinha.dentro(px(3)), px(4), tema::atual().destaque, false);
    }
    s.texto(
        texto,
        r.x + px(40),
        r.y + r.altura / 2 - px(8),
        2,
        tema::atual().texto,
    );
}

/// Quebra o texto em linhas que cabem em `largura`.
fn quebrar(texto: &str, largura: i32, escala: i32) -> Vec<String> {
    let mut linhas = Vec::new();
    let mut atual = String::new();
    for palavra in texto.split(' ') {
        let tentativa = if atual.is_empty() {
            String::from(palavra)
        } else {
            format!("{atual} {palavra}")
        };
        if largura_texto(&tentativa, escala) > largura && !atual.is_empty() {
            linhas.push(core::mem::take(&mut atual));
            atual = String::from(palavra);
        } else {
            atual = tentativa;
        }
    }
    if !atual.is_empty() {
        linhas.push(atual);
    }
    linhas
}

/// O usuário sugerido a partir do nome: a primeira palavra, em minúsculas,
/// sem acentos e só com letras e números.
fn sugerir_usuario(nome: &str) -> String {
    let primeira = nome.split_whitespace().next().unwrap_or("");
    let mut usuario = String::new();
    for c in primeira.chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'Á' | 'À' | 'Â' | 'Ã' => 'a',
            'é' | 'ê' | 'É' | 'Ê' => 'e',
            'í' | 'Í' => 'i',
            'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'o',
            'ú' | 'Ú' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        };
        if c.is_ascii_lowercase() || (c.is_ascii_digit() && !usuario.is_empty()) {
            usuario.push(c);
        }
    }
    usuario
}
