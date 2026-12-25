//! `editar`: editor de texto de tela cheia, no estilo do nano.
//!
//! `editar <arquivo>` abre o arquivo (ou começa um novo). As setas, Home,
//! End, Backspace e Delete andam e apagam; Ctrl+S salva, Ctrl+F procura e
//! Ctrl+Q sai (perguntando se quer salvar). A barra de baixo mostra os
//! atalhos o tempo todo.
//!
//! O console fica no modo cru enquanto o editor roda: cada tecla chega na
//! hora, e o editor desenha a tela com as sequências de controle do
//! terminal (as mesmas na tela do aparelho e na serial).

#![no_std]
#![no_main]

extern crate alloc;

mod teclas;
mod tela;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::arquivos::{self, Arquivo};
use libupaon::{argumentos, eimprimirln};

use teclas::{Leitor, Tecla};
use tela::Tela;

libupaon::programa!(principal);

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    let [caminho] = args.as_slice() else {
        eimprimirln!("Uso: editar <arquivo>");
        return 1;
    };
    let linhas = match arquivos::ler_arquivo(caminho) {
        Ok(bytes) => separar_linhas(&String::from_utf8_lossy(&bytes)),
        Err(libupaon::Erro::NaoEncontrado) => alloc::vec![Vec::new()],
        Err(e) => {
            eimprimirln!("editar: {caminho}: {e}");
            return 1;
        }
    };
    let mut editor = Editor {
        caminho: String::from(*caminho),
        linhas,
        linha: 0,
        coluna: 0,
        topo: 0,
        esquerda: 0,
        modificado: false,
        mensagem: String::from("Ctrl+S salva, Ctrl+F procura, Ctrl+Q sai."),
        tela: Tela::nova(),
        teclas: Leitor::novo(),
    };
    arquivos::modo_cru(true);
    editor.rodar();
    arquivos::modo_cru(false);
    editor.tela.sair();
    0
}

/// Separa o texto em linhas (sem o `\n`). Um `\n` no fim não cria uma
/// linha vazia a mais.
fn separar_linhas(texto: &str) -> Vec<Vec<char>> {
    let mut linhas: Vec<Vec<char>> = texto
        .split('\n')
        .map(|l| l.trim_end_matches('\r').chars().collect())
        .collect();
    if linhas.len() > 1 && linhas.last().is_some_and(|l| l.is_empty()) {
        linhas.pop();
    }
    linhas
}

struct Editor {
    caminho: String,
    linhas: Vec<Vec<char>>,
    /// Posição do cursor no texto.
    linha: usize,
    coluna: usize,
    /// Primeira linha e primeira coluna do texto que aparecem na tela.
    topo: usize,
    esquerda: usize,
    modificado: bool,
    mensagem: String,
    tela: Tela,
    teclas: Leitor,
}

impl Editor {
    fn rodar(&mut self) {
        loop {
            self.desenhar();
            let Some(tecla) = self.teclas.proxima() else {
                return; // fim da entrada
            };
            match tecla {
                Tecla::Ctrl(b'q') => {
                    if !self.modificado {
                        return;
                    }
                    self.mensagem =
                        String::from("Salvar antes de sair? s = sim, n = não, Esc = voltar");
                    self.desenhar();
                    match self.teclas.proxima() {
                        None => return,
                        Some(Tecla::Letra('s' | 'S')) => {
                            if self.salvar() {
                                return;
                            }
                        }
                        Some(Tecla::Letra('n' | 'N')) => return,
                        Some(_) => self.mensagem = String::from("Voltei ao texto."),
                    }
                }
                Tecla::Ctrl(b's') => {
                    self.salvar();
                }
                Tecla::Ctrl(b'f') => self.procurar(),
                Tecla::Ctrl(_) | Tecla::Esc | Tecla::Nada => {}
                Tecla::Letra(c) => {
                    self.linhas[self.linha].insert(self.coluna, c);
                    self.coluna += 1;
                    self.modificado = true;
                }
                Tecla::Enter => {
                    let resto = self.linhas[self.linha].split_off(self.coluna);
                    self.linhas.insert(self.linha + 1, resto);
                    self.linha += 1;
                    self.coluna = 0;
                    self.modificado = true;
                }
                Tecla::Apagar => {
                    if self.coluna > 0 {
                        self.coluna -= 1;
                        self.linhas[self.linha].remove(self.coluna);
                        self.modificado = true;
                    } else if self.linha > 0 {
                        let atual = self.linhas.remove(self.linha);
                        self.linha -= 1;
                        self.coluna = self.linhas[self.linha].len();
                        self.linhas[self.linha].extend(atual);
                        self.modificado = true;
                    }
                }
                Tecla::Delete => {
                    if self.coluna < self.linhas[self.linha].len() {
                        self.linhas[self.linha].remove(self.coluna);
                        self.modificado = true;
                    } else if self.linha + 1 < self.linhas.len() {
                        let proxima = self.linhas.remove(self.linha + 1);
                        self.linhas[self.linha].extend(proxima);
                        self.modificado = true;
                    }
                }
                Tecla::Cima => {
                    self.linha = self.linha.saturating_sub(1);
                    self.coluna = self.coluna.min(self.linhas[self.linha].len());
                }
                Tecla::Baixo => {
                    if self.linha + 1 < self.linhas.len() {
                        self.linha += 1;
                    }
                    self.coluna = self.coluna.min(self.linhas[self.linha].len());
                }
                Tecla::Esquerda => {
                    if self.coluna > 0 {
                        self.coluna -= 1;
                    } else if self.linha > 0 {
                        self.linha -= 1;
                        self.coluna = self.linhas[self.linha].len();
                    }
                }
                Tecla::Direita => {
                    if self.coluna < self.linhas[self.linha].len() {
                        self.coluna += 1;
                    } else if self.linha + 1 < self.linhas.len() {
                        self.linha += 1;
                        self.coluna = 0;
                    }
                }
                Tecla::Inicio => self.coluna = 0,
                Tecla::Fim => self.coluna = self.linhas[self.linha].len(),
            }
        }
    }

