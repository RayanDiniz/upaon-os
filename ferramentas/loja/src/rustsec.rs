//! A lista de falhas conhecidas a partir do banco do RustSec (o mesmo do
//! `cargo audit`): `upaon-loja falhas-do-rustsec <advisory-db> <saida>`.
//!
//! Cada aviso do banco (`crates/<biblioteca>/RUSTSEC-*.md`) começa com um
//! bloco TOML: `[advisory]` (id, package, cvss, informational, withdrawn)
//! e `[versions]` (patched e unaffected). A gravidade vem da nota CVSS 3:
//! 9 ou mais é crítica, de 7 a 9 é grave, abaixo de 7 é leve; um aviso de
//! falha sem nota conta como grave, e um aviso só informativo (`unsound`)
//! como leve. Os avisos de biblioteca sem manutenção e os retirados ficam
//! de fora. O RustSec não diz se a falha já está sendo explorada: isso
//! (`explorada = true`) entra à mão, pela ZinidTech.

use std::fs;
use std::path::Path;

use libupa::falhas::{Falha, Falhas, Gravidade};
use libupa::texto;
use libupa::versao::{Requisito, Versao};

/// Lê todos os avisos da pasta do banco e monta a lista com o número
/// `versao`. Devolve a lista e quantos avisos não deu para ler.
pub fn ler_banco(banco: &Path, versao: u64) -> Result<(Falhas, usize), String> {
    let crates = banco.join("crates");
    let mut arquivos = Vec::new();
    let pastas = fs::read_dir(&crates).map_err(|e| format!("lendo {}: {e}", crates.display()))?;
    for pasta in pastas.filter_map(Result::ok) {
        for aviso in fs::read_dir(pasta.path())
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            let caminho = aviso.path();
            if caminho.extension().is_some_and(|e| e == "md") {
                arquivos.push(caminho);
            }
        }
    }
    arquivos.sort();
    let mut lista = Vec::new();
    let mut ruins = 0;
    for caminho in arquivos {
        let texto = fs::read_to_string(&caminho)
            .map_err(|e| format!("lendo {}: {e}", caminho.display()))?;
        match ler_aviso(&texto) {
            Ok(Some(f)) => lista.push(f),
            Ok(None) => {}
            Err(_) => ruins += 1,
        }
    }
    Ok((Falhas { versao, lista }, ruins))
}

/// Um aviso do banco. `None` para um aviso que fica de fora.
pub fn ler_aviso(texto: &str) -> Result<Option<Falha>, String> {
    let inicio = texto
        .find("```toml")
        .ok_or("o aviso não tem o bloco toml")?;
    let resto = &texto[inicio + "```toml".len()..];
    let fim = resto.find("```").ok_or("o bloco toml não fecha")?;
    let blocos = texto::ler(&juntar_listas(&resto[..fim]))?;
    let secao = |nome: &str| blocos.iter().find(|b| b.nome == nome && !b.lista);
    let aviso = secao("advisory").ok_or("falta [advisory]")?;
    if aviso.valor("withdrawn").is_some() {
        return Ok(None);
    }
    let informativo = aviso.texto("informational");
    if informativo.is_some_and(|i| i != "unsound") {
        return Ok(None);
    }
    let id = aviso.texto("id").ok_or("falta id")?.to_string();
    let biblioteca = aviso.texto("package").ok_or("falta package")?.to_string();
    if !libupa::manifesto::nome_de_biblioteca_valido(&biblioteca) {
        return Err(format!("{id}: nome de biblioteca estranho"));
    }
    let gravidade = if informativo.is_some() {
        Gravidade::Leve
    } else {
        match aviso.texto("cvss").and_then(nota_cvss) {
            Some(n) if n >= 9.0 => Gravidade::Critica,
            Some(n) if n >= 7.0 => Gravidade::Grave,
            Some(_) => Gravidade::Leve,
            None => Gravidade::Grave,
        }
    };
    let versoes = secao("versions");
    let lista = |campo: &str| -> Result<Vec<Requisito>, String> {
        let Some(valor) = versoes.and_then(|b| b.valor(campo)) else {
            return Ok(Vec::new());
        };
        valor
            .lista()
            .ok_or_else(|| format!("{id}: {campo} devia ser uma lista"))?
            .iter()
            .map(|v| {
                v.texto()
                    .and_then(requisito)
                    .ok_or_else(|| format!("{id}: versão que não entendo em {campo}"))
            })
            .collect()
    };
    let titulo = texto[inicio + "```toml".len() + fim + 3..]
        .lines()
        .find_map(|l| l.trim().strip_prefix("# "))
        .unwrap_or("")
        .trim()
        .to_string();
    Ok(Some(Falha {
        corrigidas: lista("patched")?,
        sem_falha: lista("unaffected")?,
        id,
        biblioteca,
        titulo,
        gravidade,
        explorada: false,
        alcanca: Vec::new(),
    }))
}

