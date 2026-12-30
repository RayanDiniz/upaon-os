//! `terminal`: o shell `mare` numa janela da área de trabalho (Etapa 12).
//!
//! O app roda o `mare` com a entrada e a saída em canais e mostra o que ele
//! escreve numa grade de letras, com as cores das sequências de terminal.
//! A linha que se digita fica no próprio terminal (com Backspace e as setas
//! para cima e para baixo, que voltam às linhas anteriores) e vai para o
//! shell no Enter. Ctrl+D numa linha vazia fecha a entrada do shell. Quando
//! o shell termina (`exit`), a janela fecha.
//!
//! Aberto pelo `vitral` com a raiz, o terminal volta para a conta de quem
//! abriu a sessão antes de rodar o shell.
//!
//! Um app só lê um canal por vez, e o terminal precisa ouvir o `vitral` e o
//! shell. Então ele roda dois ajudantes, ele mesmo com outro argumento, que
//! escrevem num canal só: `terminal --repassar` copia as mensagens do
//! `vitral`, e `terminal --texto` embrulha a saída do shell em mensagens
//! `Texto`. As linhas que o shell escreve saem também nos erros, como
//! `terminal| texto`, para quem acompanha pela serial.

#![no_std]
#![no_main]

extern crate alloc;

mod grade;

use alloc::string::String;
use alloc::vec::Vec;

use libtela::protocolo::{TEXTO_FIM, TEXTO_MAXIMO};
use libtela::tema::px;
use libtela::{Evento, Janela, Mensagem, Retangulo, Tecla, modificador, tema};
use libupaon::abi::descritor;
use libupaon::arquivos::{self, Arquivo, criar_canal};
use libupaon::eimprimirln;
use libupaon::processo::{self, HERDAR};

use grade::Grade;

libupaon::programa!(principal);

const EU: &str = "/sistema/atual/bin/terminal";
const SHELL: &str = "/sistema/atual/bin/mare";
const LARGURA_LETRA: i32 = 8;
const ALTURA_LETRA: i32 = 12;
const MARGEM: i32 = 6;
const MAXIMO_HISTORICO: usize = 100;

/// O fundo do terminal: um pouco mais fundo que a superfície das janelas.
fn fundo() -> u32 {
    if tema::atual().escuro {
        0x111317
    } else {
        0xfcfcfd
    }
}

fn principal() -> i32 {
    let args: Vec<&str> = libupaon::argumentos().skip(1).collect();
    match args.as_slice() {
        ["--repassar"] => return repassar(),
        ["--texto"] => return embrulhar(),
        _ => {}
    }
    let mut janela = match Janela::abrir() {
        Ok(j) => j,
        Err(e) => {
            eimprimirln!("terminal: {e}");
            return 1;
        }
    };
    let mut t = match Terminal::abrir(&janela) {
        Ok(t) => t,
        Err(e) => {
            eimprimirln!("terminal: {e}");
            return 1;
        }
    };
    t.desenhar(&mut janela, true);
    janela.pronto();
    eimprimirln!("terminal: pronto");
    while let Some(evento) = janela.proximo_evento() {
        match evento {
            Evento::Fechar => break,
            Evento::Texto(bytes) if bytes.is_empty() => {
                eimprimirln!("terminal: o shell terminou");
                break;
            }
            Evento::Texto(bytes) => t.receber(&bytes),
            Evento::Tecla {
                tecla,
                apertada: true,
                modificadores,
            } => t.tecla(tecla, modificadores),
            Evento::Tema => {
                eimprimirln!(
                    "terminal: tema {}, escala {}%",
                    tema::nome(tema::atual().escuro),
                    tema::escala()
                );
                // A escala muda o tamanho das letras, e com ele a grade.
                let (colunas, linhas) = tamanho_da_grade(janela.largura(), janela.altura());
                t.grade.redimensionar(colunas, linhas);
                t.desenhar(&mut janela, true);
                continue;
            }
            Evento::Redimensionar { largura, altura } => {
                let (colunas, linhas) = tamanho_da_grade(largura, altura);
                t.grade.redimensionar(colunas, linhas);
                t.desenhar(&mut janela, true);
                continue;
            }
            _ => continue,
        }
        t.desenhar(&mut janela, false);
    }
    t.terminar();
    0
}

/// `terminal --repassar`: copia da entrada para a saída as mensagens do
/// `vitral` (cada escrita de até 512 bytes chega inteira no canal).
fn repassar() -> i32 {
    let mut espaco = [0u8; 512];
    loop {
        match libupaon::ler(descritor::ENTRADA, &mut espaco) {
            Ok(0) | Err(_) => return 0,
            Ok(n) => {
                if libupaon::escrever_tudo(descritor::SAIDA, &espaco[..n]).is_err() {
                    return 0;
                }
            }
        }
    }
}

