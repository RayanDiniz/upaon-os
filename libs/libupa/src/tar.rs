//! O `tar` (formato ustar) de dentro dos pacotes: só arquivos comuns, sem
//! links nem pastas (as pastas saem dos caminhos).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const BLOCO: usize = 512;

fn octal(campo: &[u8]) -> Option<u64> {
    let texto = core::str::from_utf8(campo).ok()?;
    let texto = texto.trim_matches(|c: char| c == '\0' || c == ' ');
    if texto.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(texto, 8).ok()
}

fn texto_do_campo(campo: &[u8]) -> Result<&str, String> {
    let fim = campo.iter().position(|&b| b == 0).unwrap_or(campo.len());
    core::str::from_utf8(&campo[..fim]).map_err(|_| String::from("nome inválido no tar"))
}

/// Os arquivos do `tar`, com o caminho e os dados.
pub fn ler(tar: &[u8]) -> Result<Vec<(String, &[u8])>, String> {
    let mut arquivos = Vec::new();
    let mut i = 0;
    while i + BLOCO <= tar.len() {
        let cabecalho = &tar[i..i + BLOCO];
        if cabecalho.iter().all(|&b| b == 0) {
            break;
        }
        let soma = octal(&cabecalho[148..156]).ok_or("cabeçalho do tar inválido")?;
        let conta: u64 = cabecalho
            .iter()
            .enumerate()
            .map(|(j, &b)| {
                if (148..156).contains(&j) {
                    32
                } else {
                    b as u64
                }
            })
            .sum();
        if soma != conta {
            return Err(String::from("o tar está corrompido (soma do cabeçalho)"));
        }
        let mut nome = String::from(texto_do_campo(&cabecalho[0..100])?);
        if &cabecalho[257..262] == b"ustar" {
            let prefixo = texto_do_campo(&cabecalho[345..500])?;
            if !prefixo.is_empty() {
                nome = format!("{prefixo}/{nome}");
            }
        }
        let tamanho = octal(&cabecalho[124..136]).ok_or("tamanho inválido no tar")? as usize;
        let comeco = i + BLOCO;
        let fim = comeco
            .checked_add(tamanho)
            .ok_or("tamanho inválido no tar")?;
        if fim > tar.len() {
            return Err(String::from("o tar terminou antes do fim de um arquivo"));
        }
        match cabecalho[156] {
            b'0' | 0 => arquivos.push((nome, &tar[comeco..fim])),
            b'5' => {}
            _ => {
                return Err(format!(
                    "o pacote tem um tipo de arquivo não aceito: {nome}"
                ));
            }
        }
        i = comeco + tamanho.div_ceil(BLOCO) * BLOCO;
    }
    Ok(arquivos)
}

/// Monta um `tar` com os arquivos (caminho, dados, modo).
pub fn montar(arquivos: &[(String, Vec<u8>, u32)]) -> Result<Vec<u8>, String> {
    let mut tar = Vec::new();
    for (caminho, dados, modo) in arquivos {
        let mut cabecalho = [0u8; BLOCO];
        let (prefixo, nome) = if caminho.len() <= 100 {
            ("", caminho.as_str())
        } else {
            let corte = caminho[..caminho.len().min(156)]
                .rfind('/')
                .filter(|&c| caminho.len() - c - 1 <= 100)
                .ok_or_else(|| format!("caminho longo demais para o tar: {caminho}"))?;
            (&caminho[..corte], &caminho[corte + 1..])
        };
        cabecalho[..nome.len()].copy_from_slice(nome.as_bytes());
        cabecalho[345..345 + prefixo.len()].copy_from_slice(prefixo.as_bytes());
        let campo = |c: &mut [u8], valor: u64, largura: usize| {
            let t = format!("{valor:0width$o}", width = largura - 1);
            c[..t.len()].copy_from_slice(t.as_bytes());
        };
        campo(&mut cabecalho[100..108], *modo as u64, 8);
        campo(&mut cabecalho[108..116], 0, 8);
        campo(&mut cabecalho[116..124], 0, 8);
        campo(&mut cabecalho[124..136], dados.len() as u64, 12);
        campo(&mut cabecalho[136..148], 0, 12);
        cabecalho[156] = b'0';
        cabecalho[257..263].copy_from_slice(b"ustar\0");
        cabecalho[263..265].copy_from_slice(b"00");
        cabecalho[148..156].fill(b' ');
        let soma: u64 = cabecalho.iter().map(|&b| b as u64).sum();
        let t = format!("{soma:06o}\0 ");
        cabecalho[148..156].copy_from_slice(t.as_bytes());
        tar.extend_from_slice(&cabecalho);
        tar.extend_from_slice(dados);
        tar.resize(tar.len().div_ceil(BLOCO) * BLOCO, 0);
    }
    tar.resize(tar.len() + 2 * BLOCO, 0);
    Ok(tar)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ida_e_volta() {
        let longo = format!("{}/arquivo", "pasta/".repeat(25));
        let arquivos = alloc::vec![
            (String::from("MANIFESTO.toml"), b"nome = 1".to_vec(), 0o644),
            (
                String::from("arquivos/bin/x"),
                alloc::vec![7u8; 1000],
                0o755
            ),
            (longo.clone(), Vec::new(), 0o644),
        ];
        let tar = montar(&arquivos).unwrap();
        let lidos = ler(&tar).unwrap();
        assert_eq!(lidos.len(), 3);
        assert_eq!(lidos[1].0, "arquivos/bin/x");
        assert_eq!(lidos[1].1, &[7u8; 1000][..]);
        assert_eq!(lidos[2].0, longo);
    }

    #[test]
    fn soma_errada_e_recusada() {
        let mut tar = montar(&[(String::from("a"), b"oi".to_vec(), 0o644)]).unwrap();
        tar[0] = b'b';
        assert!(ler(&tar).is_err());
    }
}
