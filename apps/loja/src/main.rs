//! `loja`: a Loja do Upaon (Etapa 15), com os apps de outros
//! desenvolvedores. Todos são grátis.
//!
//! A lista vem do `upa loja lista`, que confere a assinatura da loja. Um
//! toque em Instalar pede ao `vitral`, que roda o `upa` como a raiz; o app
//! novo aparece no Início (e na tela inicial do celular) assim que termina.
//! Cada tela sai também nos erros, com o lugar de cada botão, para os
//! testes: `loja: tela; ola-loja=360,300`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libtela::letras::Estilo;
use libtela::tema::{self, px};
use libtela::{Botao, Evento, Fase, Janela, Permissao, Retangulo};
use libupaon::arquivos::criar_canal;
use libupaon::eimprimirln;
use libupaon::processo::{self, HERDAR};

libupaon::programa!(principal);

/// Um app da loja, como o `upa loja lista` escreve.
struct App {
    nome: String,
    versao: String,
    titulo: String,
    desenvolvedor: String,
    permissoes: Vec<String>,
    /// A versão instalada, se houver.
    instalada: Option<String>,
    descricao: String,
}

struct Loja {
    apps: Vec<App>,
    /// O erro ao abrir a loja, se ela não abriu.
    erro: Option<String>,
    /// O app sendo instalado ou removido agora.
    trabalhando: Option<String>,
    /// O botão de cada app no último desenho.
    botoes: Vec<(usize, Retangulo)>,
}

fn principal() -> i32 {
    let mut janela = match Janela::abrir() {
        Ok(j) => j,
        Err(e) => {
            eimprimirln!("loja: {e}");
            return 1;
        }
    };
    let mut loja = Loja {
        apps: Vec::new(),
        erro: None,
        trabalhando: None,
        botoes: Vec::new(),
    };
    loja.recarregar();
    loja.desenhar(&mut janela);
    janela.pronto();
    while let Some(evento) = janela.proximo_evento() {
        match evento {
            Evento::Fechar => break,
            Evento::Toque {
                fase: Fase::Fim,
                x,
                y,
            } => {
                let Some(i) = loja
                    .botoes
                    .iter()
                    .find(|(_, q)| q.contem(x, y))
                    .map(|(i, _)| *i)
                else {
                    continue;
                };
                if loja.trabalhando.is_some() {
                    continue;
                }
                let app = &loja.apps[i];
                if app.instalada.as_deref() == Some(app.versao.as_str()) {
                    continue;
                }
                eimprimirln!("loja: instalando {}", app.nome);
                janela.pedir_loja("instalar", &app.nome);
                loja.trabalhando = Some(app.nome.clone());
            }
            Evento::LojaFeito { sucesso } => {
                let nome = loja.trabalhando.take().unwrap_or_default();
                eimprimirln!(
                    "loja: {nome} {}",
                    if sucesso {
                        "instalado"
                    } else {
                        "não foi instalado"
                    }
                );
                loja.recarregar();
            }
            Evento::Tema | Evento::Redimensionar { .. } => {}
            _ => continue,
        }
        loja.desenhar(&mut janela);
    }
    0
}

impl Loja {
    /// Lê a lista de novo, pelo `upa loja lista`.
    fn recarregar(&mut self) {
        match ler_lista() {
            Ok(apps) => {
                self.apps = apps;
                self.erro = None;
            }
            Err(e) => {
                eimprimirln!("loja: a loja não abriu: {e}");
                self.erro = Some(e);
            }
        }
    }