/// `terminal --texto`: o que chega na entrada vira mensagens `Texto` na
/// saída; no fim, uma mensagem que avisa o fim.
fn embrulhar() -> i32 {
    let mut espaco = [0u8; TEXTO_MAXIMO];
    loop {
        let n = libupaon::ler(descritor::ENTRADA, &mut espaco).unwrap_or(0);
        let mensagem = if n == 0 {
            Mensagem::Texto {
                tamanho: TEXTO_FIM,
                bytes: [0; TEXTO_MAXIMO],
            }
        } else {
            let mut bytes = [0u8; TEXTO_MAXIMO];
            bytes[..n].copy_from_slice(&espaco[..n]);
            Mensagem::Texto {
                tamanho: n as u8,
                bytes,
            }
        };
        if mensagem.enviar(descritor::SAIDA).is_err() || n == 0 {
            return 0;
        }
    }
}

fn tamanho_da_grade(largura: i32, altura: i32) -> (usize, usize) {
    (
        ((largura - 2 * px(MARGEM)) / px(LARGURA_LETRA)).max(1) as usize,
        ((altura - 2 * px(MARGEM)) / px(ALTURA_LETRA)).max(1) as usize,
    )
}

struct Terminal {
    grade: Grade,
    /// A linha que se digita (ainda não foi para o shell).
    linha: String,
    historico: Vec<String>,
    /// Onde está a volta pelo histórico (setas).
    no_historico: Option<usize>,
    /// O que o shell escreveu desde o último fim de linha.
    linha_saida: String,
    /// A entrada do shell (fechada com Ctrl+D).
    shell: Option<Arquivo>,
    pids: Vec<u32>,
    /// Onde o cursor foi desenhado, para apagar.
    cursor: (usize, usize),
}

impl Terminal {
    fn abrir(janela: &Janela) -> Result<Terminal, String> {
        let erro = |o_que: &str, e: libupaon::Erro| alloc::format!("{o_que}: {e}");
        // A conta de quem abriu a sessão, não a raiz do vitral.
        let eu = libupaon::usuario::quem_sou();
        if eu.uid != 0 && eu.uid_efetivo == 0 {
            let grupos = &eu.grupos[..(eu.quantos_grupos as usize).min(eu.grupos.len())];
            libupaon::usuario::trocar(eu.uid, eu.gid, grupos)
                .map_err(|e| erro("não consegui voltar para a sua conta", e))?;
        }
        let (juntos, escrita_juntos) = criar_canal().map_err(|e| erro("canal", e))?;
        let repassar = processo::criar(
            EU,
            &["terminal", "--repassar"],
            [HERDAR, escrita_juntos.descritor() as i64, HERDAR],
        )
        .map_err(|e| erro("ajudante", e))?;
        let (entrada_shell, shell) = criar_canal().map_err(|e| erro("canal", e))?;
        let (saida_shell, escrita_shell) = criar_canal().map_err(|e| erro("canal", e))?;
        let mare = processo::criar(
            SHELL,
            &["mare"],
            [
                entrada_shell.descritor() as i64,
                escrita_shell.descritor() as i64,
                escrita_shell.descritor() as i64,
            ],
        )
        .map_err(|e| erro("não consegui abrir o shell", e))?;
        let texto = processo::criar(
            EU,
            &["terminal", "--texto"],
            [
                saida_shell.descritor() as i64,
                escrita_juntos.descritor() as i64,
                HERDAR,
            ],
        )
        .map_err(|e| erro("ajudante", e))?;
        drop((entrada_shell, saida_shell, escrita_shell, escrita_juntos));
        // Daqui em diante, a entrada do app é o canal dos dois ajudantes.
        arquivos::duplicar(juntos.descritor(), descritor::ENTRADA).map_err(|e| erro("canal", e))?;
        drop(juntos);
        let (colunas, linhas) = tamanho_da_grade(janela.largura(), janela.altura());
        Ok(Terminal {
            grade: Grade::nova(colunas, linhas),
            linha: String::new(),
            historico: Vec::new(),
            no_historico: None,
            linha_saida: String::new(),
            shell: Some(shell),
            pids: alloc::vec![mare, repassar, texto],
            cursor: (0, 0),
        })
    }

    fn receber(&mut self, bytes: &[u8]) {
        for linha in self.grade.receber(bytes, &mut self.linha_saida) {
            eimprimirln!("terminal| {linha}");
        }
    }

    /// Troca a linha que se digita por outra (o histórico).
    fn trocar_linha(&mut self, nova: String) {
        for _ in 0..self.linha.chars().count() {
            self.grade.apagar_letra();
        }
        for c in nova.chars() {
            self.grade.escrever_letra(c);
        }
        self.linha = nova;
    }

