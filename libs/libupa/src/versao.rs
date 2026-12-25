//! Versões no formato semver (`maior.menor.correção`) e requisitos de
//! versão das dependências, como `>=0.3, <0.4`.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Versao {
    pub maior: u32,
    pub menor: u32,
    pub correcao: u32,
}

impl Versao {
    /// Lê `1.2.3`. Aceita também `1.2` e `1` (o que falta é zero), para os
    /// requisitos.
    pub fn ler(texto: &str) -> Option<Versao> {
        let mut partes = texto.trim().split('.');
        let mut numero = || -> Option<u32> {
            match partes.next() {
                None => Some(0),
                Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => p.parse().ok(),
                Some(_) => None,
            }
        };
        let v = Versao {
            maior: numero()?,
            menor: numero()?,
            correcao: numero()?,
        };
        partes.next().is_none().then_some(v)
    }
}

impl fmt::Display for Versao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.maior, self.menor, self.correcao)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operador {
    Maior,
    MaiorOuIgual,
    Menor,
    MenorOuIgual,
    Igual,
}

/// Um requisito de versão: comparações separadas por vírgula, que precisam
/// valer todas (`>=0.3, <0.4`). `*` (ou vazio) aceita qualquer versão; uma
/// versão sem operador é exata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requisito {
    comparacoes: Vec<(Operador, Versao)>,
    texto: String,
}

impl Requisito {
    pub fn ler(texto: &str) -> Option<Requisito> {
        let texto = texto.trim();
        let mut comparacoes = Vec::new();
        if !(texto.is_empty() || texto == "*") {
            for parte in texto.split(',') {
                let parte = parte.trim();
                let (operador, resto) = if let Some(r) = parte.strip_prefix(">=") {
                    (Operador::MaiorOuIgual, r)
                } else if let Some(r) = parte.strip_prefix("<=") {
                    (Operador::MenorOuIgual, r)
                } else if let Some(r) = parte.strip_prefix('>') {
                    (Operador::Maior, r)
                } else if let Some(r) = parte.strip_prefix('<') {
                    (Operador::Menor, r)
                } else if let Some(r) = parte.strip_prefix('=') {
                    (Operador::Igual, r)
                } else {
                    (Operador::Igual, parte)
                };
                comparacoes.push((operador, Versao::ler(resto)?));
            }
        }
        Some(Requisito {
            comparacoes,
            texto: String::from(if texto.is_empty() { "*" } else { texto }),
        })
    }

    /// Aceita qualquer versão.
    pub fn qualquer() -> Requisito {
        Requisito {
            comparacoes: Vec::new(),
            texto: String::from("*"),
        }
    }

    pub fn aceita(&self, v: &Versao) -> bool {
        self.comparacoes.iter().all(|(op, alvo)| match op {
            Operador::Maior => v > alvo,
            Operador::MaiorOuIgual => v >= alvo,
            Operador::Menor => v < alvo,
            Operador::MenorOuIgual => v <= alvo,
            Operador::Igual => v == alvo,
        })
    }
}

impl fmt::Display for Requisito {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.texto)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use alloc::string::ToString;

    fn v(t: &str) -> Versao {
        Versao::ler(t).unwrap()
    }

    #[test]
    fn le_e_compara() {
        assert_eq!(v("1.2.3").to_string(), "1.2.3");
        assert_eq!(v("0.3"), v("0.3.0"));
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(Versao::ler("1.2.3.4").is_none());
        assert!(Versao::ler("1.x").is_none());
        assert!(Versao::ler("").is_none());
    }

    #[test]
    fn requisitos() {
        let r = Requisito::ler(">=0.3, <0.4").unwrap();
        assert!(r.aceita(&v("0.3.0")));
        assert!(r.aceita(&v("0.3.9")));
        assert!(!r.aceita(&v("0.4.0")));
        assert!(!r.aceita(&v("0.2.9")));
        assert!(Requisito::ler("0.1.0").unwrap().aceita(&v("0.1.0")));
        assert!(!Requisito::ler("0.1.0").unwrap().aceita(&v("0.1.1")));
        assert!(Requisito::ler("*").unwrap().aceita(&v("9.9.9")));
        assert!(Requisito::ler(">=abc").is_none());
    }
}
