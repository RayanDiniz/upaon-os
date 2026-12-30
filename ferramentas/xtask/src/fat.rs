//! A partição de boot (EFI) das imagens: um sistema de arquivos FAT com o
//! gerenciador de boot, o núcleo, o initrd e o Limine de reserva. O UEFI
//! só lê FAT, então tudo o que o gerenciador de boot carrega fica aqui.

use std::io::{Cursor, Write};

use fatfs::{FatType, FileSystem, FormatVolumeOptions, FsOptions};

/// Monta uma imagem FAT com os `arquivos` (caminho com `/`, conteúdo).
pub fn criar(arquivos: &[(&str, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let total: usize = arquivos.iter().map(|(_, d)| d.len()).sum();
    // O tamanho começa justo (os arquivos, 1/32 de folga para as tabelas e
    // o último pedaço de cada arquivo, e 1 MiB), no mínimo 16 MiB (FAT16), e
    // cresce de 1 MiB se não couber. A partição tem que ficar abaixo de
    // 32 MiB para o CD (ver `imagem::MAXIMO_EL_TORITO`): o último tamanho
    // tentado é esse máximo, em setores de 512 bytes.
    let maximo = crate::imagem::MAXIMO_EL_TORITO;
    let mib = 1024 * 1024;
    let mut tamanho = (total + total / 32 + mib)
        .next_multiple_of(mib)
        .max(16 * mib);
    loop {
        let tentativa = tamanho.min(maximo);
        match criar_com(arquivos, tentativa) {
            Ok(imagem) => return Ok(imagem),
            Err(_) if tentativa < maximo => tamanho = tentativa + mib,
            Err(e) => return Err(e),
        }
    }
}

fn criar_com(arquivos: &[(&str, Vec<u8>)], bytes: usize) -> Result<Vec<u8>, String> {
    let mut imagem = Cursor::new(vec![0u8; bytes]);
    fatfs::format_volume(
        &mut imagem,
        FormatVolumeOptions::new()
            .fat_type(FatType::Fat16)
            .volume_label(*b"UPAON BOOT "),
    )
    .map_err(|e| format!("formatando a partição de boot: {e}"))?;
    {
        let fs = FileSystem::new(&mut imagem, FsOptions::new())
            .map_err(|e| format!("abrindo a partição de boot: {e}"))?;
        let raiz = fs.root_dir();
        for (caminho, dados) in arquivos {
            let partes: Vec<&str> = caminho.split('/').collect();
            let (nome, pastas) = partes.split_last().ok_or("caminho vazio")?;
            let mut pasta = raiz.clone();
            for p in pastas {
                pasta = match pasta.open_dir(p) {
                    Ok(d) => d,
                    Err(_) => pasta
                        .create_dir(p)
                        .map_err(|e| format!("criando a pasta {p}: {e}"))?,
                };
            }
            let mut arquivo = pasta
                .create_file(nome)
                .map_err(|e| format!("criando {caminho}: {e}"))?;
            arquivo
                .write_all(dados)
                .map_err(|e| format!("gravando {caminho}: {e}"))?;
        }
    }
    Ok(imagem.into_inner())
}