/// Junta numa linha as listas que o banco escreve em várias linhas (o
/// leitor do `upa` só lê listas de uma linha).
fn juntar_listas(texto: &str) -> String {
    let mut saida = String::new();
    let mut aberta = 0i32;
    for linha in texto.lines() {
        let sem_comentario = sem_comentario(linha);
        let mut dentro_de_aspas = false;
        for c in sem_comentario.chars() {
            match c {
                '"' => dentro_de_aspas = !dentro_de_aspas,
                '[' if !dentro_de_aspas && aberta > 0 => aberta += 1,
                '[' if !dentro_de_aspas && sem_comentario.contains('=') => aberta += 1,
                ']' if !dentro_de_aspas && aberta > 0 => aberta -= 1,
                _ => {}
            }
        }
        saida.push_str(sem_comentario.trim_end());
        if aberta > 0 {
            saida.push(' ');
        } else {
            saida.push('\n');
        }
    }
    saida.replace(", ]", "]").replace(",]", "]")
}

/// A linha sem o comentário: o `#` fora das aspas (um endereço pode ter
/// `#` dentro delas).
fn sem_comentario(linha: &str) -> &str {
    let mut dentro_de_aspas = false;
    let mut escapado = false;
    for (i, c) in linha.char_indices() {
        match c {
            '\\' if dentro_de_aspas => escapado = !escapado,
            '"' if !escapado => dentro_de_aspas = !dentro_de_aspas,
            '#' if !dentro_de_aspas => return &linha[..i],
            _ => escapado = false,
        }
        if c != '\\' {
            escapado = false;
        }
    }
    linha
}

/// Um requisito de versão do RustSec, como `>= 1.2.3, < 1.3`, `^0.21.8` ou
/// `~1.2`, no formato do `upa`. Versões de teste (`-alpha`) valem pela base.
fn requisito(texto: &str) -> Option<Requisito> {
    let mut partes = Vec::new();
    for parte in texto.split(',') {
        let parte = parte.trim();
        let versao = |v: &str| -> Option<Versao> {
            Versao::ler(v.trim().split(['-', '+']).next().unwrap_or(""))
        };
        if let Some(v) = parte.strip_prefix('^') {
            let base = versao(v)?;
            let teto = if base.maior > 0 {
                Versao {
                    maior: base.maior + 1,
                    menor: 0,
                    correcao: 0,
                }
            } else if base.menor > 0 {
                Versao {
                    maior: 0,
                    menor: base.menor + 1,
                    correcao: 0,
                }
            } else {
                Versao {
                    maior: 0,
                    menor: 0,
                    correcao: base.correcao + 1,
                }
            };
            partes.push(format!(">={base}"));
            partes.push(format!("<{teto}"));
        } else if let Some(v) = parte.strip_prefix('~') {
            let base = versao(v)?;
            partes.push(format!(">={base}"));
            partes.push(format!("<{}.{}.0", base.maior, base.menor + 1));
        } else {
            let (op, v) = [">=", "<=", ">", "<", "="]
                .iter()
                .find_map(|op| parte.strip_prefix(op).map(|v| (*op, v)))
                .unwrap_or(("=", parte));
            partes.push(format!("{op}{}", versao(v)?));
        }
    }
    Requisito::ler(&partes.join(", "))
}

/// A nota base de um vetor CVSS 3.0 ou 3.1 (`CVSS:3.1/AV:N/AC:L/...`).
pub fn nota_cvss(vetor: &str) -> Option<f64> {
    let mut v = std::collections::BTreeMap::new();
    let mut partes = vetor.split('/');
    if !partes.next()?.starts_with("CVSS:3") {
        return None;
    }
    for parte in partes {
        let (chave, valor) = parte.split_once(':')?;
        v.insert(chave, valor);
    }
    let mudou = *v.get("S")? == "C";
    let av = match *v.get("AV")? {
        "N" => 0.85,
        "A" => 0.62,
        "L" => 0.55,
        "P" => 0.2,
        _ => return None,
    };
    let ac = match *v.get("AC")? {
        "L" => 0.77,
        "H" => 0.44,
        _ => return None,
    };
    let pr = match (*v.get("PR")?, mudou) {
        ("N", _) => 0.85,
        ("L", false) => 0.62,
        ("L", true) => 0.68,
        ("H", false) => 0.27,
        ("H", true) => 0.5,
        _ => return None,
    };
    let ui = match *v.get("UI")? {
        "N" => 0.85,
        "R" => 0.62,
        _ => return None,
    };
    let cia = |c: &str| -> Option<f64> {
        match *v.get(c)? {
            "H" => Some(0.56),
            "L" => Some(0.22),
            "N" => Some(0.0),
            _ => None,
        }
    };
    let iss = 1.0 - (1.0 - cia("C")?) * (1.0 - cia("I")?) * (1.0 - cia("A")?);
    let impacto = if mudou {
        7.52 * (iss - 0.029) - 3.25 * (iss - 0.02).powi(15)
    } else {
        6.42 * iss
    };
    if impacto <= 0.0 {
        return Some(0.0);
    }
    let exploracao = 8.22 * av * ac * pr * ui;
    let base = if mudou {
        (1.08 * (impacto + exploracao)).min(10.0)
    } else {
        (impacto + exploracao).min(10.0)
    };
    Some(arredondar_para_cima(base))
}

