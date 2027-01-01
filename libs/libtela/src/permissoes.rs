//! As permissões dos apps de fora (Etapa 15).
//!
//! Um app declara na entrada do Início (`dados/apps/<nome>.toml`, que o
//! `upaon-sdk empacotar` escreve a partir do `upaon.toml`) o que pede:
//!
//! ```toml
//! [[app]]
//! nome = "Olá SDK"
//! programa = "ola-sdk"
//! permissoes = ["rede"]
//! ```
//!
//! Quando o app precisa, ele chama [`crate::Janela::pedir_permissao`]; o
//! `vitral` pergunta à pessoa, guarda a resposta em [`ARQUIVO`] e dá o
//! acesso ao processo do app pelo núcleo. A pessoa tira depois nas
//! Configurações, na seção Apps. O núcleo só deixa um app de fora (um
//! programa com a marca `APP`) usar o que a pessoa deu.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Onde o `vitral` guarda as respostas da pessoa.
pub const ARQUIVO: &str = "/config/permissoes.toml";

/// O que um app pode pedir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permissao {
    /// A internet.
    Rede,
}

impl Permissao {
    pub const TODAS: [Permissao; 1] = [Permissao::Rede];

    /// O nome no manifesto e no arquivo das respostas.
    pub fn nome(self) -> &'static str {
        match self {
            Permissao::Rede => "rede",
        }
    }

    pub fn de_nome(nome: &str) -> Option<Permissao> {
        Permissao::TODAS.into_iter().find(|p| p.nome() == nome)
    }

    /// O nome para a pessoa, nas Configurações.
    pub fn titulo(self) -> &'static str {
        match self {
            Permissao::Rede => "Internet",
        }
    }

    /// O que o app quer fazer, para a pergunta: "<app> quer usar a
    /// internet".
    pub fn pedido(self) -> &'static str {
        match self {
            Permissao::Rede => "usar a internet",
        }
    }

    /// O número na mensagem entre o app e o `vitral`.
    pub fn codigo(self) -> u8 {
        match self {
            Permissao::Rede => 1,
        }
    }

    pub fn de_codigo(codigo: u8) -> Option<Permissao> {
        Permissao::TODAS.into_iter().find(|p| p.codigo() == codigo)
    }

    /// O bit do núcleo (`abi::acesso`).
    pub fn acesso(self) -> u32 {
        match self {
            Permissao::Rede => libupaon::abi::acesso::REDE,
        }
    }
}

/// Lê uma lista do manifesto, como `["rede"]`. Os nomes que esta versão não
/// conhece ficam de fora.
pub fn ler_lista(valor: &str) -> Vec<Permissao> {
    let dentro = valor.trim().trim_start_matches('[').trim_end_matches(']');
    let mut lista = Vec::new();
    for nome in dentro.split(',') {
        if let Some(p) = Permissao::de_nome(nome.trim().trim_matches('"'))
            && !lista.contains(&p)
        {
            lista.push(p);
        }
    }
    lista
}

/// As respostas que a pessoa deu: para cada app, cada permissão, sim ou
/// não. O que não está aqui ainda não foi perguntado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Respostas {
    lista: Vec<(String, Permissao, bool)>,
}

impl Respostas {
    /// As respostas do arquivo (nenhuma se ele não existe).
    pub fn ler() -> Respostas {
        libupaon::arquivos::ler_arquivo(ARQUIVO)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .map(|t| Respostas::interpretar(&t))
            .unwrap_or_default()
    }

