//! O que o `upaon-sdk` faz: achar o SDK, criar o app pelo modelo, compilar
//! com as bibliotecas compiladas e montar os pacotes `.upa`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use libupa::manifesto::{Arquivo, Conteudo, Manifesto};
use libupa::texto;
use libupa::versao::Versao;

/// O arquivo que marca a pasta do SDK, com a versão dele e a do Rust.
pub const MARCA: &str = "sdk.toml";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arq {
    Aarch64,
    X86_64,
}

impl Arq {
    pub const TODAS: [Arq; 2] = [Arq::Aarch64, Arq::X86_64];

    pub fn de_nome(nome: &str) -> Option<Arq> {
        match nome {
            "aarch64" | "arm64" => Some(Arq::Aarch64),
            "x86_64" | "x64" => Some(Arq::X86_64),
            _ => None,
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Arq::Aarch64 => "aarch64",
            Arq::X86_64 => "x86_64",
        }
    }

    /// O alvo do Rust dos programas do Upaon.
    pub fn alvo(self) -> &'static str {
        match self {
            Arq::Aarch64 => "aarch64-unknown-none-softfloat",
            Arq::X86_64 => "x86_64-unknown-none",
        }
    }

    /// As opções do compilador que os programas do Upaon usam (as mesmas
    /// do `.cargo/config.toml` do sistema): programas PIE, que o núcleo
    /// carrega num endereço sorteado.
    fn opcoes(self) -> &'static [&'static str] {
        match self {
            Arq::Aarch64 => &[
                "-C",
                "relocation-model=pie",
                "-C",
                "link-arg=-pie",
                "-C",
                "link-arg=--no-dynamic-linker",
                "-C",
                "link-arg=-znotext",
            ],
            Arq::X86_64 => &["-C", "relocation-model=pie"],
        }
    }
}

/// A pasta do SDK.
pub struct Sdk {
    pub raiz: PathBuf,
    pub versao: String,
    /// A versão do Rust com que as bibliotecas foram compiladas.
    pub rust: String,
}

impl Sdk {
    /// A pasta da variável `UPAON_SDK`, ou a que tem o `bin/` deste
    /// programa.
    pub fn achar() -> Result<Sdk, String> {
        let raiz = match std::env::var_os("UPAON_SDK") {
            Some(p) => PathBuf::from(p),
            None => std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent()?.parent().map(Path::to_path_buf))
                .ok_or("não achei a pasta do SDK; use a variável UPAON_SDK")?,
        };
        Sdk::abrir(&raiz)
    }

    pub fn abrir(raiz: &Path) -> Result<Sdk, String> {
        let marca = raiz.join(MARCA);
        let texto = fs::read_to_string(&marca).map_err(|_| {
            format!(
                "{} não é a pasta do SDK do Upaon (falta o {MARCA}); use a variável UPAON_SDK",
                raiz.display()
            )
        })?;
        let blocos = texto::ler(&texto).map_err(|e| format!("{}: {e}", marca.display()))?;
        let campo = |nome: &str| {
            blocos[0]
                .texto(nome)
                .map(String::from)
                .ok_or(format!("{}: falta {nome}", marca.display()))
        };
        Ok(Sdk {
            raiz: raiz.to_path_buf(),
            versao: campo("versao")?,
            rust: campo("rust")?,
        })
    }

    /// As bibliotecas compiladas e o roteiro do ligador de uma arquitetura.
    pub fn bibliotecas(&self, arq: Arq) -> PathBuf {
        self.raiz.join("bibliotecas").join(arq.nome())
    }

    /// A biblioteca compilada `lib<crate>`: `liblibtela.rlib` ou
    /// `liblibupaon-<hash>.rlib`.
    fn biblioteca(&self, arq: Arq, crate_: &str) -> Result<PathBuf, String> {
        let pasta = self.bibliotecas(arq);
        let exato = format!("lib{crate_}.rlib");
        let com_hash = format!("lib{crate_}-");
        let mut achadas: Vec<PathBuf> = fs::read_dir(&pasta)
            .map_err(|e| format!("lendo {}: {e}", pasta.display()))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|c| {
                let nome = c.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                nome == exato || (nome.starts_with(&com_hash) && nome.ends_with(".rlib"))
            })
            .collect();
        achadas.sort();
        achadas.pop().ok_or(format!(
            "falta a biblioteca {crate_} em {}",
            pasta.display()
        ))
    }
}

