//! A tela de entrada da área de trabalho (Etapa 12): usuário, senha e os
//! botões Entrar e Desligar, pelo teclado, pelo mouse ou pelo toque.
//!
//! A senha é conferida como no `login`: em `/config/senhas`, que só a
//! raiz lê. Cada senha errada faz esperar o dobro da anterior (1, 2, 4...
//! até 30 segundos), e as entradas e as falhas vão para
//! `/estado/diario/login.log`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libcontas::{Contas, senhas};
use libtela::desenho::largura_texto;
use libtela::tema::px;
use libtela::{Retangulo, Superficie, Tecla};
use libupaon::abi::modo;
use libupaon::arquivos::{self, Arquivo};

const ARQUIVO_DIARIO: &str = "/estado/diario/login.log";
const MAIOR_ESPERA_MS: u64 = 30_000;
const MAIOR_TEXTO: usize = 64;
/// A conta de teste das imagens de desenvolvimento.
const CONTA_DE_TESTE: (&str, &str) = ("upaon", "upaon");

const LARGURA_PAINEL: i32 = 400;
const ALTURA_PAINEL: i32 = 330;
const ALTURA_CAMPO: i32 = 40;

/// Quem entrou: os apps rodam com esta conta.
#[derive(Clone)]
pub struct Sessao {
    pub nome: String,
    pub uid: u32,
    pub gid: u32,
    pub grupos: Vec<u32>,
    pub pasta: String,
}

/// O que a tela de entrada pede ao `vitral`.
pub enum Pedido {
    Nada,
    /// Desenhar o painel de novo.
    Redesenhar,
    Entrou(Sessao),
    Desligar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Campo {
    Usuario,
    Senha,
}

pub struct TelaDeEntrada {
    usuario: String,
    senha: String,
    campo: Campo,
    aviso: Option<&'static str>,
    falhas: u32,
    /// Até quando as tentativas esperam (depois de uma senha errada).
    espera_ate: u64,
    conta_de_teste: bool,
}

impl TelaDeEntrada {
    pub fn nova() -> Self {
        TelaDeEntrada {
            usuario: String::new(),
            senha: String::new(),
            campo: Campo::Usuario,
            aviso: None,
            falhas: 0,
            espera_ate: 0,
            conta_de_teste: senha_de_teste_ainda_vale(),
        }
    }

    /// O painel, no meio da tela.
    pub fn painel(largura: i32, altura: i32) -> Retangulo {
        Retangulo::novo(
            (largura - px(LARGURA_PAINEL)) / 2,
            (altura - px(ALTURA_PAINEL)) / 2 + px(40),
            px(LARGURA_PAINEL),
            px(ALTURA_PAINEL),
        )
    }

    fn campo_usuario(p: Retangulo) -> Retangulo {
        Retangulo::novo(
            p.x + px(24),
            p.y + px(74),
            p.largura - px(48),
            px(ALTURA_CAMPO),
        )
    }

    fn campo_senha(p: Retangulo) -> Retangulo {
        Retangulo::novo(
            p.x + px(24),
            p.y + px(152),
            p.largura - px(48),
            px(ALTURA_CAMPO),
        )
    }

    fn botao_entrar(p: Retangulo) -> Retangulo {
        Retangulo::novo(p.x + px(24), p.y + px(222), p.largura - px(48), px(44))
    }

    /// No canto de baixo à direita da tela.
    pub fn botao_desligar(largura: i32, altura: i32) -> Retangulo {
        Retangulo::novo(largura - px(140), altura - px(56), px(124), px(40))
    }

    /// Onde fica cada coisa (para quem acompanha pela serial e para os
    /// testes).
    pub fn lugares(largura: i32, altura: i32) -> String {
        let p = Self::painel(largura, altura);
        let centro = |r: Retangulo| {
            let (x, y) = r.centro();
            format!("{x},{y}")
        };
        format!(
            "usuario={} senha={} entrar={} desligar={}",
            centro(Self::campo_usuario(p)),
            centro(Self::campo_senha(p)),
            centro(Self::botao_entrar(p)),
            centro(Self::botao_desligar(largura, altura)),
        )
    }

