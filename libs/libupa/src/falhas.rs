//! A lista de falhas conhecidas nas bibliotecas dos apps (Etapa 15, seção
//! 4.7 do plano). O repositório publica `falhas.toml`, assinado pela chave
//! de publicação como o índice:
//!
//! ```toml
//! versao = 1798806795
//!
//! [[falha]]
//! id = "RUSTSEC-2025-0009"
//! biblioteca = "ring"
//! titulo = "Pânico ao conferir certos certificados"
//! gravidade = "grave"            # leve, grave ou critica
//! explorada = false
//! corrigidas = [">=0.17.12"]     # as versões que já têm a correção
//! sem_falha = ["<0.17.0"]        # as que nunca tiveram a falha
//! alcanca = ["rede"]             # o que o app perde (vazio: tudo)
//! ```
//!
//! Uma versão tem a falha se não está em `corrigidas` nem em `sem_falha`,
//! como no banco do RustSec. O `upa` cruza a lista com as `bibliotecas` do
//! manifesto de cada app instalado e age pela gravidade: um aviso (leve), a
//! perda das permissões que a falha alcança (grave, ou crítica ainda não
//! explorada) ou o bloqueio do app (crítica já explorada).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::texto::{self, Valor, aspas};
use crate::versao::{Requisito, Versao};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gravidade {
    Leve,
    Grave,
    Critica,
}