/// O `upaon.toml` de um app.
#[derive(Debug, PartialEq)]
pub struct App {
    pub nome: String,
    pub versao: Versao,
    pub descricao: String,
    pub titulo: String,
    pub largura: u64,
    pub altura: u64,
    /// O que o app pode pedir à pessoa (Etapa 15), como `rede`.
    pub permissoes: Vec<String>,
}

/// As permissões que o Upaon conhece (veja `libtela::permissoes`).
pub const PERMISSOES: &[&str] = libupa::apps::PERMISSOES;

impl App {
    pub fn ler(texto_app: &str) -> Result<App, String> {
        let blocos = texto::ler(texto_app)?;
        let raiz = &blocos[0];
        let campo = |nome: &str| {
            raiz.texto(nome)
                .map(String::from)
                .ok_or(format!("falta {nome}"))
        };
        let nome = campo("nome")?;
        if !libupa::nome_valido(&nome) {
            return Err(format!(
                "nome inválido: {nome} (use letras minúsculas, números e hífens)"
            ));
        }
        let versao = Versao::ler(&campo("versao")?).ok_or("versão inválida (use 1.2.3)")?;
        let descricao = campo("descricao")?;
        let app = blocos
            .iter()
            .find(|b| b.nome == "app" && !b.lista)
            .ok_or("falta a seção [app]")?;
        let numero = |nome: &str, padrao: u64| -> Result<u64, String> {
            match app.valor(nome) {
                None => Ok(padrao),
                Some(v) => v
                    .numero()
                    .filter(|n| (120..=4096).contains(n))
                    .ok_or(format!("[app] {nome}: um número de 120 a 4096")),
            }
        };
        let mut permissoes = Vec::new();
        if let Some(valor) = app.valor("permissoes") {
            let lista = valor
                .lista()
                .ok_or("[app] permissoes: uma lista, como [\"rede\"]")?;
            for item in lista {
                let p = item
                    .texto()
                    .filter(|p| PERMISSOES.contains(p))
                    .ok_or(format!(
                        "[app] permissoes: o Upaon conhece {}",
                        PERMISSOES.join(", ")
                    ))?;
                if !permissoes.iter().any(|q| q == p) {
                    permissoes.push(p.to_string());
                }
            }
        }
        Ok(App {
            permissoes,
            titulo: app.texto("titulo").unwrap_or(&nome).to_string(),
            largura: numero("largura", 480)?,
            altura: numero("altura", 360)?,
            nome,
            versao,
            descricao,
        })
    }

    pub fn da_pasta(pasta: &Path) -> Result<App, String> {
        let caminho = pasta.join("upaon.toml");
        let lido = fs::read_to_string(&caminho).map_err(|_| {
            format!(
                "não achei o {} (rode o upaon-sdk na pasta do app)",
                caminho.display()
            )
        })?;
        App::ler(&lido).map_err(|e| format!("{}: {e}", caminho.display()))
    }

    /// A entrada do app no Início, como o `vitral` lê em
    /// `/sistema/atual/dados/apps/<nome>.toml`.
    pub fn entrada_do_inicio(&self) -> String {
        let mut entrada = format!(
            "[[app]]\nnome = {}\nprograma = {}\nlargura = {}\naltura = {}\n",
            texto::aspas(&self.titulo),
            texto::aspas(&self.nome),
            self.largura,
            self.altura
        );
        if !self.permissoes.is_empty() {
            let lista: Vec<String> = self.permissoes.iter().map(|p| texto::aspas(p)).collect();
            entrada += &format!("permissoes = [{}]\n", lista.join(", "));
        }
        entrada
    }
}