    pub fn desenhar(
        &self,
        vista: &mut Superficie,
        largura: i32,
        altura: i32,
        ox: i32,
        oy: i32,
        nativa: impl Fn(u32) -> u32,
    ) {
        let desloca = |q: Retangulo| Retangulo::novo(q.x + ox, q.y + oy, q.largura, q.altura);
        let p = Self::painel(largura, altura);
        let t = libtela::tema::atual();
        vista.arredondado(desloca(p), px(14), nativa(t.borda), false);
        vista.arredondado(desloca(p.dentro(1)), px(13), nativa(t.elevada), false);
        let branco = nativa(t.texto);
        let cinza = nativa(t.texto_suave);
        vista.texto("Entrar", p.x + px(24) + ox, p.y + px(22) + oy, 3, branco);
        let ponto = Retangulo::novo(
            p.x + px(24) + largura_texto("Entrar", 3) + px(4),
            p.y + px(22) + px(18),
            px(6),
            px(6),
        );
        vista.preencher(desloca(ponto), nativa(t.marca));

        let campos = [
            (
                "Usuário",
                Self::campo_usuario(p),
                Campo::Usuario,
                self.usuario.clone(),
            ),
            (
                "Senha",
                Self::campo_senha(p),
                Campo::Senha,
                "*".repeat(self.senha.chars().count()),
            ),
        ];
        for (rotulo, q, campo, texto) in campos {
            vista.texto(rotulo, q.x + ox, q.y - px(22) + oy, 2, cinza);
            let foco = self.campo == campo;
            let borda = if foco { t.destaque } else { t.borda };
            vista.arredondado(desloca(q), px(8), nativa(borda), false);
            vista.arredondado(desloca(q.dentro(px(2))), px(6), nativa(t.campo), false);
            let mostrar = cortar_inicio(&texto, q.largura - px(28));
            vista.texto(&mostrar, q.x + px(12) + ox, q.y + px(12) + oy, 2, branco);
            if foco {
                let x = q.x + px(12) + largura_texto(&mostrar, 2) + px(2);
                let cursor = Retangulo::novo(x, q.y + px(10), px(2), px(20));
                vista.preencher(desloca(cursor), nativa(t.destaque));
            }
        }
        let entrar = Self::botao_entrar(p);
        let esperando = libupaon::tempo() < self.espera_ate;
        let (fundo, letra) = if esperando {
            (t.controle, t.texto_suave)
        } else {
            (t.destaque, t.sobre_destaque)
        };
        vista.arredondado(desloca(entrar), px(8), nativa(fundo), false);
        vista.texto_centrado("Entrar", desloca(entrar), 2, nativa(letra));
        if let Some(aviso) = self.aviso {
            let x = p.x + (p.largura - largura_texto(aviso, 2)) / 2;
            vista.texto(
                aviso,
                x + ox,
                p.y + p.altura - px(42) + oy,
                2,
                nativa(t.perigo),
            );
        }
        if self.conta_de_teste {
            let dica = "Conta de teste: usuário upaon, senha upaon";
            let x = (largura - largura_texto(dica, 2)) / 2;
            vista.texto(dica, x + ox, p.y + p.altura + px(20) + oy, 2, cinza);
        }
        let desligar = Self::botao_desligar(largura, altura);
        vista.arredondado(desloca(desligar), px(8), nativa(t.controle), false);
        vista.texto_centrado("Desligar", desloca(desligar), 2, branco);
    }

    /// A área que muda quando o painel muda (o painel, a dica e o botão
    /// Desligar).
    pub fn area(largura: i32, altura: i32) -> Retangulo {
        let p = Self::painel(largura, altura);
        Retangulo::novo(0, p.y, largura, altura - p.y)
    }

    pub fn tecla(&mut self, tecla: Tecla) -> Pedido {
        match tecla {
            Tecla::Caractere(c) if !c.is_control() => {
                let texto = match self.campo {
                    Campo::Usuario => &mut self.usuario,
                    Campo::Senha => &mut self.senha,
                };
                if texto.len() < MAIOR_TEXTO {
                    texto.push(c);
                }
            }
            Tecla::Apagar => {
                match self.campo {
                    Campo::Usuario => self.usuario.pop(),
                    Campo::Senha => self.senha.pop(),
                };
            }
            Tecla::Tab | Tecla::Cima | Tecla::Baixo => {
                self.campo = match self.campo {
                    Campo::Usuario => Campo::Senha,
                    Campo::Senha => Campo::Usuario,
                };
            }
            Tecla::Ok => {
                if self.campo == Campo::Usuario {
                    self.campo = Campo::Senha;
                } else {
                    return self.tentar();
                }
            }
            _ => return Pedido::Nada,
        }
        Pedido::Redesenhar
    }

    pub fn toque(&mut self, x: i32, y: i32, largura: i32, altura: i32) -> Pedido {
        let p = Self::painel(largura, altura);
        if Self::campo_usuario(p).contem(x, y) {
            self.campo = Campo::Usuario;
            Pedido::Redesenhar
        } else if Self::campo_senha(p).contem(x, y) {
            self.campo = Campo::Senha;
            Pedido::Redesenhar
        } else if Self::botao_entrar(p).contem(x, y) {
            self.tentar()
        } else if Self::botao_desligar(largura, altura).contem(x, y) {
            Pedido::Desligar
        } else {
            Pedido::Nada
        }
    }