/// O arredondamento do CVSS 3.1: para cima, na primeira casa.
fn arredondar_para_cima(n: f64) -> f64 {
    let inteiro = (n * 100_000.0).round() as i64;
    if inteiro % 10_000 == 0 {
        inteiro as f64 / 100_000.0
    } else {
        ((inteiro / 10_000) + 1) as f64 / 10.0
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const AVISO: &str = r#"```toml
[advisory]
id = "RUSTSEC-2023-0001"
package = "tokio"
date = "2023-01-04"
categories = ["memory-corruption"]
aliases = [
    "CVE-2023-22466",
    "GHSA-7rrj-xr53-82p7",
]
cvss = "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"

[affected]
os = ["windows"]

[versions]
patched = [
    ">= 1.18.4, < 1.19.0",
    "~1.20.3",
    ">= 1.23.1",
]
unaffected = ["< 1.7.0"]
```

# reject_remote_clients configuration may get dropped

Texto do aviso.
"#;

    #[test]
    fn le_um_aviso_do_banco() {
        let f = ler_aviso(AVISO).unwrap().unwrap();
        assert_eq!(f.id, "RUSTSEC-2023-0001");
        assert_eq!(f.biblioteca, "tokio");
        assert_eq!(f.gravidade, Gravidade::Critica);
        assert_eq!(
            f.titulo,
            "reject_remote_clients configuration may get dropped"
        );
        for (versao, tem) in [
            ("1.6.0", false),
            ("1.18.3", true),
            ("1.18.4", false),
            ("1.19.0", true),
            ("1.20.5", false),
            ("1.22.0", true),
            ("1.23.0", true),
            ("1.23.1", false),
        ] {
            assert_eq!(f.alcanca_versao("tokio", versao), tem, "{versao}");
        }
        // A lista volta no formato do upa.
        let lista = Falhas {
            versao: 1,
            lista: vec![f],
        };
        assert_eq!(Falhas::ler(&lista.texto()).unwrap(), lista);
    }

    #[test]
    fn fica_de_fora_o_que_nao_e_falha() {
        let sem_manutencao = AVISO.replace("cvss = ", "informational = \"unmaintained\"\ncvss = ");
        assert_eq!(ler_aviso(&sem_manutencao).unwrap(), None);
        let retirado = AVISO.replace("cvss = ", "withdrawn = \"2023-02-01\"\ncvss = ");
        assert_eq!(ler_aviso(&retirado).unwrap(), None);
        let unsound = AVISO.replace("cvss = ", "informational = \"unsound\"\ncvss = ");
        assert_eq!(
            ler_aviso(&unsound).unwrap().unwrap().gravidade,
            Gravidade::Leve
        );
    }

    #[test]
    fn o_chapeu_do_cargo() {
        let r = requisito("^0.21.8").unwrap();
        let v = |t: &str| Versao::ler(t).unwrap();
        assert!(r.aceita(&v("0.21.9")) && !r.aceita(&v("0.22.0")) && !r.aceita(&v("0.21.7")));
        let r = requisito("^1.2.3").unwrap();
        assert!(r.aceita(&v("1.9.0")) && !r.aceita(&v("2.0.0")));
    }

    #[test]
    fn notas_cvss() {
        assert_eq!(
            nota_cvss("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"),
            Some(9.8)
        );
        assert_eq!(
            nota_cvss("CVSS:3.1/AV:N/AC:H/PR:N/UI:N/S:U/C:N/I:N/A:H"),
            Some(5.9)
        );
        assert_eq!(
            nota_cvss("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:C/C:H/I:H/A:H"),
            Some(10.0)
        );
        assert_eq!(
            nota_cvss("CVSS:3.0/AV:L/AC:L/PR:L/UI:N/S:U/C:H/I:N/A:N"),
            Some(5.5)
        );
        assert_eq!(nota_cvss("CVSS:2.0/AV:N"), None);
    }
}