/// Os arquivos do modelo, com `@nome@` e `@titulo@` no lugar do nome e do
/// título do app.
const MODELO: &[(&str, &str)] = &[
    ("Cargo.toml", include_str!("modelo/Cargo.toml")),
    ("upaon.toml", include_str!("modelo/upaon.toml")),
    ("src/main.rs", include_str!("modelo/main.rs")),
    (".gitignore", include_str!("modelo/gitignore")),
];

/// Cria o app em `pasta` (que não pode existir) e devolve o nome dele.
pub fn novo(sdk: &Sdk, pasta: &Path, titulo: Option<&str>) -> Result<String, String> {
    let nome = pasta
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("o nome da pasta é o nome do app")?
        .to_string();
    if !libupa::nome_valido(&nome) {
        return Err(format!(
            "nome inválido: {nome} (use letras minúsculas, números e hífens)"
        ));
    }
    if pasta.exists() {
        return Err(format!("{} já existe", pasta.display()));
    }
    let titulo = titulo.map(String::from).unwrap_or_else(|| titulo_de(&nome));
    for (caminho, conteudo) in MODELO {
        let destino = pasta.join(caminho);
        if let Some(pai) = destino.parent() {
            fs::create_dir_all(pai).map_err(|e| format!("criando {}: {e}", pai.display()))?;
        }
        let texto = conteudo
            .replace("@nome@", &nome)
            .replace("@titulo@", &titulo.replace('"', "'"));
        fs::write(&destino, texto).map_err(|e| format!("gravando {}: {e}", destino.display()))?;
    }
    let alvos: Vec<String> = Arq::TODAS
        .iter()
        .map(|a| format!("\"{}\"", a.alvo()))
        .collect();
    let toolchain = format!(
        "# A versão do Rust das bibliotecas do SDK do Upaon {}.\n[toolchain]\nchannel = \"{}\"\nprofile = \"minimal\"\ntargets = [{}]\n",
        sdk.versao,
        sdk.rust,
        alvos.join(", ")
    );
    let destino = pasta.join("rust-toolchain.toml");
    fs::write(&destino, toolchain).map_err(|e| format!("gravando {}: {e}", destino.display()))?;
    Ok(nome)
}

/// "meu-app" vira "Meu app".
fn titulo_de(nome: &str) -> String {
    let texto = nome.replace('-', " ");
    let mut letras = texto.chars();
    match letras.next() {
        Some(primeira) => primeira.to_uppercase().chain(letras).collect(),
        None => String::new(),
    }
}

/// As opções do compilador para o app: as do Upaon, as bibliotecas do SDK
/// e o roteiro do ligador, separadas como o `CARGO_ENCODED_RUSTFLAGS` pede.
fn opcoes_do_compilador(sdk: &Sdk, arq: Arq) -> Result<String, String> {
    let pasta = sdk.bibliotecas(arq);
    let roteiro = pasta.join("programa.ld");
    if !roteiro.exists() {
        return Err(format!("falta {}", roteiro.display()));
    }
    let mut opcoes: Vec<String> = arq.opcoes().iter().map(|s| s.to_string()).collect();
    opcoes.push("-L".into());
    opcoes.push(format!("dependency={}", pasta.display()));
    for crate_ in ["libupaon", "libtela"] {
        opcoes.push("--extern".into());
        opcoes.push(format!(
            "{crate_}={}",
            sdk.biblioteca(arq, crate_)?.display()
        ));
    }
    opcoes.push("-C".into());
    opcoes.push(format!("link-arg=-T{}", roteiro.display()));
    Ok(opcoes.join("\x1f"))
}

