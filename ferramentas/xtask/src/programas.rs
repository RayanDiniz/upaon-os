//! Compila os programas do sistema e monta o initrd (`initrd.tar`), que o
//! Limine carrega na memória junto com o núcleo.
//!
//! Dentro do initrd:
//!
//! - `bin/<programa>`: os programas, que o núcleo mostra em
//!   `/sistema/atual/bin`;
//! - `bin/<comando>`: um link para `bin/base` para cada comando do `base`;
//! - `raiz/<caminho>`: arquivos de `imagem/raiz/`, que o núcleo copia para
//!   os arquivos em memória no começo (por exemplo, `/config/farol`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::arq::Arq;
use crate::caminhos;
use crate::comandos::{cargo, executar};
use crate::tar::{self, Entrada};

/// Programas que vão para o initrd, na pasta `bin/`. Cada um é um pacote do
/// workspace em `sistema/<nome>`.
pub const PROGRAMAS: &[&str] = &[
    "farol",
    "mare",
    "base",
    "diario",
    "editar",
    "cais",
    "login",
    "elevar",
    "senha",
    "contas",
    "upa",
    "ola",
    "contar",
    "provas",
    "vitral",
    "entrada",
    "calculadora",
    "terminal",
    "configuracoes",
    "loja",
    "instalar",
    "instalador",
    "som",
];

/// Programas da raiz com a marca de rodar como dono (`COMO_DONO`): o núcleo
/// os roda com o usuário efetivo raiz, porque mexem em `/config/senhas`.
pub const COMO_DONO: &[&str] = &["elevar", "senha"];

/// As permissões de um programa em `bin/`.
pub fn modo_do_programa(programa: &str) -> u32 {
    if COMO_DONO.contains(&programa) {
        0o4755
    } else {
        0o755
    }
}

/// Compila os programas para a arquitetura e devolve a pasta onde eles
/// ficam. Sem as informações de depuração (o `base` cai de 4,7 MiB para
/// meio): os programas vão para o initrd e para os pacotes. O `upa` leva a
/// chave raiz pública dos repositórios (ver `pacotes.rs`).
pub fn compilar(arq: Arq, release: bool) -> Result<PathBuf, String> {
    let chave_raiz = crate::pacotes::chave_raiz_publica()?;
    let mut cmd = cargo();
    cmd.args(["build", "--target", arq.alvo_nucleo()]);
    for programa in PROGRAMAS {
        cmd.args(["--package", programa]);
    }
    if release {
        cmd.arg("--release");
    }
    for perfil in ["DEV", "RELEASE"] {
        cmd.env(format!("CARGO_PROFILE_{perfil}_DEBUG"), "0");
        cmd.env(format!("CARGO_PROFILE_{perfil}_STRIP"), "debuginfo");
    }
    cmd.env("UPAON_CHAVE_RAIZ", chave_raiz);
    executar(&mut cmd)?;
    Ok(pasta_compilados(arq, release))
}

/// Onde o `cargo` deixa os programas compilados.
pub fn pasta_compilados(arq: Arq, release: bool) -> PathBuf {
    let perfil = if release { "release" } else { "debug" };
    caminhos::raiz()
        .join("target")
        .join(arq.alvo_nucleo())
        .join(perfil)
}

/// Arquivos da raiz que só a raiz lê.
const SO_DA_RAIZ: &[&str] = &["config/senhas"];

