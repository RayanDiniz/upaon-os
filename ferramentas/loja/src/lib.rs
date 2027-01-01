//! A loja de apps do Upaon (Etapa 15), do lado de quem publica.
//!
//! Decisões do Rayan em 01/01/2027: qualquer desenvolvedor com conta
//! publica; a aprovação é automática, por uma curadoria automática; o
//! Rayan pode tirar um app do ar; todos os apps são grátis.
//!
//! A pasta da loja:
//!
//! ```text
//! loja/
//!   contas.toml            as contas: [[conta]] nome, chave
//!   donos.toml             de quem é cada app: [[app]] nome, conta
//!   tirados.toml           os apps tirados do ar: [[app]] nome, motivo
//!   falhas.toml            a lista de falhas conhecidas nas bibliotecas
//!                          (a mesma do repositório do sistema)
//!   chaves.toml, chaves.sig   a lista de chaves da loja (uso = "loja"),
//!                             assinada pela chave raiz do Upaon
//!   aarch64/, x86_64/      o que os aparelhos baixam: chaves.toml,
//!                          chaves.sig, indice.toml, indice.sig e os .upa
//! ```
//!
//! Um envio é o repositório que o `upaon-sdk empacotar` monta
//! (`target/upaon/repositorio/`, com uma pasta por arquitetura), assinado
//! pela chave do desenvolvedor. A curadoria confere, para cada app:
//!
//! - a assinatura, pela chave de uma conta da loja;
//! - que o nome não é de um pacote do sistema, nem de um app de outra
//!   conta, nem de um app tirado do ar;
//! - o SHA-256 e o tamanho de cada `.upa`, o manifesto e a arquitetura;
//! - as regras de um app de fora (`libupa::apps`): só o programa com a
//!   marca de app de fora, a entrada do Início e os dados, sem ligações,
//!   sem rodar como o dono e sem dependências;
//! - as permissões, que o Upaon precisa conhecer;
//! - as bibliotecas do manifesto contra a lista de falhas conhecidas: uma
//!   falha grave ou crítica recusa o app (a correção é recompilar com a
//!   versão corrigida); uma leve passa com um aviso;
//! - que a versão é maior que a publicada.
//!
//! Só se tudo passar nas duas arquiteturas o app entra, e o índice de cada
//! arquitetura é assinado de novo pela chave da loja.

pub mod rustsec;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use libupa::assinatura::{self, Chave, ChavePublica};
use libupa::indice::{Entrada, Indice};
use libupa::texto;
use libupa::versao::Versao;

/// As arquiteturas da loja.
pub const ARQUITETURAS: [&str; 2] = ["aarch64", "x86_64"];

/// O maior `.upa` que a loja aceita.
pub const MAIOR_PACOTE: u64 = 64 * 1024 * 1024;

/// As chaves que assinam a loja: a semente da chave da loja e a lista de
/// chaves da loja assinada pela raiz.
pub struct Assinatura {
    pub chave: [u8; 32],
    pub lista: String,
    pub lista_sig: String,
}

/// A lista de chaves da loja (`uso = "loja"`), para a chave raiz assinar.
pub fn lista_de_chaves(publica: &ChavePublica) -> String {
    assinatura::texto_chaves_com_uso(
        &[Chave {
            nome: "loja".into(),
            publica: *publica,
        }],
        Some("loja"),
    )
}

/// A loja numa pasta.
pub struct Loja {
    pasta: PathBuf,
    /// Conta e chave pública.
    pub contas: Vec<(String, ChavePublica)>,
    /// App e conta dona.
    pub donos: BTreeMap<String, String>,
    /// App e motivo.
    pub tirados: BTreeMap<String, String>,
    /// As falhas conhecidas nas bibliotecas (`falhas.toml`).
    pub falhas: libupa::falhas::Falhas,
}

/// O que a curadoria aprovou num envio, pronto para publicar.
struct Aprovado {
    arquitetura: String,
    entrada: Entrada,
    upa: Vec<u8>,
}

