//! O pedaço do TOML que os arquivos do `upa` usam: pares `chave = valor`,
//! seções `[nome]`, listas de seções `[[nome]]`, textos entre aspas,
//! números, `true`/`false`, tabelas de uma linha (`{ a = "b" }`) e listas
//! de uma linha (`["a", "b"]`).
//! Comentários começam com `#`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Valor {
    Texto(String),
    Numero(u64),
    Logico(bool),
    Tabela(Vec<(String, Valor)>),
    Lista(Vec<Valor>),
}

impl Valor {
    pub fn texto(&self) -> Option<&str> {
        match self {
            Valor::Texto(t) => Some(t),
            _ => None,
        }
    }
    pub fn numero(&self) -> Option<u64> {
        match self {
            Valor::Numero(n) => Some(*n),
            _ => None,
        }
    }
    pub fn logico(&self) -> Option<bool> {
        match self {
            Valor::Logico(b) => Some(*b),
            _ => None,
        }
    }
    pub fn tabela(&self) -> Option<&[(String, Valor)]> {
        match self {
            Valor::Tabela(t) => Some(t),
            _ => None,
        }
    }
    pub fn lista(&self) -> Option<&[Valor]> {
        match self {
            Valor::Lista(l) => Some(l),
            _ => None,
        }
    }
}

/// Um bloco do arquivo: o começo (nome vazio), uma seção `[nome]` ou um
/// item de uma lista `[[nome]]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bloco {
    pub nome: String,
    pub lista: bool,
    pub pares: Vec<(String, Valor)>,
}

impl Bloco {
    pub fn valor(&self, chave: &str) -> Option<&Valor> {
        valor(&self.pares, chave)
    }
    pub fn texto(&self, chave: &str) -> Option<&str> {
        self.valor(chave).and_then(Valor::texto)
    }
}

/// O valor de `chave` numa lista de pares.
pub fn valor<'a>(pares: &'a [(String, Valor)], chave: &str) -> Option<&'a Valor> {
    pares.iter().find(|(c, _)| c == chave).map(|(_, v)| v)
}

/// Lê o texto. O erro diz a linha (contando de 1) e o problema.
pub fn ler(texto: &str) -> Result<Vec<Bloco>, String> {
    let mut blocos = alloc::vec![Bloco {
        nome: String::new(),
        lista: false,
        pares: Vec::new(),
    }];
    for (i, linha) in texto.lines().enumerate() {
        let erro = |motivo: &str| format!("linha {}: {motivo}", i + 1);
        let linha = linha.trim();
        if linha.is_empty() || linha.starts_with('#') {
            continue;
        }
        if let Some(nome) = linha.strip_prefix("[[") {
            let nome = nome.strip_suffix("]]").ok_or_else(|| erro("faltou ]]"))?;
            blocos.push(Bloco {
                nome: String::from(nome.trim()),
                lista: true,
                pares: Vec::new(),
            });
            continue;
        }
        if let Some(nome) = linha.strip_prefix('[') {
            let nome = nome.strip_suffix(']').ok_or_else(|| erro("faltou ]"))?;
            blocos.push(Bloco {
                nome: String::from(nome.trim()),
                lista: false,
                pares: Vec::new(),
            });
            continue;
        }
        let mut leitor = Leitor {
            resto: linha.as_bytes(),
        };
        let (chave, valor) = leitor.par().map_err(&erro)?;
        leitor.espacos();
        if !(leitor.resto.is_empty() || leitor.resto[0] == b'#') {
            return Err(erro("sobrou texto depois do valor"));
        }
        let bloco = blocos.last_mut().expect("sempre há um bloco");
        if bloco.pares.iter().any(|(c, _)| *c == chave) {
            return Err(erro("chave repetida"));
        }
        bloco.pares.push((chave, valor));
    }
    Ok(blocos)
}

struct Leitor<'a> {
    resto: &'a [u8],
}