    /// Grava o arquivo. Diz se deu certo.
    fn salvar(&mut self) -> bool {
        let mut texto = String::new();
        for linha in &self.linhas {
            texto.extend(linha.iter());
            texto.push('\n');
        }
        match Arquivo::criar(&self.caminho).and_then(|a| a.escrever(texto.as_bytes())) {
            Ok(()) => {
                self.modificado = false;
                self.mensagem = format!("Salvo: {} linha(s).", self.linhas.len());
                true
            }
            Err(e) => {
                self.mensagem = format!("Não salvei: {e}");
                false
            }
        }
    }

    fn procurar(&mut self) {
        let Some(texto) = self.perguntar("Procurar:") else {
            self.mensagem = String::new();
            return;
        };
        let alvo: Vec<char> = texto.chars().collect();
        if alvo.is_empty() {
            return;
        }
        // Do cursor para a frente, voltando ao início no fim do arquivo.
        let total = self.linhas.len();
        for passo in 0..=total {
            let l = (self.linha + passo) % total;
            let inicio = if passo == 0 { self.coluna + 1 } else { 0 };
            let linha = &self.linhas[l];
            if let Some(c) = (inicio..=linha.len().saturating_sub(alvo.len()))
                .find(|&c| linha.len() >= alvo.len() && linha[c..c + alvo.len()] == alvo[..])
            {
                self.linha = l;
                self.coluna = c;
                self.mensagem = String::new();
                return;
            }
        }
        self.mensagem = format!("Não achei \"{texto}\".");
    }

    /// Pergunta algo na linha de mensagens. `None` se a pessoa apertou Esc.
    fn perguntar(&mut self, pergunta: &str) -> Option<String> {
        let mut resposta = String::new();
        loop {
            self.mensagem = format!("{pergunta} {resposta}");
            self.desenhar();
            match self.teclas.proxima()? {
                Tecla::Enter => return Some(resposta),
                Tecla::Esc | Tecla::Ctrl(b'q') => return None,
                Tecla::Apagar => {
                    resposta.pop();
                }
                Tecla::Letra(c) => resposta.push(c),
                _ => {}
            }
        }
    }

    fn desenhar(&mut self) {
        let (largura, altura) = self.tela.tamanho();
        let area = altura.saturating_sub(3).max(1);
        // Rola para o cursor aparecer.
        if self.linha < self.topo {
            self.topo = self.linha;
        } else if self.linha >= self.topo + area {
            self.topo = self.linha + 1 - area;
        }
        if self.coluna < self.esquerda {
            self.esquerda = self.coluna;
        } else if self.coluna >= self.esquerda + largura {
            self.esquerda = self.coluna + 1 - largura;
        }
        let mut quadro: Vec<tela::Linha> = Vec::with_capacity(altura);
        let titulo = format!(
            " editar  {}{}",
            self.caminho,
            if self.modificado {
                "  (modificado)"
            } else {
                ""
            }
        );
        quadro.push(tela::Linha::invertida(&titulo, largura));
        for i in 0..area {
            let l = self.topo + i;
            let texto: String = match self.linhas.get(l) {
                Some(linha) => linha
                    .iter()
                    .skip(self.esquerda)
                    .take(largura)
                    .map(|&c| if c == '\t' { ' ' } else { c })
                    .collect(),
                None => String::from("~"),
            };
            let cursor = (l == self.linha).then(|| self.coluna - self.esquerda);
            quadro.push(tela::Linha::texto(&texto, cursor));
        }
        quadro.push(tela::Linha::texto(&self.mensagem, None));
        quadro.push(tela::Linha::invertida(
            "^S Salvar  ^F Procurar  ^Q Sair",
            largura,
        ));
        let cursor = (1 + self.linha - self.topo, self.coluna - self.esquerda);
        self.tela.mostrar(quadro, cursor);
    }
}