    pub fn interpretar(texto: &str) -> Respostas {
        let mut respostas = Respostas::default();
        let mut app: Option<String> = None;
        for linha in texto.lines() {
            let linha = linha.split('#').next().unwrap_or("").trim();
            if let Some(nome) = linha.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let nome = nome.trim().trim_matches('"');
                app = libupaon_nome_valido(nome).then(|| nome.to_string());
                continue;
            }
            let (Some(app), Some((chave, valor))) = (&app, linha.split_once('=')) else {
                continue;
            };
            if let Some(p) = Permissao::de_nome(chave.trim()) {
                respostas.mudar(app, p, valor.trim() == "true");
            }
        }
        respostas
    }

    /// A resposta para o app e a permissão, se a pessoa já respondeu.
    pub fn resposta(&self, app: &str, permissao: Permissao) -> Option<bool> {
        self.lista
            .iter()
            .find(|(a, p, _)| a == app && *p == permissao)
            .map(|(_, _, sim)| *sim)
    }

    pub fn mudar(&mut self, app: &str, permissao: Permissao, sim: bool) {
        match self
            .lista
            .iter_mut()
            .find(|(a, p, _)| a == app && *p == permissao)
        {
            Some(r) => r.2 = sim,
            None => self.lista.push((app.to_string(), permissao, sim)),
        }
    }

    /// Os acessos do núcleo que a pessoa deu ao app, entre os que ele pede.
    pub fn acessos(&self, app: &str, pedidas: &[Permissao]) -> u32 {
        pedidas
            .iter()
            .filter(|p| self.resposta(app, **p) == Some(true))
            .fold(0, |a, p| a | p.acesso())
    }

    /// O texto do arquivo, um app por seção, em ordem alfabética.
    pub fn texto(&self) -> String {
        let mut apps: Vec<&str> = self.lista.iter().map(|(a, _, _)| a.as_str()).collect();
        apps.sort_unstable();
        apps.dedup();
        let mut texto =
            String::from("# O que a pessoa deu aos apps de fora (Etapa 15). O vitral grava.\n");
        for app in apps {
            texto += &format!("\n[{app}]\n");
            for p in Permissao::TODAS {
                if let Some(sim) = self.resposta(app, p) {
                    texto += &format!("{} = {sim}\n", p.nome());
                }
            }
        }
        texto
    }
}

/// Onde o `upa` escreve o que cada app perde por uma falha conhecida numa
/// biblioteca (Etapa 15, seção 4.7 do plano): fica na pasta da geração em
/// uso.
pub const RESTRICOES: &str = "/sistema/atual/restricoes.toml";

/// O que um app perdeu por uma falha numa biblioteca, até ser atualizado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restricao {
    pub tira: Vec<Permissao>,
    pub bloqueado: bool,
    /// A biblioteca, a versão e a falha, para a pessoa.
    pub motivo: String,
}

/// As restrições da geração em uso.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restricoes {
    lista: Vec<(String, Restricao)>,
}

impl Restricoes {
    pub fn ler() -> Restricoes {
        libupaon::arquivos::ler_arquivo(RESTRICOES)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .map(|t| Restricoes::interpretar(&t))
            .unwrap_or_default()
    }

    pub fn interpretar(texto: &str) -> Restricoes {
        let mut r = Restricoes::default();
        for linha in texto.lines() {
            let linha = linha.trim();
            if linha.starts_with('#') {
                continue;
            }
            if let Some(nome) = linha.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let nome = nome.trim();
                if libupaon_nome_valido(nome) {
                    r.lista.push((nome.to_string(), Restricao::default()));
                }
                continue;
            }
            let (Some((_, atual)), Some((chave, valor))) =
                (r.lista.last_mut(), linha.split_once('='))
            else {
                continue;
            };
            let valor = valor.trim();
            match chave.trim() {
                "tira" => atual.tira = ler_lista(valor),
                "bloqueado" => atual.bloqueado = valor == "true",
                "motivo" => {
                    atual.motivo = valor
                        .strip_prefix('"')
                        .and_then(|v| v.strip_suffix('"'))
                        .unwrap_or(valor)
                        .replace("\\\"", "\"")
                        .replace("\\\\", "\\")
                }
                _ => {}
            }
        }
        r
    }

    pub fn do_app(&self, app: &str) -> Option<&Restricao> {
        self.lista.iter().find(|(a, _)| a == app).map(|(_, r)| r)
    }

    /// Os acessos do núcleo que a falha tira do app.
    pub fn acessos_tirados(&self, app: &str) -> u32 {
        self.do_app(app).map_or(0, |r| {
            if r.bloqueado {
                !0
            } else {
                r.tira.iter().fold(0, |a, p| a | p.acesso())
            }
        })
    }
}

/// Os acessos que um app recebe: o que a pessoa deu, menos o que uma falha
/// conhecida numa biblioteca dele tirou.
pub fn acessos_do_app(app: &str, pedidas: &[Permissao]) -> u32 {
    Respostas::ler().acessos(app, pedidas) & !Restricoes::ler().acessos_tirados(app)
}

/// O nome de um pacote: letras minúsculas, números e hífens.
fn libupaon_nome_valido(nome: &str) -> bool {
    !nome.is_empty()
        && nome.len() <= 64
        && nome
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