/// Confere que o Rust da pasta do app é o das bibliotecas.
fn conferir_rust(sdk: &Sdk, app: &Path) -> Result<(), String> {
    let saida = Command::new("rustc")
        .arg("--version")
        .current_dir(app)
        .output()
        .map_err(|e| format!("rodando o rustc (o Rust está instalado?): {e}"))?;
    let versao = String::from_utf8_lossy(&saida.stdout);
    let numero = versao.split_whitespace().nth(1).unwrap_or_default();
    if numero != sdk.rust {
        return Err(format!(
            "o SDK pede o Rust {}, e a pasta do app usa o {numero}; confira o rust-toolchain.toml",
            sdk.rust
        ));
    }
    Ok(())
}

/// Compila o app e devolve o caminho do programa.
pub fn compilar(sdk: &Sdk, app: &Path, arq: Arq, release: bool) -> Result<PathBuf, String> {
    let dados = App::da_pasta(app)?;
    conferir_rust(sdk, app)?;
    let mut cmd = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cmd.current_dir(app)
        .args(["build", "--target", arq.alvo()])
        .env("CARGO_ENCODED_RUSTFLAGS", opcoes_do_compilador(sdk, arq)?)
        .env_remove("RUSTFLAGS")
        // O Rust das bibliotecas do SDK (o mesmo do rust-toolchain.toml do
        // app, conferido acima), também nas dependências do app: o cargo
        // roda o rustc delas em outras pastas, onde o rustup escolheria
        // outro Rust.
        .env("RUSTUP_TOOLCHAIN", &sdk.rust)
        .env_remove("RUSTC");
    if release {
        cmd.arg("--release");
    }
    let estado = cmd
        .status()
        .map_err(|e| format!("rodando o cargo (o Rust está instalado?): {e}"))?;
    if !estado.success() {
        return Err(format!("a compilação para {} falhou", arq.nome()));
    }
    let perfil = if release { "release" } else { "debug" };
    let programa = app
        .join("target")
        .join(arq.alvo())
        .join(perfil)
        .join(&dados.nome);
    if !programa.exists() {
        return Err(format!(
            "não achei {} (o [[bin]] do Cargo.toml tem o nome do upaon.toml?)",
            programa.display()
        ));
    }
    Ok(programa)
}

/// Compila em release, monta o `.upa` em `target/upaon/` e o repositório
/// do desenvolvedor em `target/upaon/repositorio/<arq>/`, assinado pela
/// chave dele.
pub fn empacotar(sdk: &Sdk, app: &Path, arq: Arq) -> Result<PathBuf, String> {
    let dados = App::da_pasta(app)?;
    let chave = Chave::do_desenvolvedor()?;
    let programa = compilar(sdk, app, arq, true)?;
    let bytes = fs::read(&programa).map_err(|e| format!("lendo {}: {e}", programa.display()))?;
    let bibliotecas = bibliotecas_do_app(sdk, app, &dados.nome)?;
    let upa = montar(&dados, arq, bytes, bibliotecas)?;
    let pasta = app.join("target").join("upaon");
    fs::create_dir_all(&pasta).map_err(|e| format!("criando {}: {e}", pasta.display()))?;
    let arquivo = format!("{}-{}-{}.upa", dados.nome, dados.versao, arq.nome());
    let destino = pasta.join(&arquivo);
    fs::write(&destino, &upa).map_err(|e| format!("gravando {}: {e}", destino.display()))?;
    let repositorio = pasta_do_repositorio(app, arq);
    if repositorio.exists() {
        fs::remove_dir_all(&repositorio)
            .map_err(|e| format!("limpando {}: {e}", repositorio.display()))?;
    }
    fs::create_dir_all(&repositorio)
        .map_err(|e| format!("criando {}: {e}", repositorio.display()))?;
    for (nome, conteudo) in repositorio_assinado(&dados, arq, &chave, &arquivo, upa)? {
        let caminho = repositorio.join(nome);
        fs::write(&caminho, conteudo)
            .map_err(|e| format!("gravando {}: {e}", caminho.display()))?;
    }
    Ok(destino)
}

/// O repositório do desenvolvedor de uma arquitetura.
pub fn pasta_do_repositorio(app: &Path, arq: Arq) -> PathBuf {
    app.join("target")
        .join("upaon")
        .join("repositorio")
        .join(arq.nome())
}

