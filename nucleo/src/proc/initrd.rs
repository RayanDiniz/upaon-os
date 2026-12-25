//! O initrd: um arquivo `tar` que o Limine carrega na memória junto com o
//! núcleo, com os programas do sistema. Fica assim até existir disco
//! (Etapa 5).
//!
//! Só o formato `ustar` é aceito, e só arquivos comuns são listados.

use crate::uma_vez::UmaVez;

const BLOCO: usize = 512;

static INITRD: UmaVez<&'static [u8]> = UmaVez::new();

/// Um arquivo dentro do `tar`.
#[derive(Clone, Copy)]
pub struct Arquivo<'a> {
    /// Caminho completo, como `bin/ola`.
    pub caminho: &'a str,
    pub dados: &'a [u8],
    /// Num link (tipo `1` do `tar`), o caminho do arquivo de verdade.
    pub ligado_a: Option<&'a str>,
    /// Permissões, dono e grupo do cabeçalho do `tar`.
    pub modo: u32,
    pub dono: u32,
    pub grupo: u32,
}

impl Arquivo<'_> {
    /// Nome sem as pastas: `ola`.
    pub fn nome(&self) -> &str {
        self.caminho.rsplit('/').next().unwrap_or(self.caminho)
    }
}

/// Guarda o initrd que o carregador entregou.
pub fn iniciar(dados: &'static [u8]) {
    INITRD.definir(dados);
}

/// Os arquivos do initrd (vazio se o carregador não entregou nenhum).
pub fn arquivos() -> Arquivos<'static> {
    Arquivos::de(INITRD.pegar().copied().unwrap_or(&[]))
}

/// Acha um arquivo pelo caminho completo, seguindo links (um nível).
pub fn achar(caminho: &str) -> Option<Arquivo<'static>> {
    let arquivo = arquivos().find(|a| a.caminho == caminho)?;
    match arquivo.ligado_a {
        Some(alvo) => {
            let alvo = arquivos().find(|a| a.caminho == alvo && a.ligado_a.is_none())?;
            Some(Arquivo {
                dados: alvo.dados,
                ligado_a: None,
                ..arquivo
            })
        }
        None => Some(arquivo),
    }
}

/// Percorre os arquivos de um `tar`. Para no fim do arquivo, num bloco
/// vazio ou no primeiro cabeçalho estragado.
pub struct Arquivos<'a> {
    resto: &'a [u8],
}

impl<'a> Arquivos<'a> {
    pub fn de(tar: &'a [u8]) -> Self {
        Self { resto: tar }
    }
}

fn texto(campo: &[u8]) -> Option<&str> {
    let fim = campo.iter().position(|&b| b == 0).unwrap_or(campo.len());
    core::str::from_utf8(&campo[..fim]).ok()
}

/// Número em octal, como o `tar` guarda tamanhos e somas.
fn octal(campo: &[u8]) -> Option<usize> {
    let mut valor: usize = 0;
    let mut algum = false;
    for &b in campo {
        match b {
            b'0'..=b'7' => {
                valor = valor.checked_mul(8)?.checked_add((b - b'0') as usize)?;
                algum = true;
            }
            b' ' | 0 if algum => break,
            b' ' => {}
            _ => return None,
        }
    }
    algum.then_some(valor)
}

/// Soma de conferência do cabeçalho: todos os bytes, com o campo da soma
/// contado como espaços.
fn soma_confere(cabecalho: &[u8]) -> bool {
    let soma: usize = cabecalho
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                b' ' as usize
            } else {
                b as usize
            }
        })
        .sum();
    octal(&cabecalho[148..156]) == Some(soma)
}

impl<'a> Iterator for Arquivos<'a> {
    type Item = Arquivo<'a>;

    fn next(&mut self) -> Option<Arquivo<'a>> {
        loop {
            if self.resto.len() < BLOCO {
                return None;
            }
            let cabecalho = &self.resto[..BLOCO];
            if cabecalho.iter().all(|&b| b == 0)
                || &cabecalho[257..262] != b"ustar"
                || !soma_confere(cabecalho)
            {
                self.resto = &[];
                return None;
            }
            let tamanho = octal(&cabecalho[124..136])?;
            let inicio = BLOCO;
            let fim = inicio.checked_add(tamanho)?;
            if fim > self.resto.len() {
                self.resto = &[];
                return None;
            }
            let dados = &self.resto[inicio..fim];
            let tipo = cabecalho[156];
            let nome = texto(&cabecalho[0..100]);
            let prefixo = texto(&cabecalho[345..500]).unwrap_or("");
            self.resto =
                &self.resto[(inicio + tamanho.next_multiple_of(BLOCO)).min(self.resto.len())..];
            // Por enquanto, nomes com prefixo (mais de 100 letras) ficam de fora.
            if !prefixo.is_empty() {
                continue;
            }
            let Some(caminho) = nome else { continue };
            let modo = octal(&cabecalho[100..108]).unwrap_or(0o644) as u32 & 0o7777;
            let dono = octal(&cabecalho[108..116]).unwrap_or(0) as u32;
            let grupo = octal(&cabecalho[116..124]).unwrap_or(0) as u32;
            match tipo {
                b'0' | 0 => {
                    return Some(Arquivo {
                        caminho,
                        dados,
                        ligado_a: None,
                        modo,
                        dono,
                        grupo,
                    });
                }
                b'1' => {
                    if let Some(alvo) = texto(&cabecalho[157..257]) {
                        return Some(Arquivo {
                            caminho,
                            dados: &[],
                            ligado_a: Some(alvo),
                            modo,
                            dono,
                            grupo,
                        });
                    }
                }
                _ => {}
            }
        }
    }
}