impl Leitor<'_> {
    fn espacos(&mut self) {
        while let [b' ' | b'\t', resto @ ..] = self.resto {
            self.resto = resto;
        }
    }

    fn esperar(&mut self, c: u8) -> Result<(), &'static str> {
        self.espacos();
        match self.resto {
            [p, resto @ ..] if *p == c => {
                self.resto = resto;
                Ok(())
            }
            _ => Err("faltou um sinal (= , { ou })"),
        }
    }

    fn par(&mut self) -> Result<(String, Valor), &'static str> {
        let chave = self.chave()?;
        self.esperar(b'=')?;
        let valor = self.valor()?;
        Ok((chave, valor))
    }

    fn chave(&mut self) -> Result<String, &'static str> {
        self.espacos();
        if self.resto.first() == Some(&b'"') {
            return self.texto();
        }
        let fim = self
            .resto
            .iter()
            .position(|c| !(c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')))
            .unwrap_or(self.resto.len());
        if fim == 0 {
            return Err("faltou a chave");
        }
        let chave = core::str::from_utf8(&self.resto[..fim]).map_err(|_| "chave inválida")?;
        self.resto = &self.resto[fim..];
        Ok(String::from(chave))
    }

    fn texto(&mut self) -> Result<String, &'static str> {
        // Já está no `"`.
        self.resto = &self.resto[1..];
        let mut bytes = Vec::new();
        loop {
            match self.resto {
                [b'"', resto @ ..] => {
                    self.resto = resto;
                    break;
                }
                [b'\\', c, resto @ ..] => {
                    bytes.push(match c {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'"' => b'"',
                        b'\\' => b'\\',
                        _ => return Err("escape desconhecido no texto"),
                    });
                    self.resto = resto;
                }
                [c, resto @ ..] => {
                    bytes.push(*c);
                    self.resto = resto;
                }
                [] => return Err("faltou fechar as aspas"),
            }
        }
        String::from_utf8(bytes).map_err(|_| "texto inválido")
    }

    fn valor(&mut self) -> Result<Valor, &'static str> {
        self.espacos();
        match self.resto.first() {
            Some(b'"') => self.texto().map(Valor::Texto),
            Some(b'{') => {
                self.resto = &self.resto[1..];
                let mut pares = Vec::new();
                self.espacos();
                if self.resto.first() == Some(&b'}') {
                    self.resto = &self.resto[1..];
                    return Ok(Valor::Tabela(pares));
                }
                loop {
                    let par = self.par()?;
                    if pares.iter().any(|(c, _): &(String, Valor)| *c == par.0) {
                        return Err("chave repetida");
                    }
                    pares.push(par);
                    self.espacos();
                    match self.resto {
                        [b',', resto @ ..] => self.resto = resto,
                        [b'}', resto @ ..] => {
                            self.resto = resto;
                            return Ok(Valor::Tabela(pares));
                        }
                        _ => return Err("faltou , ou } na tabela"),
                    }
                }
            }
            Some(b'[') => {
                self.resto = &self.resto[1..];
                let mut itens = Vec::new();
                loop {
                    self.espacos();
                    if let [b']', resto @ ..] = self.resto {
                        self.resto = resto;
                        return Ok(Valor::Lista(itens));
                    }
                    itens.push(self.valor()?);
                    self.espacos();
                    match self.resto {
                        [b',', resto @ ..] => self.resto = resto,
                        [b']', resto @ ..] => {
                            self.resto = resto;
                            return Ok(Valor::Lista(itens));
                        }
                        _ => return Err("faltou , ou ] na lista"),
                    }
                }
            }
            Some(c) if c.is_ascii_digit() => {
                let fim = self
                    .resto
                    .iter()
                    .position(|c| !c.is_ascii_digit())
                    .unwrap_or(self.resto.len());
                let n = core::str::from_utf8(&self.resto[..fim])
                    .ok()
                    .and_then(|t| t.parse().ok())
                    .ok_or("número grande demais")?;
                self.resto = &self.resto[fim..];
                Ok(Valor::Numero(n))
            }
            _ => {
                for (palavra, valor) in [("true", true), ("false", false)] {
                    if let Some(resto) = self.resto.strip_prefix(palavra.as_bytes()) {
                        self.resto = resto;
                        return Ok(Valor::Logico(valor));
                    }
                }
                Err("valor desconhecido (use aspas para texto)")
            }
        }
    }
}

/// Um texto entre aspas, com os escapes que [`ler`] entende.
pub fn aspas(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len() + 2);
    s.push('"');
    for c in texto.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

/// Uma chave: sem aspas se só tem letras, números, `_` e `-`.
pub fn chave(texto: &str) -> String {
    if !texto.is_empty()
        && texto
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        String::from(texto)
    } else {
        aspas(texto)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_secoes_listas_e_tabelas() {
        let t = "# comentário\nnome = \"editar\"\nversao = 3\n\n[arquivos]\n\"bin/editar\" = { sha256 = \"ab\", modo = \"0755\" }\nvazio = {}\n[[pacote]]\nx = true # fim\n[[pacote]]\nx = false\n";
        let b = ler(t).unwrap();
        assert_eq!(b.len(), 4);
        assert_eq!(b[0].texto("nome"), Some("editar"));
        assert_eq!(b[0].valor("versao"), Some(&Valor::Numero(3)));
        assert_eq!(b[1].nome, "arquivos");
        let tabela = b[1].valor("bin/editar").unwrap().tabela().unwrap();
        assert_eq!(valor(tabela, "modo").unwrap().texto(), Some("0755"));
        assert!(b[2].lista && b[3].lista);
        assert_eq!(b[3].valor("x"), Some(&Valor::Logico(false)));
    }

    #[test]
    fn le_listas() {
        let b = ler("a = [\"rede\", \"x\"]\nb = []\nc = [ 1 , 2 ]\n").unwrap();
        let a: Vec<_> = b[0]
            .valor("a")
            .unwrap()
            .lista()
            .unwrap()
            .iter()
            .filter_map(Valor::texto)
            .collect();
        assert_eq!(a, ["rede", "x"]);
        assert_eq!(b[0].valor("b"), Some(&Valor::Lista(Vec::new())));
        assert_eq!(b[0].valor("c").unwrap().lista().unwrap().len(), 2);
        assert!(ler("a = [\"x\"").is_err());
    }

    #[test]
    fn erros_dizem_a_linha() {
        assert!(ler("a = 1\nb = ").unwrap_err().starts_with("linha 2"));
        assert!(ler("a = \"sem fim").is_err());
        assert!(ler("a = 1\na = 2").is_err());
        assert!(ler("a = 1 b").is_err());
    }

    #[test]
    fn aspas_ida_e_volta() {
        let t = format!("a = {}", aspas("diz \"oi\"\\ ok"));
        assert_eq!(ler(&t).unwrap()[0].texto("a"), Some("diz \"oi\"\\ ok"));
        assert_eq!(chave("bin/x"), "\"bin/x\"");
        assert_eq!(chave("base"), "base");
    }
}