/// Compila os programas para a arquitetura e monta o initrd. Devolve o
/// caminho do `initrd-<arq>.tar`.
pub fn gerar_initrd(arq: Arq, release: bool) -> Result<PathBuf, String> {
    let pasta = compilar(arq, release)?;
    let mut arquivos = Vec::new();
    for programa in PROGRAMAS {
        let caminho = pasta.join(programa);
        let dados = fs::read(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
        arquivos.push(Entrada::Arquivo(
            format!("bin/{programa}"),
            dados,
            modo_do_programa(programa),
        ));
    }
    for comando in comandos_do_base()? {
        if PROGRAMAS.contains(&comando.as_str()) {
            return Err(format!(
                "o comando {comando} do base tem o nome de um programa"
            ));
        }
        arquivos.push(Entrada::Link(format!("bin/{comando}"), "bin/base".into()));
    }
    let raiz = caminhos::raiz().join("imagem").join("raiz");
    juntar_raiz(&raiz, &raiz, &mut arquivos)?;
    // Os pacotes só de dados (as fontes) também vão na imagem, em
    // `/sistema/atual/dados`, para a sessão de teste e o instalador.
    for (caminho, dados) in crate::pacotes::arquivos_de_dados()? {
        arquivos.push(Entrada::Arquivo(
            format!("raiz/sistema/atual/{caminho}"),
            dados,
            0o644,
        ));
    }
    // Só a imagem de desenvolvimento confia na autoridade do teste do HTTPS.
    if !release && let Some(ac) = crate::certificados::autoridade_de_teste()? {
        arquivos.push(Entrada::Arquivo(
            "raiz/config/certificados/teste.pem".into(),
            ac,
            0o644,
        ));
    }
    // A imagem publicada já aponta para o repositório do site.
    if crate::publicar::publicando() {
        arquivos.push(Entrada::Arquivo(
            "raiz/config/upa/repositorio.toml".into(),
            crate::publicar::repositorio_toml().into_bytes(),
            0o644,
        ));
    }
    let initrd = caminhos::saida().join(format!("initrd-{arq}.tar"));
    fs::create_dir_all(caminhos::saida()).map_err(|e| format!("criando a pasta de saída: {e}"))?;
    fs::write(&initrd, tar::montar(&arquivos)?)
        .map_err(|e| format!("gravando {}: {e}", initrd.display()))?;
    Ok(initrd)
}

/// Os nomes das tabelas `COMANDOS` e `ATALHOS` do `base` (os comandos em
/// português e os nomes do Unix), lidos do código, para a lista ficar num
/// lugar só.
pub fn comandos_do_base() -> Result<Vec<String>, String> {
    let caminho = caminhos::raiz().join("sistema/base/src/main.rs");
    let codigo =
        fs::read_to_string(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
    let mut nomes = Vec::new();
    for tabela in ["COMANDOS", "ATALHOS"] {
        let lidos = ler_tabela(&codigo, tabela);
        if lidos.is_empty() {
            return Err(format!(
                "não achei a tabela {tabela} em {}",
                caminho.display()
            ));
        }
        nomes.extend(lidos);
    }
    Ok(nomes)
}

/// O primeiro texto entre aspas de cada item da tabela `const <tabela>`.
fn ler_tabela(codigo: &str, tabela: &str) -> Vec<String> {
    let comeco = format!("const {tabela}:");
    // Cada item é `("nome", função, "ajuda")`; o rustfmt às vezes quebra o
    // item em várias linhas, com o nome na linha depois do `(`.
    let mut comandos = Vec::new();
    let mut abriu = false;
    for linha in codigo
        .lines()
        .skip_while(|l| !l.starts_with(&comeco))
        .skip(1)
        .take_while(|l| !l.starts_with("];"))
        .map(str::trim)
    {
        let resto = if abriu {
            abriu = false;
            linha
        } else if linha == "(" {
            abriu = true;
            continue;
        } else {
            match linha.strip_prefix('(') {
                Some(resto) => resto,
                None => continue,
            }
        };
        if let Some(nome) = resto.strip_prefix('"').and_then(|r| r.split('"').next()) {
            comandos.push(nome.to_string());
        }
    }
    comandos
}

/// Junta os arquivos de `imagem/raiz/` como `raiz/<caminho>`, em ordem.
fn juntar_raiz(raiz: &Path, pasta: &Path, arquivos: &mut Vec<Entrada>) -> Result<(), String> {
    let Ok(lidas) = fs::read_dir(pasta) else {
        return Ok(());
    };
    let mut entradas: Vec<_> = lidas.filter_map(Result::ok).map(|e| e.path()).collect();
    entradas.sort();
    for caminho in entradas {
        if caminho.is_dir() {
            juntar_raiz(raiz, &caminho, arquivos)?;
        } else {
            let relativo = caminho.strip_prefix(raiz).map_err(|e| e.to_string())?;
            let nome = relativo
                .to_str()
                .ok_or_else(|| format!("nome estranho: {}", caminho.display()))?
                .replace('\\', "/");
            let dados =
                fs::read(&caminho).map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
            let modo = if SO_DA_RAIZ.contains(&nome.as_str()) {
                0o600
            } else {
                0o644
            };
            arquivos.push(Entrada::Arquivo(format!("raiz/{nome}"), dados, modo));
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_a_tabela_do_base() {
        let codigo = "x\nconst COMANDOS: &[(&str, Comando, &str)] = &[\n    (\"cat\", a::cat, \"mostra\"),\n    (\n        \"ls\",\n        a::ls,\n        \"lista\",\n    ),\n    (\"ps\", a::ps, \"processos\"),\n];\n";
        assert_eq!(ler_tabela(codigo, "COMANDOS"), ["cat", "ls", "ps"]);
        assert!(ler_tabela(codigo, "ATALHOS").is_empty());
    }

    #[test]
    fn acha_os_comandos_de_verdade() {
        let comandos = comandos_do_base().unwrap();
        for c in [
            "lista", "mostra", "diz", "procs", "fecha", "busca", "ls", "cat", "ps", "grep",
        ] {
            assert!(comandos.iter().any(|x| x == c), "falta {c}");
        }
        let mut unicos = comandos.clone();
        unicos.sort();
        unicos.dedup();
        assert_eq!(unicos.len(), comandos.len(), "nome repetido no base");
    }

    #[test]
    fn cada_atalho_leva_a_um_comando() {
        let codigo = fs::read_to_string(caminhos::raiz().join("sistema/base/src/main.rs")).unwrap();
        let comandos = ler_tabela(&codigo, "COMANDOS");
        let linhas = codigo
            .lines()
            .skip_while(|l| !l.starts_with("const ATALHOS:"))
            .take_while(|l| !l.starts_with("];"));
        for linha in linhas.filter(|l| l.trim().starts_with("(\"")) {
            let alvo = linha.split('"').nth(3).unwrap();
            assert!(
                comandos.iter().any(|c| c == alvo),
                "o atalho em {linha:?} leva a nada"
            );
        }
    }
}
