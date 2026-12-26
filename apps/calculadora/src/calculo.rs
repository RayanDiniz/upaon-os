//! O cálculo, sem `eval`: lê a conta, respeita a ordem das operações
//! (× e ÷ antes de + e −) e arredonda o resultado para a tela. É o mesmo
//! do `calculo.js` da calculadora na web.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Parte {
    Numero(f64),
    Sinal(char),
}

fn sinal(c: char) -> Option<char> {
    match c {
        '+' => Some('+'),
        '-' | '\u{2212}' => Some('-'),
        '*' | '×' => Some('*'),
        '/' | '÷' => Some('/'),
        _ => None,
    }
}

/// Quebra "25+3×6−3" em [25, +, 3, *, 6, -, 3].
fn separar(conta: &str) -> Result<Vec<Parte>, &'static str> {
    let caracteres: Vec<char> = conta.chars().filter(|c| !c.is_whitespace()).collect();
    let mut partes = Vec::new();
    let mut i = 0;
    while i < caracteres.len() {
        let espera_numero = !matches!(partes.last(), Some(Parte::Numero(_)));
        if espera_numero {
            let mut negativo = false;
            if matches!(caracteres[i], '-' | '\u{2212}') {
                negativo = true;
                i += 1;
            }
            let inicio = i;
            while i < caracteres.len() && (caracteres[i].is_ascii_digit() || caracteres[i] == '.') {
                i += 1;
            }
            let texto: String = caracteres[inicio..i].iter().collect();
            let numero: f64 = texto.parse().map_err(|_| "Número esperado")?;
            partes.push(Parte::Numero(if negativo { -numero } else { numero }));
        } else {
            let s = sinal(caracteres[i]).ok_or("Sinal esperado")?;
            partes.push(Parte::Sinal(s));
            i += 1;
        }
    }
    if !matches!(partes.last(), Some(Parte::Numero(_))) {
        return Err("Conta incompleta");
    }
    Ok(partes)
}

pub fn avaliar(conta: &str) -> Result<f64, &'static str> {
    let partes = separar(conta)?;
    let numero = |p: Parte| match p {
        Parte::Numero(n) => n,
        Parte::Sinal(_) => 0.0,
    };
    // Primeiro × e ÷, da esquerda para a direita.
    let mut somas: Vec<Parte> = alloc::vec![partes[0]];
    for par in partes[1..].chunks(2) {
        let (Parte::Sinal(s), n) = (par[0], numero(par[1])) else {
            return Err("Sinal esperado");
        };
        let ultimo = somas.len() - 1;
        match s {
            '*' => somas[ultimo] = Parte::Numero(numero(somas[ultimo]) * n),
            '/' => {
                if n == 0.0 {
                    return Err("Divisão por zero");
                }
                somas[ultimo] = Parte::Numero(numero(somas[ultimo]) / n);
            }
            _ => {
                somas.push(Parte::Sinal(s));
                somas.push(Parte::Numero(n));
            }
        }
    }
    // Depois + e −.
    let mut total = numero(somas[0]);
    for par in somas[1..].chunks(2) {
        let n = numero(par[1]);
        total = if par[0] == Parte::Sinal('+') {
            total + n
        } else {
            total - n
        };
    }
    if !total.is_finite() {
        return Err("Resultado grande demais");
    }
    Ok(total)
}

/// 0.1 + 0.2 vira 0.3, e não 0.30000000000000004: arredonda para 12
/// algarismos, como o `toPrecision(12)` da web.
pub fn formatar(numero: f64) -> String {
    let arredondado: f64 = format!("{numero:.11e}").parse().unwrap_or(numero);
    let arredondado = if arredondado == 0.0 { 0.0 } else { arredondado };
    format!("{arredondado}")
}