    fn desenhar(&mut self, janela: &mut Janela) {
        let t = tema::atual();
        let (l, a) = (janela.largura(), janela.altura());
        self.botoes.clear();
        let s = janela.superficie();
        s.preencher(Retangulo::novo(0, 0, l, a), t.superficie);
        let x = px(24);
        s.escrever("Loja", x, px(20), 24.0, Estilo::Titulo, t.texto);
        s.escrever(
            "Apps de outros desenvolvedores. Todos grátis.",
            x,
            px(58),
            13.0,
            Estilo::Normal,
            t.texto_suave,
        );
        if let Some(erro) = &self.erro {
            s.escrever(
                &format!("A loja não abriu: {erro}"),
                x,
                px(100),
                13.0,
                Estilo::Normal,
                t.perigo,
            );
        } else if self.apps.is_empty() {
            s.escrever(
                "A loja ainda não tem apps.",
                x,
                px(100),
                14.0,
                Estilo::Normal,
                t.texto_suave,
            );
        }
        let largura = l - 2 * x;
        let mut y = px(96);
        let mut lugares = String::new();
        for (i, app) in self.apps.iter().enumerate() {
            if y + px(152) > a {
                break;
            }
            // O botão fica embaixo, à direita, para o texto caber inteiro
            // mesmo na tela estreita do celular.
            let linha = Retangulo::novo(x, y, largura, px(140));
            s.arredondado(linha, px(10), t.borda, false);
            s.arredondado(linha.dentro(1), px(9), t.elevada, false);
            let texto_x = linha.x + px(16);
            s.escrever(
                &app.titulo,
                texto_x,
                linha.y + px(12),
                16.0,
                Estilo::Normal,
                t.texto,
            );
            s.escrever(
                &format!("de {} · versão {}", app.desenvolvedor, app.versao),
                texto_x,
                linha.y + px(38),
                12.0,
                Estilo::Normal,
                t.texto_suave,
            );
            let pede: Vec<&str> = app
                .permissoes
                .iter()
                .filter_map(|p| Permissao::de_nome(p).map(Permissao::titulo))
                .collect();
            let detalhe = if pede.is_empty() {
                app.descricao.clone()
            } else {
                format!("Pode pedir: {}", pede.join(", "))
            };
            s.escrever(
                &detalhe,
                texto_x,
                linha.y + px(62),
                12.0,
                Estilo::Normal,
                t.texto_suave,
            );
            let botao = Retangulo::novo(
                linha.x + linha.largura - px(16) - px(128),
                linha.y + px(88),
                px(128),
                px(40),
            );
            let (rotulo, destaque) = match (&self.trabalhando, &app.instalada) {
                (Some(n), _) if *n == app.nome => ("Instalando…", false),
                (_, Some(v)) if *v == app.versao => ("Instalado", false),
                (_, Some(_)) => ("Atualizar", true),
                (_, None) => ("Instalar", true),
            };
            let (fundo, frente) = if destaque {
                (t.destaque, t.sobre_destaque)
            } else {
                (t.controle, t.texto)
            };
            Botao::novo(botao, rotulo, fundo, frente).desenhar(s, t.elevada, 2, false, false);
            self.botoes.push((i, botao));
            let (bx, by) = botao.centro();
            lugares += &format!(" {}={bx},{by}", app.nome);
            y += px(152);
        }
        janela.mostrar_tudo();
        let estados: Vec<String> = self
            .apps
            .iter()
            .map(|a| {
                format!(
                    "{} {}",
                    a.nome,
                    match &a.instalada {
                        Some(v) if *v == a.versao => "instalado",
                        Some(_) => "desatualizado",
                        None => "não instalado",
                    }
                )
            })
            .collect();
        eimprimirln!("loja: tela ({});{lugares}", estados.join(", "));
    }
}

/// Roda o `upa loja lista` e lê as linhas dele.
fn ler_lista() -> Result<Vec<App>, String> {
    let (leitura, escrita) = criar_canal().map_err(|e| format!("{e}"))?;
    let pid = processo::criar(
        "/sistema/atual/bin/upa",
        &["upa", "loja", "lista"],
        [HERDAR, escrita.descritor() as i64, HERDAR],
    )
    .map_err(|e| format!("{e}"))?;
    drop(escrita);
    let bytes = leitura.ler_tudo().map_err(|e| format!("{e}"))?;
    let codigo = processo::esperar(pid, false)
        .ok()
        .flatten()
        .map(|(_, c)| c)
        .unwrap_or(1);
    if codigo != 0 {
        return Err("veja o diário do upa".into());
    }
    let texto = String::from_utf8_lossy(&bytes);
    let mut apps = Vec::new();
    for linha in texto.lines() {
        let campos: Vec<&str> = linha.split('\t').collect();
        let [
            "app",
            nome,
            versao,
            titulo,
            desenvolvedor,
            permissoes,
            instalada,
            descricao,
        ] = campos[..]
        else {
            continue;
        };
        apps.push(App {
            nome: nome.into(),
            versao: versao.into(),
            titulo: titulo.into(),
            desenvolvedor: desenvolvedor.into(),
            permissoes: permissoes
                .split(',')
                .filter(|p| !p.is_empty())
                .map(String::from)
                .collect(),
            instalada: (instalada != "-").then(|| instalada.into()),
            descricao: descricao.into(),
        });
    }
    Ok(apps)
}