impl Loja {
    /// Abre a loja (uma pasta vazia é uma loja sem contas nem apps).
    pub fn abrir(pasta: &Path) -> Result<Loja, String> {
        fs::create_dir_all(pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
        let blocos = |nome: &str| -> Result<Vec<texto::Bloco>, String> {
            let caminho = pasta.join(nome);
            match fs::read_to_string(&caminho) {
                Ok(t) => texto::ler(&t).map_err(|e| format!("{}: {e}", caminho.display())),
                Err(_) => Ok(Vec::new()),
            }
        };
        let mut contas = Vec::new();
        for b in blocos("contas.toml")?.iter().skip(1) {
            let (Some(nome), Some(chave)) = (
                b.texto("nome"),
                b.texto("chave").and_then(assinatura::ler_chave),
            ) else {
                return Err("contas.toml: uma conta sem nome ou chave".into());
            };
            contas.push((nome.to_string(), chave));
        }
        let pares = |nome: &str, campo: &str| -> Result<BTreeMap<String, String>, String> {
            let mut mapa = BTreeMap::new();
            for b in blocos(nome)?.iter().skip(1) {
                if let Some(app) = b.texto("nome") {
                    mapa.insert(app.to_string(), b.texto(campo).unwrap_or("").to_string());
                }
            }
            Ok(mapa)
        };
        Ok(Loja {
            pasta: pasta.to_path_buf(),
            contas,
            donos: pares("donos.toml", "conta")?,
            tirados: pares("tirados.toml", "motivo")?,
            falhas: match fs::read_to_string(pasta.join("falhas.toml")) {
                Ok(t) => {
                    libupa::falhas::Falhas::ler(&t).map_err(|e| format!("falhas.toml: {e}"))?
                }
                Err(_) => libupa::falhas::Falhas::default(),
            },
        })
    }

    /// Cria a conta `nome` com a chave pública do desenvolvedor (a que o
    /// `upaon-sdk chave` mostra). A conta é grátis.
    pub fn criar_conta(&mut self, nome: &str, chave: &ChavePublica) -> Result<(), String> {
        if !libupa::nome_valido(nome) {
            return Err(format!(
                "nome de conta inválido: {nome} (use letras minúsculas, números e hífens)"
            ));
        }
        if let Some((outra, _)) = self.contas.iter().find(|(_, c)| c == chave) {
            return Err(format!("esta chave já é da conta {outra}"));
        }
        if self.contas.iter().any(|(n, _)| n == nome) {
            return Err(format!("já existe uma conta {nome}"));
        }
        self.contas.push((nome.to_string(), *chave));
        self.gravar_estado()
    }

    /// Confere o envio em `envio` e, se tudo passar, publica os apps dele.
    /// `do_sistema` são os nomes dos pacotes do sistema. Devolve a conta e
    /// uma linha por app publicado.
    pub fn publicar(
        &mut self,
        envio: &Path,
        do_sistema: &[String],
        assinatura: &Assinatura,
    ) -> Result<(String, Vec<String>), String> {
        let mut conta: Option<String> = None;
        let mut aprovados = Vec::new();
        for arq in ARQUITETURAS {
            let pasta = envio.join(arq);
            if !pasta.exists() {
                return Err(format!(
                    "o envio não tem a pasta {arq} (a loja pede as duas arquiteturas)"
                ));
            }
            let (dona, aprovados_aqui) = self.conferir(&pasta, arq, do_sistema)?;
            if conta.as_ref().is_some_and(|c| *c != dona) {
                return Err("as pastas do envio são de contas diferentes".into());
            }
            conta = Some(dona);
            aprovados.extend(aprovados_aqui);
        }
        let conta = conta.expect("duas arquiteturas conferidas");
        let mut linhas = Vec::new();
        for arq in ARQUITETURAS {
            let mut indice = self.indice(arq)?;
            let pasta = self.pasta.join(arq);
            fs::create_dir_all(&pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
            for a in aprovados.iter().filter(|a| a.arquitetura == arq) {
                // Fica só a versão nova de cada app.
                for velho in indice.pacotes.iter().filter(|p| p.nome == a.entrada.nome) {
                    let _ = fs::remove_file(pasta.join(&velho.arquivo));
                }
                indice.pacotes.retain(|p| p.nome != a.entrada.nome);
                fs::write(pasta.join(&a.entrada.arquivo), &a.upa)
                    .map_err(|e| format!("gravando {}: {e}", a.entrada.arquivo))?;
                indice.pacotes.push(a.entrada.clone());
                self.donos.insert(a.entrada.nome.clone(), conta.clone());
                if arq == ARQUITETURAS[0] {
                    linhas.push(format!(
                        "{} {} ({}){}",
                        a.entrada.nome,
                        a.entrada.versao,
                        a.entrada.titulo,
                        if a.entrada.permissoes.is_empty() {
                            String::new()
                        } else {
                            format!(", pede: {}", a.entrada.permissoes.join(", "))
                        }
                    ));
                }
            }
            self.gravar_indice(arq, indice, assinatura)?;
        }
        self.gravar_estado()?;
        Ok((conta, linhas))
    }

    /// Tira um app do ar: sai do índice das duas arquiteturas, e o nome
    /// fica guardado, para ninguém publicar de novo com ele.
    pub fn tirar(
        &mut self,
        app: &str,
        motivo: &str,
        assinatura: &Assinatura,
    ) -> Result<(), String> {
        let mut achou = false;
        for arq in ARQUITETURAS {
            let mut indice = self.indice(arq)?;
            for velho in indice.pacotes.iter().filter(|p| p.nome == app) {
                achou = true;
                let _ = fs::remove_file(self.pasta.join(arq).join(&velho.arquivo));
            }
            indice.pacotes.retain(|p| p.nome != app);
            self.gravar_indice(arq, indice, assinatura)?;
        }
        if !achou && !self.donos.contains_key(app) {
            return Err(format!("a loja não tem o app {app}"));
        }
        self.tirados.insert(app.to_string(), motivo.to_string());
        self.gravar_estado()
    }

    /// O índice publicado de uma arquitetura (vazio numa loja nova).
    pub fn indice(&self, arq: &str) -> Result<Indice, String> {
        let caminho = self.pasta.join(arq).join("indice.toml");
        match fs::read_to_string(&caminho) {
            Ok(t) => Indice::ler(&t).map_err(|e| format!("{}: {e}", caminho.display())),
            Err(_) => Ok(Indice {
                versao: 0,
                arquitetura: arq.into(),
                pacotes: Vec::new(),
            }),
        }
    }

    /// A curadoria automática de uma pasta do envio: devolve a conta que
    /// assinou e os apps aprovados.
    fn conferir(
        &self,
        pasta: &Path,
        arq: &str,
        do_sistema: &[String],
    ) -> Result<(String, Vec<Aprovado>), String> {
        let ler = |nome: &str| {
            fs::read_to_string(pasta.join(nome))
                .map_err(|e| format!("lendo {}: {e}", pasta.join(nome).display()))
        };
        let (chaves, chaves_sig) = (ler("chaves.toml")?, ler("chaves.sig")?);
        let (indice_texto, indice_sig) = (ler("indice.toml")?, ler("indice.sig")?);
        // A conta: a chave que assinou o envio.
        let Some((conta, chave)) = self
            .contas
            .iter()
            .find(|(_, c)| assinatura::confere(c, chaves.as_bytes(), &chaves_sig))
        else {
            let quem = assinatura::ler_chaves(&chaves)
                .ok()
                .and_then(|l| l.into_iter().next())
                .map(|c| libupa::hex(&c.publica))
                .unwrap_or_else(|| "?".into());
            return Err(format!(
                "a chave que assinou o envio ({quem}) não tem conta na loja (crie com upaon-loja conta)"
            ));
        };
        let indice = assinatura::conferir_repositorio(
            chave,
            &chaves,
            &chaves_sig,
            &indice_texto,
            &indice_sig,
        )
        .map_err(|e| format!("recusei o envio de {conta}: {e}"))?;
        if indice.arquitetura != arq {
            return Err(format!(
                "a pasta {arq} do envio traz pacotes de {}",
                indice.arquitetura
            ));
        }
        if indice.pacotes.is_empty() {
            return Err(format!("a pasta {arq} do envio não tem apps"));
        }
        let publicado = self.indice(arq)?;
        let mut aprovados = Vec::new();
        for e in &indice.pacotes {
            let nome = &e.nome;
            if do_sistema.contains(nome) {
                return Err(format!("recusei {nome}: é o nome de um pacote do sistema"));
            }
            if let Some(motivo) = self.tirados.get(nome) {
                return Err(format!("recusei {nome}: o app foi tirado do ar ({motivo})"));
            }
            if let Some(dona) = self.donos.get(nome)
                && dona != conta
            {
                return Err(format!(
                    "recusei {nome}: o nome é de um app da conta {dona}"
                ));
            }
            if e.tamanho > MAIOR_PACOTE {
                return Err(format!("recusei {nome}: passa de 64 MiB"));
            }
            let upa = fs::read(pasta.join(&e.arquivo))
                .map_err(|err| format!("lendo {}: {err}", e.arquivo))?;
            if upa.len() as u64 != e.tamanho || libupa::sha256(&upa) != e.sha256 {
                return Err(format!(
                    "recusei {nome}: o pacote não bate com o índice assinado"
                ));
            }
            let pacote =
                libupa::pacote::abrir(&upa).map_err(|err| format!("recusei {nome}: {err}"))?;
            let m = &pacote.manifesto;
            if m.nome != *nome || m.versao != e.versao || m.arquitetura != arq {
                return Err(format!(
                    "recusei {nome}: o manifesto diz {} {} {}",
                    m.nome, m.versao, m.arquitetura
                ));
            }
            libupa::apps::conferir_arquivos(nome, m)?;
            if let Some((f, versao)) = self
                .falhas
                .do_pacote(&m.bibliotecas)
                .find(|(f, _)| f.gravidade >= libupa::falhas::Gravidade::Grave)
            {
                return Err(format!(
                    "recusei {nome}: a biblioteca {} {versao} tem a falha {} {} (recompile com a versão corrigida)",
                    f.biblioteca,
                    f.gravidade.titulo(),
                    f.id
                ));
            }
            let caminho = format!("dados/apps/{nome}.toml");
            let inicio = pacote
                .arquivos
                .iter()
                .find(|(c, _)| *c == caminho)
                .ok_or(format!(
                    "recusei {nome}: falta a entrada do Início ({caminho})"
                ))?;
            let inicio = std::str::from_utf8(&inicio.1)
                .map_err(|_| format!("recusei {nome}: a entrada do Início não é texto"))?;
            let entrada_inicio = libupa::apps::ler_entrada(nome, inicio)
                .map_err(|err| format!("recusei {nome}: {err}"))?;
            if let Some(atual) = publicado.versoes(nome).first()
                && e.versao <= atual.versao
            {
                return Err(format!(
                    "recusei {nome} {}: a loja já tem a {} (aumente a versão no upaon.toml)",
                    e.versao, atual.versao
                ));
            }
            aprovados.push(Aprovado {
                arquitetura: arq.into(),
                entrada: Entrada {
                    nome: nome.clone(),
                    versao: e.versao,
                    arquivo: nome_do_arquivo(nome, &e.versao, arq),
                    sha256: e.sha256.clone(),
                    tamanho: e.tamanho,
                    descricao: m.descricao.clone(),
                    essencial: false,
                    dependencias: Vec::new(),
                    titulo: entrada_inicio.titulo,
                    desenvolvedor: conta.clone(),
                    permissoes: entrada_inicio.permissoes,
                },
                upa,
            });
        }
        Ok((conta.clone(), aprovados))
    }

    /// Grava o índice de `arq` com o número seguinte, assinado pela chave
    /// da loja, e a lista de chaves da loja ao lado.
    fn gravar_indice(
        &self,
        arq: &str,
        mut indice: Indice,
        assinatura: &Assinatura,
    ) -> Result<(), String> {
        indice.versao += 1;
        indice.pacotes.sort_by(|a, b| a.nome.cmp(&b.nome));
        let pasta = self.pasta.join(arq);
        fs::create_dir_all(&pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
        let texto = indice.texto();
        let sig = upa_assinar::assinar(&assinatura.chave, texto.as_bytes());
        for (nome, dados) in [
            ("indice.toml", texto.as_str()),
            ("indice.sig", sig.as_str()),
            ("chaves.toml", assinatura.lista.as_str()),
            ("chaves.sig", assinatura.lista_sig.as_str()),
        ] {
            fs::write(pasta.join(nome), dados)
                .map_err(|e| format!("gravando {}: {e}", pasta.join(nome).display()))?;
        }
        Ok(())
    }

    fn gravar_estado(&self) -> Result<(), String> {
        let mut contas = String::from("# As contas dos desenvolvedores da loja. Grátis.\n");
        for (nome, chave) in &self.contas {
            contas += &format!(
                "\n[[conta]]\nnome = {}\nchave = \"{}\"\n",
                texto::aspas(nome),
                libupa::hex(chave)
            );
        }
        let mut donos = String::from("# De que conta é cada app.\n");
        for (app, conta) in &self.donos {
            donos += &format!(
                "\n[[app]]\nnome = {}\nconta = {}\n",
                texto::aspas(app),
                texto::aspas(conta)
            );
        }
        let mut tirados = String::from("# Os apps tirados do ar. O nome não volta para a loja.\n");
        for (app, motivo) in &self.tirados {
            tirados += &format!(
                "\n[[app]]\nnome = {}\nmotivo = {}\n",
                texto::aspas(app),
                texto::aspas(motivo)
            );
        }
        for (nome, t) in [
            ("contas.toml", contas),
            ("donos.toml", donos),
            ("tirados.toml", tirados),
        ] {
            fs::write(self.pasta.join(nome), t).map_err(|e| format!("gravando {nome}: {e}"))?;
        }
        Ok(())
    }
}

/// O nome do `.upa` de um app na loja.
pub fn nome_do_arquivo(nome: &str, versao: &Versao, arq: &str) -> String {
    format!("{nome}-{versao}-{arq}.upa")
}

/// Os nomes dos pacotes de um índice do sistema (sem conferir a
/// assinatura: é o repositório de quem publica a loja).
pub fn nomes_do_indice(caminho: &Path) -> Result<Vec<String>, String> {
    let texto =
        fs::read_to_string(caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    Ok(Indice::ler(&texto)?
        .pacotes
        .into_iter()
        .map(|p| p.nome)
        .collect())
}

#[cfg(test)]
mod testes {
    use super::*;
    use libupa::manifesto::{Arquivo, Conteudo, Manifesto};

    const RAIZ: [u8; 32] = [1; 32];
    const LOJA: [u8; 32] = [2; 32];
    const MARIA: [u8; 32] = [3; 32];
    const JOAO: [u8; 32] = [4; 32];

    fn assinatura() -> Assinatura {
        let lista = lista_de_chaves(&upa_assinar::publica(&LOJA));
        let lista_sig = upa_assinar::assinar(&RAIZ, lista.as_bytes());
        Assinatura {
            chave: LOJA,
            lista,
            lista_sig,
        }
    }

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("upaon-loja-{nome}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    /// Um envio como o do `upaon-sdk empacotar`.
    fn envio(pasta: &Path, chave: &[u8; 32], nome: &str, versao: &str, modo: u32, inicio: &str) {
        envio_com(pasta, chave, nome, versao, modo, inicio, &[]);
    }

    fn envio_com(
        pasta: &Path,
        chave: &[u8; 32],
        nome: &str,
        versao: &str,
        modo: u32,
        inicio: &str,
        bibliotecas: &[(&str, &str)],
    ) {
        for arq in ARQUITETURAS {
            let p = pasta.join(arq);
            fs::create_dir_all(&p).unwrap();
            let versao_ = Versao::ler(versao).unwrap();
            let bin = format!("bin/{nome}");
            let entrada = format!("dados/apps/{nome}.toml");
            let dados = |caminho: &str, modo| Arquivo {
                caminho: caminho.into(),
                conteudo: Conteudo::Dados {
                    sha256: String::new(),
                    modo,
                },
            };
            let m = Manifesto {
                nome: nome.into(),
                versao: versao_,
                arquitetura: arq.into(),
                descricao: "Um app".into(),
                essencial: false,
                dependencias: Vec::new(),
                bibliotecas: bibliotecas
                    .iter()
                    .map(|(n, v)| (n.to_string(), v.to_string()))
                    .collect(),
                arquivos: vec![dados(&bin, modo), dados(&entrada, 0o644)],
            };
            let upa = libupa::pacote::montar(
                &m,
                &[
                    (bin, b"\x7fELF".to_vec()),
                    (entrada, inicio.as_bytes().to_vec()),
                ],
            )
            .unwrap();
            let arquivo = nome_do_arquivo(nome, &versao_, arq);
            let indice = Indice {
                versao: 1,
                arquitetura: arq.into(),
                pacotes: vec![Entrada {
                    nome: nome.into(),
                    versao: versao_,
                    arquivo: arquivo.clone(),
                    sha256: libupa::sha256(&upa),
                    tamanho: upa.len() as u64,
                    descricao: "Um app".into(),
                    essencial: false,
                    dependencias: Vec::new(),
                    titulo: String::new(),
                    desenvolvedor: String::new(),
                    permissoes: Vec::new(),
                }],
            };
            let chaves = assinatura::texto_chaves(&[Chave {
                nome: "dev".into(),
                publica: upa_assinar::publica(chave),
            }]);
            let texto = indice.texto();
            fs::write(
                p.join("chaves.sig"),
                upa_assinar::assinar(chave, chaves.as_bytes()),
            )
            .unwrap();
            fs::write(p.join("chaves.toml"), chaves).unwrap();
            fs::write(
                p.join("indice.sig"),
                upa_assinar::assinar(chave, texto.as_bytes()),
            )
            .unwrap();
            fs::write(p.join("indice.toml"), texto).unwrap();
            fs::write(p.join(arquivo), upa).unwrap();
        }
    }

    const INICIO: &str = "[[app]]\nnome = \"Olá\"\nprograma = \"ola\"\npermissoes = [\"rede\"]\n";

    #[test]
    fn publica_confere_e_tira() {
        let raiz = pasta("publica");
        let loja_pasta = raiz.join("loja");
        let mut loja = Loja::abrir(&loja_pasta).unwrap();
        let a = assinatura();
        let sistema = vec!["base".to_string()];

        // Sem conta, a loja recusa.
        let e = raiz.join("envio");
        envio(&e, &MARIA, "ola", "0.1.0", 0o2755, INICIO);
        assert!(
            loja.publicar(&e, &sistema, &a)
                .unwrap_err()
                .contains("não tem conta")
        );

        loja.criar_conta("maria", &upa_assinar::publica(&MARIA))
            .unwrap();
        assert!(
            loja.criar_conta("maria", &upa_assinar::publica(&JOAO))
                .is_err()
        );
        let (conta, linhas) = loja.publicar(&e, &sistema, &a).unwrap();
        assert_eq!(conta, "maria");
        assert_eq!(linhas, ["ola 0.1.0 (Olá), pede: rede"]);

        // O índice da loja confere no aparelho, pela raiz.
        let p = loja_pasta.join("x86_64");
        let ler = |n: &str| fs::read_to_string(p.join(n)).unwrap();
        let indice = assinatura::conferir_loja(
            &upa_assinar::publica(&RAIZ),
            &ler("chaves.toml"),
            &ler("chaves.sig"),
            &ler("indice.toml"),
            &ler("indice.sig"),
        )
        .unwrap();
        assert_eq!(indice.pacotes[0].desenvolvedor, "maria");
        assert_eq!(indice.pacotes[0].permissoes, ["rede"]);

        // A mesma versão de novo: recusada. Outra conta com o mesmo nome:
        // recusada.
        let loja2 = Loja::abrir(&loja_pasta).unwrap();
        assert_eq!(loja2.donos.get("ola").map(String::as_str), Some("maria"));
        assert!(
            loja.publicar(&e, &sistema, &a)
                .unwrap_err()
                .contains("já tem")
        );
        loja.criar_conta("joao", &upa_assinar::publica(&JOAO))
            .unwrap();
        let e2 = raiz.join("envio-joao");
        envio(&e2, &JOAO, "ola", "0.2.0", 0o2755, INICIO);
        assert!(
            loja.publicar(&e2, &sistema, &a)
                .unwrap_err()
                .contains("conta maria")
        );

        // Sem a marca de app, com nome do sistema ou abrindo outro
        // programa: recusado.
        let e3 = raiz.join("envio-3");
        envio(&e3, &MARIA, "ola", "0.2.0", 0o755, INICIO);
        assert!(
            loja.publicar(&e3, &sistema, &a)
                .unwrap_err()
                .contains("marca de app")
        );
        let e4 = raiz.join("envio-4");
        envio(
            &e4,
            &JOAO,
            "base",
            "1.0.0",
            0o2755,
            "[[app]]\nprograma = \"base\"\n",
        );
        assert!(
            loja.publicar(&e4, &sistema, &a)
                .unwrap_err()
                .contains("sistema")
        );
        let e5 = raiz.join("envio-5");
        envio(
            &e5,
            &MARIA,
            "ola",
            "0.2.0",
            0o2755,
            "[[app]]\nprograma = \"terminal\"\n",
        );
        assert!(loja.publicar(&e5, &sistema, &a).is_err());

        // Tirado do ar: sai do índice e o nome não volta.
        loja.tirar("ola", "pedido do Rayan", &a).unwrap();
        assert!(loja.indice("x86_64").unwrap().pacotes.is_empty());
        let e6 = raiz.join("envio-6");
        envio(&e6, &MARIA, "ola", "0.3.0", 0o2755, INICIO);
        assert!(
            loja.publicar(&e6, &sistema, &a)
                .unwrap_err()
                .contains("tirado do ar")
        );
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn recusa_app_com_biblioteca_de_falha_grave() {
        let raiz = pasta("falhas");
        let loja_pasta = raiz.join("loja");
        fs::create_dir_all(&loja_pasta).unwrap();
        fs::write(
            loja_pasta.join("falhas.toml"),
            "versao = 1\n[[falha]]\nid = \"RUSTSEC-2099-0001\"\nbiblioteca = \"exemplo\"\ngravidade = \"grave\"\ncorrigidas = [\">=0.1.1\"]\n\n[[falha]]\nid = \"RUSTSEC-2099-0002\"\nbiblioteca = \"pequena\"\ngravidade = \"leve\"\n",
        )
        .unwrap();
        let mut loja = Loja::abrir(&loja_pasta).unwrap();
        let a = assinatura();
        loja.criar_conta("maria", &upa_assinar::publica(&MARIA))
            .unwrap();
        let e = raiz.join("envio");
        envio_com(
            &e,
            &MARIA,
            "ola",
            "0.1.0",
            0o2755,
            INICIO,
            &[("exemplo", "0.1.0")],
        );
        let erro = loja.publicar(&e, &[], &a).unwrap_err();
        assert!(
            erro.contains("exemplo 0.1.0") && erro.contains("RUSTSEC-2099-0001"),
            "{erro}"
        );
        let e2 = raiz.join("envio-2");
        envio_com(
            &e2,
            &MARIA,
            "ola",
            "0.1.0",
            0o2755,
            INICIO,
            &[("exemplo", "0.1.1"), ("pequena", "1.0.0")],
        );
        assert!(loja.publicar(&e2, &[], &a).is_ok());
        let _ = fs::remove_dir_all(&raiz);
    }
}
