//! A busca única (Etapa 12b, [documento 21](../../../docs/21-ilhas-e-trilho.md)):
//! uma caixa no meio da tela, aberta pela tecla do sistema sozinha ou
//! Super+Espaço, com os resultados em grupos fixos. Aqui fica só a conta
//! de quais resultados servem, sem desenho.
//!
//! A busca entende português sem acento, maiúsculas e minúsculas, um erro
//! pequeno (uma letra trocada, a mais ou a menos) e os nomes de comando do
//! Linux, como o shell (`bash` acha o Terminal).

use alloc::string::String;
use alloc::vec::Vec;

/// Os grupos, na ordem em que aparecem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grupo {
    Janelas,
    Apps,
    Acoes,
}

impl Grupo {
    pub fn nome(self) -> &'static str {
        match self {
            Grupo::Janelas => "Janelas abertas",
            Grupo::Apps => "Apps",
            Grupo::Acoes => "Ações",
        }
    }
}

/// Os nomes de outros sistemas que também acham um app.
const OUTROS_NOMES: &[(&str, &[&str])] = &[
    (
        "terminal",
        &["shell", "bash", "sh", "console", "cmd", "prompt", "mare"],
    ),
    ("calculadora", &["calc", "calculator", "contas"]),
    (
        "configuracoes",
        &["settings", "preferencias", "ajustes", "aparencia", "tema"],
    ),
];

/// Sem acento e em minúsculas.
pub fn simplificar(texto: &str) -> String {
    texto
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// Quantas letras é preciso mudar para ir de `a` a `b` (trocar, pôr ou
/// tirar uma), até `limite`; acima dele, `limite + 1`.
fn distancia(a: &[u8], b: &[u8], limite: usize) -> usize {
    if a.len().abs_diff(b.len()) > limite {
        return limite + 1;
    }
    let mut antes: Vec<usize> = (0..=b.len()).collect();
    for (i, &x) in a.iter().enumerate() {
        let mut agora = alloc::vec![i + 1; b.len() + 1];
        for (j, &y) in b.iter().enumerate() {
            let troca = antes[j] + (x != y) as usize;
            agora[j + 1] = troca.min(antes[j + 1] + 1).min(agora[j] + 1);
        }
        antes = agora;
    }
    antes[b.len()].min(limite + 1)
}

/// A nota de `nome` para a busca `pedido` (já simplificado): 0 não serve;
/// quanto maior, mais em cima.
pub fn nota(pedido: &str, nome: &str, outros: &[&str]) -> u32 {
    if pedido.is_empty() {
        return 1;
    }
    let nome = simplificar(nome);
    let mut melhor = 0;
    for candidato in core::iter::once(nome.as_str()).chain(outros.iter().copied()) {
        let n = if candidato == pedido {
            100
        } else if candidato.starts_with(pedido) {
            80
        } else if candidato.split([' ', '-']).any(|p| p.starts_with(pedido)) {
            70
        } else if candidato.contains(pedido) {
            50
        } else if pedido.len() >= 4 {
            // Um erro pequeno: no nome inteiro ou no começo dele, do tamanho
            // do que foi digitado.
            let corte = &candidato.as_bytes()[..candidato.len().min(pedido.len())];
            let inteiro = distancia(pedido.as_bytes(), candidato.as_bytes(), 1);
            let comeco = distancia(pedido.as_bytes(), corte, 1);
            if inteiro <= 1 || comeco <= 1 { 30 } else { 0 }
        } else {
            0
        };
        melhor = melhor.max(n);
    }
    melhor
}

/// Os outros nomes de um programa.
pub fn outros_nomes(programa: &str) -> &'static [&'static str] {
    OUTROS_NOMES
        .iter()
        .find(|(p, _)| *p == programa)
        .map_or(&[], |(_, nomes)| *nomes)
}