/// A chave do desenvolvedor: a semente do Ed25519 e o nome que vai na lista
/// de chaves.
pub struct Chave {
    pub nome: String,
    pub semente: [u8; 32],
    pub caminho: PathBuf,
}

impl Chave {
    /// A chave de `UPAON_SDK_CHAVE`, ou `~/.upaon-sdk/desenvolvedor.chave`,
    /// criada na primeira vez. O nome vem de `UPAON_SDK_NOME`, ou do nome
    /// do usuário do computador.
    pub fn do_desenvolvedor() -> Result<Chave, String> {
        let caminho = match std::env::var_os("UPAON_SDK_CHAVE") {
            Some(c) => PathBuf::from(c),
            None => pasta_pessoal()?.join("desenvolvedor.chave"),
        };
        let semente = upa_assinar::ler_ou_criar(&caminho)?;
        let nome = std::env::var("UPAON_SDK_NOME")
            .or_else(|_| std::env::var("USER"))
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default();
        let nome: String = nome
            .chars()
            .filter(|c| !c.is_control() && *c != '"')
            .take(64)
            .collect();
        Ok(Chave {
            nome: if nome.is_empty() {
                "desenvolvedor".into()
            } else {
                nome
            },
            semente,
            caminho,
        })
    }

    pub fn publica_hex(&self) -> String {
        libupa::hex(&upa_assinar::publica(&self.semente))
    }
}

/// `~/.upaon-sdk`, onde ficam a chave e os emuladores.
pub fn pasta_pessoal() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|casa| PathBuf::from(casa).join(".upaon-sdk"))
        .ok_or("não achei a pasta pessoal (HOME); use a variável UPAON_SDK_CHAVE".into())
}

/// Os arquivos do repositório do desenvolvedor: o `.upa`, a lista de chaves
/// (só a do desenvolvedor, assinada por ela mesma) e o índice assinado.
pub fn repositorio_assinado(
    app: &App,
    arq: Arq,
    chave: &Chave,
    arquivo: &str,
    upa: Vec<u8>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let publica = upa_assinar::publica(&chave.semente);
    let chaves = libupa::assinatura::texto_chaves(&[libupa::assinatura::Chave {
        nome: chave.nome.clone(),
        publica,
    }]);
    // O número do índice cresce a cada empacotar.
    let versao = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let indice = libupa::indice::Indice {
        versao,
        arquitetura: arq.nome().into(),
        pacotes: vec![libupa::indice::Entrada {
            nome: app.nome.clone(),
            versao: app.versao,
            arquivo: arquivo.into(),
            sha256: libupa::sha256(&upa),
            tamanho: upa.len() as u64,
            descricao: app.descricao.clone(),
            essencial: false,
            dependencias: Vec::new(),
            titulo: app.titulo.clone(),
            desenvolvedor: String::new(),
            permissoes: app.permissoes.clone(),
        }],
    };
    let indice = indice.texto();
    Ok(vec![
        (
            "chaves.sig".into(),
            upa_assinar::assinar(&chave.semente, chaves.as_bytes()).into_bytes(),
        ),
        ("chaves.toml".into(), chaves.into_bytes()),
        (
            "indice.sig".into(),
            upa_assinar::assinar(&chave.semente, indice.as_bytes()).into_bytes(),
        ),
        ("indice.toml".into(), indice.into_bytes()),
        (arquivo.into(), upa),
    ])
}

/// As bibliotecas compiladas dentro do app, com a versão (Etapa 15, seção
/// 4.7 do plano): as do `Cargo.lock` do app (menos o próprio app) e as do
/// SDK (`libupaon` e `libtela`, com a versão do SDK). Vão para o
/// `MANIFESTO.toml`, e o `upa` as cruza com a lista de falhas conhecidas.
pub fn bibliotecas_do_app(
    sdk: &Sdk,
    app: &Path,
    nome: &str,
) -> Result<Vec<(String, String)>, String> {
    let lock = app.join("Cargo.lock");
    let texto = match fs::read_to_string(&lock) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("lendo {}: {e}", lock.display())),
    };
    let mut lista = bibliotecas_do_cargo_lock(&texto, nome);
    for sua in ["libupaon", "libtela"] {
        if !lista.iter().any(|(n, _)| n == sua) {
            lista.push((sua.into(), sdk.versao.clone()));
        }
    }
    lista.sort();
    Ok(lista)
}