    fn tecla(&mut self, tecla: Tecla, modificadores: u8) {
        let ctrl = modificadores & modificador::CTRL != 0;
        match tecla {
            Tecla::Caractere('d' | 'D') if ctrl => {
                if self.linha.is_empty() {
                    // Fecha a entrada do shell: o mare termina.
                    self.shell = None;
                }
            }
            Tecla::Caractere(_) if ctrl => {}
            Tecla::Caractere(c) => {
                self.linha.push(c);
                if self.grade.eco {
                    self.grade.escrever_letra(c);
                }
            }
            Tecla::Apagar => {
                if self.linha.pop().is_some() && self.grade.eco {
                    self.grade.apagar_letra();
                }
            }
            Tecla::Ok => {
                self.grade.nova_linha();
                let mut linha = core::mem::take(&mut self.linha);
                // A linha da tela (o prompt e o que se digitou) termina aqui.
                // Uma senha não aparece nem vai para o histórico.
                let eco = self.grade.eco;
                if eco {
                    eimprimirln!("terminal| {}{linha}", self.linha_saida);
                } else {
                    eimprimirln!("terminal| {}", self.linha_saida);
                }
                self.linha_saida.clear();
                if eco && !linha.trim().is_empty() && self.historico.last() != Some(&linha) {
                    self.historico.push(linha.clone());
                    if self.historico.len() > MAXIMO_HISTORICO {
                        self.historico.remove(0);
                    }
                }
                self.no_historico = None;
                linha.push('\n');
                if let Some(shell) = &self.shell {
                    let _ = shell.escrever(linha.as_bytes());
                }
            }
            Tecla::Cima if self.grade.eco && !self.historico.is_empty() => {
                let i = match self.no_historico {
                    Some(i) => i.saturating_sub(1),
                    None => self.historico.len() - 1,
                };
                self.no_historico = Some(i);
                self.trocar_linha(self.historico[i].clone());
            }
            Tecla::Baixo if self.grade.eco => {
                if let Some(i) = self.no_historico {
                    if i + 1 < self.historico.len() {
                        self.no_historico = Some(i + 1);
                        self.trocar_linha(self.historico[i + 1].clone());
                    } else {
                        self.no_historico = None;
                        self.trocar_linha(String::new());
                    }
                }
            }
            Tecla::Tab if self.grade.eco => {
                for _ in 0..4 {
                    self.linha.push(' ');
                    self.grade.escrever_letra(' ');
                }
            }
            _ => {}
        }
    }

    /// Desenha as linhas que mudaram (todas, com `tudo`) e o cursor.
    fn desenhar(&mut self, janela: &mut Janela, tudo: bool) {
        let (largura, altura) = (janela.largura(), janela.altura());
        if tudo {
            janela
                .superficie()
                .preencher(Retangulo::novo(0, 0, largura, altura), fundo());
            self.grade.sujar_tudo();
        }
        // A linha do cursor antigo e a do novo também se redesenham.
        let (_, cy_antigo) = self.cursor;
        if let Some(s) = self.grade.sujas.get_mut(cy_antigo) {
            *s = true;
        }
        let cy = self.grade.cy.min(self.grade.linhas - 1);
        self.grade.sujas[cy] = true;
        let mut mudou: Option<(i32, i32)> = None;
        for y in 0..self.grade.linhas {
            if !self.grade.sujas[y] {
                continue;
            }
            self.grade.sujas[y] = false;
            let topo = px(MARGEM) + y as i32 * px(ALTURA_LETRA);
            let sup = janela.superficie();
            sup.preencher(Retangulo::novo(0, topo, largura, px(ALTURA_LETRA)), fundo());
            for x in 0..self.grade.colunas {
                let celula = self.grade.celula(x, y);
                let esquerda = px(MARGEM) + x as i32 * px(LARGURA_LETRA);
                if y == cy && x == self.grade.cx {
                    sup.preencher(
                        Retangulo::novo(
                            esquerda,
                            topo + px(ALTURA_LETRA) - px(3),
                            px(LARGURA_LETRA),
                            px(2),
                        ),
                        tema::atual().destaque,
                    );
                }
                if celula.letra != ' ' {
                    let mut letra = [0u8; 4];
                    sup.texto_mono(
                        celula.letra.encode_utf8(&mut letra),
                        esquerda,
                        topo + px(2),
                        1,
                        grade::tom(celula.cor),
                    );
                }
            }
            mudou = Some(match mudou {
                None => (topo, topo + px(ALTURA_LETRA)),
                Some((a, b)) => (a.min(topo), b.max(topo + px(ALTURA_LETRA))),
            });
        }
        self.cursor = (self.grade.cx, cy);
        if let Some((de, ate)) = mudou {
            janela.mostrar(Retangulo::novo(0, de, largura, ate - de));
        }
    }

    fn terminar(&mut self) {
        self.shell = None;
        for &pid in &self.pids {
            let _ = processo::matar(pid);
            let _ = processo::esperar(pid, false);
        }
    }
}