    /// A cada segundo: o botão Entrar volta a valer quando a espera acaba.
    pub fn tique(&mut self) -> Pedido {
        if self.espera_ate != 0 && libupaon::tempo() >= self.espera_ate {
            self.espera_ate = 0;
            return Pedido::Redesenhar;
        }
        Pedido::Nada
    }

    fn tentar(&mut self) -> Pedido {
        if libupaon::tempo() < self.espera_ate {
            return Pedido::Nada;
        }
        let nome = String::from(self.usuario.trim());
        if nome.is_empty() {
            self.campo = Campo::Usuario;
            return Pedido::Redesenhar;
        }
        let senha = core::mem::take(&mut self.senha);
        match conferir(&nome, &senha) {
            Ok(sessao) => {
                anotar(&format!("{nome} entrou (área de trabalho)"));
                self.usuario.clear();
                self.aviso = None;
                self.falhas = 0;
                self.campo = Campo::Usuario;
                Pedido::Entrou(sessao)
            }
            Err(motivo) => {
                anotar(&format!("{nome} não entrou (área de trabalho): {motivo}"));
                libupaon::eimprimirln!("vitral: usuário ou senha errados");
                self.falhas += 1;
                let espera = (1000u64 << (self.falhas - 1).min(5)).min(MAIOR_ESPERA_MS);
                self.espera_ate = libupaon::tempo() + espera;
                self.aviso = Some("Usuário ou senha errados.");
                self.campo = Campo::Senha;
                Pedido::Redesenhar
            }
        }
    }
}

/// O fim do texto que cabe em `largura` pontos (o cursor fica à vista).
fn cortar_inicio(texto: &str, largura: i32) -> String {
    let letras: Vec<char> = texto.chars().collect();
    let mut inicio = 0;
    while inicio < letras.len() {
        let resto: String = letras[inicio..].iter().collect();
        if largura_texto(&resto, 2) <= largura {
            return resto;
        }
        inicio += 1;
    }
    String::new()
}

/// A sessão da conta de teste, sem a senha: só no modo de teste da imagem
/// de instalação (Etapa 12d), quem chama confere.
pub fn sessao_de_teste() -> Option<Sessao> {
    let contas = Contas::ler().ok()?;
    let conta = contas.conta(CONTA_DE_TESTE.0)?;
    let (gid, grupos) = contas.gids(conta);
    if arquivos::info(&conta.pasta).is_err() && arquivos::criar_pasta(&conta.pasta).is_ok() {
        let _ = arquivos::mudar_dono(&conta.pasta, Some(conta.uid), Some(gid));
        let _ = arquivos::mudar_permissoes(&conta.pasta, 0o700);
    }
    Some(Sessao {
        nome: conta.nome.clone(),
        uid: conta.uid,
        gid,
        grupos,
        pasta: conta.pasta.clone(),
    })
}

fn senha_de_teste_ainda_vale() -> bool {
    matches!(
        senhas::da_conta(CONTA_DE_TESTE.0),
        Ok(Some(hash)) if senhas::conferir(CONTA_DE_TESTE.1, &hash)
    )
}

/// Confere o usuário e a senha e prepara a sessão (cria a pasta pessoal na
/// primeira entrada). O motivo da falha só vai para o diário.
fn conferir(nome: &str, senha: &str) -> Result<Sessao, &'static str> {
    let contas = Contas::ler().map_err(|_| "sem /config/contas.toml")?;
    let hash = senhas::da_conta(nome)
        .map_err(|_| "não consegui ler /config/senhas")?
        .ok_or("conta sem senha")?;
    // Confere a senha mesmo sem conta, para a demora não contar qual faltou.
    let confere = senhas::conferir(senha, &hash);
    let conta = contas.conta(nome).ok_or("a conta não existe")?;
    if !confere {
        return Err("senha errada");
    }
    let (gid, grupos) = contas.gids(conta);
    if arquivos::info(&conta.pasta).is_err() && arquivos::criar_pasta(&conta.pasta).is_ok() {
        let _ = arquivos::mudar_dono(&conta.pasta, Some(conta.uid), Some(gid));
        let _ = arquivos::mudar_permissoes(&conta.pasta, 0o700);
    }
    Ok(Sessao {
        nome: conta.nome.clone(),
        uid: conta.uid,
        gid,
        grupos,
        pasta: conta.pasta.clone(),
    })
}

fn anotar(texto: &str) {
    let ms = libupaon::tempo();
    let linha: String = format!("[{:>5}.{:03}] {texto}\n", ms / 1000, ms % 1000);
    if let Ok(arquivo) = Arquivo::abrir(
        ARQUIVO_DIARIO,
        modo::ESCREVER | modo::CRIAR | modo::ACRESCENTAR,
    ) {
        let _ = arquivo.escrever(linha.as_bytes());
    }
}