/// Os pacotes de um `Cargo.lock` (nome e versão), menos o do app.
pub fn bibliotecas_do_cargo_lock(texto: &str, app: &str) -> Vec<(String, String)> {
    let mut lista: Vec<(String, String)> = Vec::new();
    let mut atual: (Option<String>, Option<String>) = (None, None);
    let mut guardar = |atual: &mut (Option<String>, Option<String>)| {
        if let (Some(nome), Some(versao)) = (atual.0.take(), atual.1.take())
            && nome != app
            && libupa::manifesto::nome_de_biblioteca_valido(&nome)
            && libupa::manifesto::versao_de_biblioteca_valida(&versao)
            && !lista.contains(&(nome.clone(), versao.clone()))
        {
            lista.push((nome, versao));
        }
    };
    for linha in texto.lines() {
        let linha = linha.trim();
        if linha == "[[package]]" {
            guardar(&mut atual);
            continue;
        }
        let Some((chave, valor)) = linha.split_once('=') else {
            continue;
        };
        let valor = valor.trim().trim_matches('"').to_string();
        match chave.trim() {
            "name" => atual.0 = Some(valor),
            "version" => atual.1 = Some(valor),
            _ => {}
        }
    }
    guardar(&mut atual);
    lista
}

/// O `.upa` do app: o programa em `bin/`, a entrada do Início e, no
/// manifesto, as bibliotecas compiladas dentro.
pub fn montar(
    app: &App,
    arq: Arq,
    programa: Vec<u8>,
    bibliotecas: Vec<(String, String)>,
) -> Result<Vec<u8>, String> {
    let bin = format!("bin/{}", app.nome);
    let inicio = format!("dados/apps/{}.toml", app.nome);
    let dados = |caminho: &str, modo| Arquivo {
        caminho: caminho.into(),
        conteudo: Conteudo::Dados {
            sha256: String::new(),
            modo,
        },
    };
    let manifesto = Manifesto {
        nome: app.nome.clone(),
        versao: app.versao,
        arquitetura: arq.nome().into(),
        descricao: app.descricao.clone(),
        essencial: false,
        dependencias: Vec::new(),
        bibliotecas,
        // O programa leva a marca de app de fora (`APP`, 0o2000): o Upaon
        // só o deixa usar o que a pessoa deu.
        arquivos: vec![dados(&bin, 0o2755), dados(&inicio, 0o644)],
    };
    libupa::pacote::montar(
        &manifesto,
        &[
            (bin, programa),
            (inicio, app.entrada_do_inicio().into_bytes()),
        ],
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    const UPAON: &str = "nome = \"meu-app\"\nversao = \"0.3.1\"\ndescricao = \"Um teste\"\n\n[app]\ntitulo = \"Meu App\"\nlargura = 640\n";

    #[test]
    fn le_o_upaon_toml() {
        let app = App::ler(UPAON).unwrap();
        assert_eq!(app.nome, "meu-app");
        assert_eq!(app.versao.to_string(), "0.3.1");
        assert_eq!((app.largura, app.altura), (640, 360));
        assert!(App::ler(&UPAON.replace("meu-app", "Meu App")).is_err());
        assert!(App::ler(&UPAON.replace("640", "20")).is_err());
        assert!(App::ler("nome = \"a\"\nversao = \"1.0.0\"\ndescricao = \"x\"\n").is_err());
    }

    #[test]
    fn o_modelo_vira_um_upaon_toml_valido() {
        let texto = MODELO[1]
            .1
            .replace("@nome@", "ola")
            .replace("@titulo@", "Olá");
        let app = App::ler(&texto).unwrap();
        assert_eq!((app.nome.as_str(), app.titulo.as_str()), ("ola", "Olá"));
    }

    #[test]
    fn o_pacote_tem_o_programa_e_a_entrada_do_inicio() {
        let app = App::ler(UPAON).unwrap();
        let bibliotecas = vec![("libtela".to_string(), "0.15.0".to_string())];
        let upa = montar(&app, Arq::X86_64, b"\x7fELF".to_vec(), bibliotecas.clone()).unwrap();
        let pacote = libupa::pacote::abrir(&upa).unwrap();
        assert_eq!(pacote.manifesto.nome, "meu-app");
        assert_eq!(pacote.manifesto.bibliotecas, bibliotecas);
        assert_eq!(pacote.manifesto.arquitetura, "x86_64");
        let inicio = app.entrada_do_inicio();
        assert!(inicio.contains("nome = \"Meu App\"") && inicio.contains("programa = \"meu-app\""));
        assert!(!inicio.contains("permissoes"));
        let bin = &pacote.manifesto.arquivos[0];
        assert!(matches!(bin.conteudo, Conteudo::Dados { modo: 0o2755, .. }));
    }

    #[test]
    fn as_permissoes_vao_para_a_entrada_do_inicio() {
        let com = UPAON.replace(
            "largura = 640",
            "largura = 640\npermissoes = [\"rede\", \"rede\"]",
        );
        let app = App::ler(&com).unwrap();
        assert_eq!(app.permissoes, ["rede"]);
        assert!(
            app.entrada_do_inicio()
                .contains("permissoes = [\"rede\"]\n")
        );
        let errada = UPAON.replace("largura = 640", "largura = 640\npermissoes = [\"camera\"]");
        assert!(App::ler(&errada).unwrap_err().contains("rede"));
    }

    #[test]
    fn o_repositorio_do_desenvolvedor_confere() {
        let app = App::ler(UPAON).unwrap();
        let chave = Chave {
            nome: "maria".into(),
            semente: [7; 32],
            caminho: PathBuf::new(),
        };
        let upa = montar(&app, Arq::Aarch64, b"\x7fELF".to_vec(), Vec::new()).unwrap();
        let arquivos =
            repositorio_assinado(&app, Arq::Aarch64, &chave, "meu-app.upa", upa).unwrap();
        let texto = |nome: &str| {
            String::from_utf8(arquivos.iter().find(|(n, _)| n == nome).unwrap().1.clone()).unwrap()
        };
        let conferir = |semente: &[u8; 32]| {
            libupa::assinatura::conferir_repositorio(
                &upa_assinar::publica(semente),
                &texto("chaves.toml"),
                &texto("chaves.sig"),
                &texto("indice.toml"),
                &texto("indice.sig"),
            )
        };
        let indice = conferir(&[7; 32]).unwrap();
        assert_eq!(indice.pacotes[0].nome, "meu-app");
        assert_eq!(indice.arquitetura, "aarch64");
        // Outra chave não confere.
        assert!(conferir(&[8; 32]).is_err());
    }

    #[test]
    fn as_bibliotecas_do_cargo_lock() {
        let lock = "version = 4\n\n[[package]]\nname = \"meu-app\"\nversion = \"0.1.0\"\ndependencies = [\n \"exemplo\",\n]\n\n[[package]]\nname = \"exemplo\"\nversion = \"0.1.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"serde_json\"\nversion = \"1.0.1-beta.1\"\n";
        assert_eq!(
            bibliotecas_do_cargo_lock(lock, "meu-app"),
            [
                ("exemplo".to_string(), "0.1.0".to_string()),
                ("serde_json".to_string(), "1.0.1-beta.1".to_string())
            ]
        );
    }

    #[test]
    fn titulos() {
        assert_eq!(titulo_de("meu-app"), "Meu app");
        assert_eq!(titulo_de("ola"), "Ola");
    }
}
