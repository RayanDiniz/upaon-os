//! O arquivo `.upa`: um `tar` comprimido com zstd, com o `MANIFESTO.toml` e
//! os arquivos em `arquivos/`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::manifesto::{Conteudo, Manifesto};

/// O maior pacote descomprimido que o `upa` aceita, para um arquivo
/// malfeito não encher a memória.
pub const MAIOR_PACOTE: usize = 64 * 1024 * 1024;

pub struct Pacote {
    pub manifesto: Manifesto,
    /// Cada arquivo com dados (os ligados ficam só no manifesto), na ordem
    /// do manifesto.
    pub arquivos: Vec<(String, Vec<u8>)>,
}

/// Descomprime o zstd.
pub fn descomprimir(comprimido: &[u8]) -> Result<Vec<u8>, String> {
    use ruzstd::decoding::StreamingDecoder;
    use ruzstd::io::Read;
    let mut origem = comprimido;
    let mut leitor = StreamingDecoder::new(&mut origem)
        .map_err(|e| format!("o pacote não é zstd válido ({e:?})"))?;
    let mut saida = Vec::new();
    let mut bloco = alloc::vec![0u8; 64 * 1024];
    loop {
        let n = leitor
            .read(&mut bloco)
            .map_err(|e| format!("o zstd do pacote está corrompido ({e:?})"))?;
        if n == 0 {
            break;
        }
        if saida.len() + n > MAIOR_PACOTE {
            return Err(String::from("o pacote descomprimido passa de 64 MiB"));
        }
        saida.extend_from_slice(&bloco[..n]);
    }
    Ok(saida)
}

/// Abre um `.upa` e confere cada arquivo contra o manifesto: todos os
/// arquivos do manifesto precisam estar lá, com o SHA-256 certo, e nada
/// além deles.
pub fn abrir(upa: &[u8]) -> Result<Pacote, String> {
    let tar = descomprimir(upa)?;
    let entradas = crate::tar::ler(&tar)?;
    let manifesto = entradas
        .iter()
        .find(|(n, _)| n == "MANIFESTO.toml")
        .ok_or("o pacote não tem MANIFESTO.toml")?;
    let manifesto = core::str::from_utf8(manifesto.1).map_err(|_| "o manifesto não é texto")?;
    let manifesto = Manifesto::ler(manifesto).map_err(|e| format!("manifesto: {e}"))?;
    let mut arquivos = Vec::new();
    for a in &manifesto.arquivos {
        if let Conteudo::Dados { sha256, .. } = &a.conteudo {
            let nome = format!("arquivos/{}", a.caminho);
            let dados = entradas
                .iter()
                .find(|(n, _)| *n == nome)
                .ok_or_else(|| format!("falta {} no pacote", a.caminho))?
                .1;
            if crate::sha256(dados) != *sha256 {
                return Err(format!(
                    "{} foi alterado (o SHA-256 não bate com o manifesto)",
                    a.caminho
                ));
            }
            arquivos.push((a.caminho.clone(), dados.to_vec()));
        }
    }
    for (nome, _) in &entradas {
        let conhecido = nome == "MANIFESTO.toml"
            || nome.strip_prefix("arquivos/").is_some_and(|c| {
                manifesto
                    .arquivos
                    .iter()
                    .any(|a| a.caminho == c && matches!(a.conteudo, Conteudo::Dados { .. }))
            });
        if !conhecido {
            return Err(format!("o pacote traz {nome}, que não está no manifesto"));
        }
    }
    Ok(Pacote {
        manifesto,
        arquivos,
    })
}

/// Monta um `.upa`. O SHA-256 de cada arquivo é calculado aqui: no
/// manifesto que chega, o `sha256` dos arquivos com dados é ignorado.
#[cfg(feature = "criar")]
pub fn montar(manifesto: &Manifesto, arquivos: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut manifesto = manifesto.clone();
    let mut entradas = Vec::new();
    for a in manifesto.arquivos.iter_mut() {
        if let Conteudo::Dados { sha256, modo } = &mut a.conteudo {
            let dados = &arquivos
                .iter()
                .find(|(c, _)| *c == a.caminho)
                .ok_or_else(|| format!("faltam os dados de {}", a.caminho))?
                .1;
            *sha256 = crate::sha256(dados);
            entradas.push((format!("arquivos/{}", a.caminho), dados.clone(), *modo));
        }
    }
    let texto = manifesto.texto();
    Manifesto::ler(&texto)?;
    entradas.insert(
        0,
        (String::from("MANIFESTO.toml"), texto.into_bytes(), 0o644),
    );
    let tar = crate::tar::montar(&entradas)?;
    Ok(ruzstd::encoding::compress_to_vec(
        &tar[..],
        ruzstd::encoding::CompressionLevel::Fastest,
    ))
}

#[cfg(all(test, feature = "criar"))]
mod testes {
    use super::*;
    use crate::manifesto::Arquivo;
    use crate::versao::Versao;

    fn exemplo() -> Vec<u8> {
        let m = Manifesto {
            nome: "ola".into(),
            versao: Versao::ler("0.1.0").unwrap(),
            arquitetura: "x86_64".into(),
            descricao: String::new(),
            essencial: false,
            dependencias: Vec::new(),
            bibliotecas: Vec::new(),
            arquivos: alloc::vec![
                Arquivo {
                    caminho: "bin/ola".into(),
                    conteudo: Conteudo::Dados {
                        sha256: String::new(),
                        modo: 0o755
                    },
                },
                Arquivo {
                    caminho: "bin/oi".into(),
                    conteudo: Conteudo::Ligado("bin/ola".into()),
                },
            ],
        };
        montar(&m, &[("bin/ola".into(), b"programa ola ".repeat(100))]).unwrap()
    }

    #[test]
    fn monta_e_abre() {
        let upa = exemplo();
        let p = abrir(&upa).unwrap();
        assert_eq!(p.manifesto.nome, "ola");
        assert_eq!(p.arquivos.len(), 1);
        assert_eq!(p.arquivos[0].1, b"programa ola ".repeat(100));
        assert!(upa.len() < 1300, "comprimiu pouco: {}", upa.len());
    }

    #[test]
    fn dados_trocados_sao_recusados() {
        // Troca um byte do programa dentro do tar e comprime de novo: o
        // SHA-256 do manifesto não bate mais.
        let mut tar = descomprimir(&exemplo()).unwrap();
        let i = tar.windows(12).position(|w| w == b"programa ola").unwrap();
        tar[i] = b'P';
        let upa = ruzstd::encoding::compress_to_vec(
            &tar[..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        let erro = abrir(&upa).err().unwrap();
        assert!(erro.contains("foi alterado"), "{erro}");
    }

    #[test]
    fn lixo_e_recusado() {
        assert!(abrir(b"isto nao e um pacote").is_err());
    }
}