impl Gravidade {
    pub fn nome(self) -> &'static str {
        match self {
            Gravidade::Leve => "leve",
            Gravidade::Grave => "grave",
            Gravidade::Critica => "critica",
        }
    }

    /// Para a pessoa: "leve", "grave", "crítica".
    pub fn titulo(self) -> &'static str {
        match self {
            Gravidade::Leve => "leve",
            Gravidade::Grave => "grave",
            Gravidade::Critica => "crítica",
        }
    }

    pub fn ler(nome: &str) -> Option<Gravidade> {
        match nome {
            "leve" => Some(Gravidade::Leve),
            "grave" => Some(Gravidade::Grave),
            "critica" | "crítica" => Some(Gravidade::Critica),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Falha {
    pub id: String,
    pub biblioteca: String,
    pub titulo: String,
    pub gravidade: Gravidade,
    pub explorada: bool,
    pub corrigidas: Vec<Requisito>,
    pub sem_falha: Vec<Requisito>,
    /// As permissões que a falha alcança; vazio quer dizer todas.
    pub alcanca: Vec<String>,
}

/// A versão de uma biblioteca para comparar: `0.2.0-beta.1` vale como
/// `0.2.0`. Uma versão que não dá para ler conta como tendo a falha.
fn versao_para_comparar(versao: &str) -> Option<Versao> {
    let base = versao.split(['-', '+']).next().unwrap_or("");
    Versao::ler(base)
}

impl Falha {
    /// A versão `versao` da biblioteca tem esta falha?
    pub fn alcanca_versao(&self, biblioteca: &str, versao: &str) -> bool {
        if biblioteca != self.biblioteca {
            return false;
        }
        let Some(v) = versao_para_comparar(versao) else {
            return true;
        };
        !self
            .corrigidas
            .iter()
            .chain(&self.sem_falha)
            .any(|r| r.aceita(&v))
    }

    /// O que acontece com um app que tem a falha.
    pub fn bloqueia(&self) -> bool {
        self.gravidade == Gravidade::Critica && self.explorada
    }

    pub fn tira_permissoes(&self) -> bool {
        self.gravidade >= Gravidade::Grave && !self.bloqueia()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Falhas {
    /// Cresce a cada publicação: o `upa` recusa uma lista mais velha que a
    /// última que usou.
    pub versao: u64,
    pub lista: Vec<Falha>,
}

fn ler_requisitos(valor: Option<&Valor>, campo: &str, id: &str) -> Result<Vec<Requisito>, String> {
    let Some(valor) = valor else {
        return Ok(Vec::new());
    };
    valor
        .lista()
        .ok_or_else(|| format!("{id}: {campo} devia ser uma lista"))?
        .iter()
        .map(|v| {
            v.texto()
                .and_then(Requisito::ler)
                .ok_or_else(|| format!("{id}: versão inválida em {campo}"))
        })
        .collect()
}

impl Falhas {
    pub fn ler(texto_falhas: &str) -> Result<Falhas, String> {
        let blocos = texto::ler(texto_falhas)?;
        let versao = blocos[0]
            .valor("versao")
            .and_then(Valor::numero)
            .ok_or("a lista de falhas não tem versao")?;
        let mut lista = Vec::new();
        for bloco in &blocos[1..] {
            if bloco.nome != "falha" || !bloco.lista {
                return Err(format!(
                    "seção desconhecida na lista de falhas: [{}]",
                    bloco.nome
                ));
            }
            let id = bloco
                .texto("id")
                .filter(|t| !t.is_empty())
                .ok_or("uma falha sem id")?
                .to_string();
            let biblioteca = bloco
                .texto("biblioteca")
                .filter(|b| crate::manifesto::nome_de_biblioteca_valido(b))
                .ok_or_else(|| format!("{id}: biblioteca inválida"))?
                .to_string();
            let gravidade = bloco
                .texto("gravidade")
                .and_then(Gravidade::ler)
                .ok_or_else(|| format!("{id}: gravidade inválida (leve, grave ou critica)"))?;
            let alcanca = match bloco.valor("alcanca") {
                None => Vec::new(),
                Some(v) => v
                    .lista()
                    .ok_or_else(|| format!("{id}: alcanca devia ser uma lista"))?
                    .iter()
                    .map(|p| {
                        p.texto()
                            .map(String::from)
                            .ok_or_else(|| format!("{id}: permissão inválida em alcanca"))
                    })
                    .collect::<Result<_, _>>()?,
            };
            lista.push(Falha {
                titulo: bloco.texto("titulo").unwrap_or("").into(),
                explorada: bloco
                    .valor("explorada")
                    .and_then(Valor::logico)
                    .unwrap_or(false),
                corrigidas: ler_requisitos(bloco.valor("corrigidas"), "corrigidas", &id)?,
                sem_falha: ler_requisitos(bloco.valor("sem_falha"), "sem_falha", &id)?,
                id,
                biblioteca,
                gravidade,
                alcanca,
            });
        }
        Ok(Falhas { versao, lista })
    }

    pub fn texto(&self) -> String {
        let lista = |itens: &mut dyn Iterator<Item = String>| {
            let itens: Vec<String> = itens.map(|i| aspas(&i)).collect();
            format!("[{}]", itens.join(", "))
        };
        let mut t = format!(
            "# Falhas conhecidas nas bibliotecas dos apps (ver upa falhas).\nversao = {}\n",
            self.versao
        );
        for f in &self.lista {
            t += &format!(
                "\n[[falha]]\nid = {}\nbiblioteca = {}\ntitulo = {}\ngravidade = \"{}\"\nexplorada = {}\ncorrigidas = {}\nsem_falha = {}\nalcanca = {}\n",
                aspas(&f.id),
                aspas(&f.biblioteca),
                aspas(&f.titulo),
                f.gravidade.nome(),
                f.explorada,
                lista(&mut f.corrigidas.iter().map(|r| r.to_string())),
                lista(&mut f.sem_falha.iter().map(|r| r.to_string())),
                lista(&mut f.alcanca.iter().cloned()),
            );
        }
        t
    }

    /// As falhas que alcançam as bibliotecas de um pacote, com a versão de
    /// cada uma.
    pub fn do_pacote<'a>(
        &'a self,
        bibliotecas: &'a [(String, String)],
    ) -> impl Iterator<Item = (&'a Falha, &'a str)> + 'a {
        self.lista.iter().filter_map(move |f| {
            bibliotecas
                .iter()
                .find(|(nome, versao)| f.alcanca_versao(nome, versao))
                .map(|(_, versao)| (f, versao.as_str()))
        })
    }

    /// O que vale para um app com estas bibliotecas, se alguma tem falha.
    /// `permissoes` são as que o Upaon conhece.
    pub fn restricao(
        &self,
        app: &str,
        bibliotecas: &[(String, String)],
        permissoes: &[&str],
    ) -> Option<Restricao> {
        let mut r = Restricao {
            app: app.into(),
            gravidade: Gravidade::Leve,
            tira: Vec::new(),
            bloqueado: false,
            motivos: Vec::new(),
        };
        for (f, versao) in self.do_pacote(bibliotecas) {
            r.gravidade = r.gravidade.max(f.gravidade);
            r.bloqueado |= f.bloqueia();
            if f.tira_permissoes() {
                let alcanca: Vec<&str> = if f.alcanca.is_empty() {
                    permissoes.to_vec()
                } else {
                    f.alcanca.iter().map(String::as_str).collect()
                };
                for p in alcanca {
                    if permissoes.contains(&p) && !r.tira.iter().any(|t| t == p) {
                        r.tira.push(p.into());
                    }
                }
            }
            let titulo = if f.titulo.is_empty() {
                String::new()
            } else {
                format!(": {}", f.titulo)
            };
            r.motivos.push(format!(
                "{} {versao}, falha {} {}{titulo}",
                f.biblioteca,
                f.gravidade.titulo(),
                f.id
            ));
        }
        (!r.motivos.is_empty()).then_some(r)
    }
}

/// O que um app perde por causa de uma falha: o `upa` escreve em
/// `restricoes.toml`, na pasta da geração; o `vitral` e as Configurações
/// leem (`libtela::permissoes::Restricoes`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restricao {
    pub app: String,
    pub gravidade: Gravidade,
    pub tira: Vec<String>,
    pub bloqueado: bool,
    pub motivos: Vec<String>,
}

impl Restricao {
    /// O arquivo das restrições de uma geração.
    pub fn texto(lista: &[Restricao]) -> String {
        let mut t = String::from(
            "# Apps com falha conhecida numa biblioteca; o upa escreve (ver upa falhas).\n",
        );
        for r in lista {
            let tira: Vec<String> = r.tira.iter().map(|p| aspas(p)).collect();
            t += &format!(
                "\n[{}]\ngravidade = \"{}\"\ntira = [{}]\nbloqueado = {}\nmotivo = {}\n",
                r.app,
                r.gravidade.nome(),
                tira.join(", "),
                r.bloqueado,
                aspas(&r.motivos.join("; ")),
            );
        }
        t
    }

    /// Para a pessoa, no `upa`: "ola sem internet até ser atualizado ...".
    pub fn aviso(&self) -> String {
        let efeito = if self.bloqueado {
            String::from("bloqueado até ser atualizado")
        } else if self.tira.is_empty() {
            String::from("tem uma falha leve (só um aviso)")
        } else {
            let nomes: Vec<&str> = self
                .tira
                .iter()
                .map(|p| if p == "rede" { "internet" } else { p.as_str() })
                .collect();
            format!("sem {} até ser atualizado", nomes.join(", "))
        };
        format!("{}: {efeito} ({})", self.app, self.motivos.join("; "))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const LISTA: &str = r#"
versao = 7

[[falha]]
id = "RUSTSEC-2099-0001"
biblioteca = "exemplo"
titulo = "Lê fora do lugar"
gravidade = "grave"
corrigidas = [">=0.1.1, <0.2", ">=0.2.3"]
sem_falha = ["<0.1.0"]
alcanca = ["rede"]

[[falha]]
id = "ZINID-2099-0002"
biblioteca = "outra"
gravidade = "critica"
explorada = true
corrigidas = [">=2.0.0"]

[[falha]]
id = "RUSTSEC-2099-0003"
biblioteca = "pequena"
gravidade = "leve"
"#;

    fn bibs(lista: &[(&str, &str)]) -> Vec<(String, String)> {
        lista
            .iter()
            .map(|(n, v)| (String::from(*n), String::from(*v)))
            .collect()
    }

    #[test]
    fn ida_e_volta() {
        let f = Falhas::ler(LISTA).unwrap();
        assert_eq!(f.versao, 7);
        assert_eq!(f.lista.len(), 3);
        assert_eq!(Falhas::ler(&f.texto()).unwrap(), f);
    }

    #[test]
    fn as_versoes_com_falha() {
        let f = Falhas::ler(LISTA).unwrap();
        let exemplo = &f.lista[0];
        for (versao, tem) in [
            ("0.0.9", false),
            ("0.1.0", true),
            ("0.1.1", false),
            ("0.2.0", true),
            ("0.2.2", true),
            ("0.2.3", false),
            ("0.2.0-beta.1", true),
            ("estranha", true),
        ] {
            assert_eq!(exemplo.alcanca_versao("exemplo", versao), tem, "{versao}");
        }
        assert!(!exemplo.alcanca_versao("outra", "0.1.0"));
    }

    #[test]
    fn o_que_cada_gravidade_faz() {
        let f = Falhas::ler(LISTA).unwrap();
        let perms = ["rede"];
        assert_eq!(
            f.restricao("app", &bibs(&[("exemplo", "0.1.1")]), &perms),
            None
        );
        let grave = f
            .restricao("app", &bibs(&[("exemplo", "0.1.0")]), &perms)
            .unwrap();
        assert_eq!(grave.tira, ["rede"]);
        assert!(!grave.bloqueado);
        assert!(grave.aviso().contains("sem internet"));
        let critica = f
            .restricao("app", &bibs(&[("outra", "1.0.0")]), &perms)
            .unwrap();
        assert!(critica.bloqueado);
        let leve = f
            .restricao("app", &bibs(&[("pequena", "1.0.0")]), &perms)
            .unwrap();
        assert!(leve.tira.is_empty() && !leve.bloqueado);
        assert_eq!(leve.gravidade, Gravidade::Leve);
    }

    #[test]
    fn recusa_gravidade_desconhecida() {
        let texto =
            "versao = 1\n[[falha]]\nid = \"x\"\nbiblioteca = \"a\"\ngravidade = \"media\"\n";
        assert!(Falhas::ler(texto).is_err());
    }
}
