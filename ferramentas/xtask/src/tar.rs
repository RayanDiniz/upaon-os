//! Monta arquivos `tar` no formato `ustar`, o suficiente para o initrd:
//! arquivos comuns, com nomes de até 100 letras.

const BLOCO: usize = 512;

/// Monta um `tar` com os arquivos dados (caminho, conteúdo).
pub fn montar(arquivos: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut tar = Vec::new();
    for (caminho, dados) in arquivos {
        tar.extend_from_slice(&cabecalho(caminho, dados.len())?);
        tar.extend_from_slice(dados);
        tar.resize(tar.len().next_multiple_of(BLOCO), 0);
    }
    // O fim do arquivo são dois blocos zerados.
    tar.resize(tar.len() + 2 * BLOCO, 0);
    Ok(tar)
}

fn octal(campo: &mut [u8], valor: usize) {
    // Dígitos em octal, com zeros à esquerda e um NUL no fim.
    let texto = format!("{valor:0largura$o}", largura = campo.len() - 1);
    campo[..texto.len()].copy_from_slice(texto.as_bytes());
    campo[campo.len() - 1] = 0;
}

fn cabecalho(caminho: &str, tamanho: usize) -> Result<[u8; BLOCO], String> {
    if caminho.len() >= 100 || !caminho.is_ascii() {
        return Err(format!(
            "nome grande demais ou com acento para o initrd: {caminho}"
        ));
    }
    let mut c = [0u8; BLOCO];
    c[..caminho.len()].copy_from_slice(caminho.as_bytes());
    octal(&mut c[100..108], 0o755); // permissões
    octal(&mut c[108..116], 0); // dono
    octal(&mut c[116..124], 0); // grupo
    octal(&mut c[124..136], tamanho);
    octal(&mut c[136..148], 0); // data (fixa, para o initrd sair sempre igual)
    c[156] = b'0'; // arquivo comum
    c[257..263].copy_from_slice(b"ustar\0");
    c[263..265].copy_from_slice(b"00");
    // Soma de conferência: todos os bytes, com o próprio campo como espaços.
    c[148..156].fill(b' ');
    let soma: usize = c.iter().map(|&b| b as usize).sum();
    let texto = format!("{soma:06o}\0 ");
    c[148..156].copy_from_slice(texto.as_bytes());
    Ok(c)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn monta_um_arquivo() {
        let tar = montar(&[("programas/ola".to_string(), b"oi".to_vec())]).unwrap();
        // Cabeçalho, um bloco de dados e os dois blocos do fim.
        assert_eq!(tar.len(), 4 * BLOCO);
        assert_eq!(&tar[..13], b"programas/ola");
        assert_eq!(&tar[257..262], b"ustar");
        assert_eq!(&tar[124..135], b"00000000002");
        assert_eq!(&tar[BLOCO..BLOCO + 2], b"oi");
        let soma: usize = tar[..BLOCO]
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
        let guardada = std::str::from_utf8(&tar[148..154]).unwrap();
        assert_eq!(usize::from_str_radix(guardada, 8).unwrap(), soma);
    }

    #[test]
    fn recusa_nome_grande() {
        assert!(montar(&[("x".repeat(120), vec![])]).is_err());
    }
}
