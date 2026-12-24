//! Pastas do projeto usadas pelo xtask.

use std::path::PathBuf;

/// Raiz do repositório (duas pastas acima de `ferramentas/xtask`).
pub fn raiz() -> PathBuf {
    let xtask = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    xtask
        .ancestors()
        .nth(2)
        .expect("ferramentas/xtask fica dentro do repositório")
        .to_path_buf()
}

/// Pasta onde o xtask guarda o que gera: imagem, Limine baixado, logs.
pub fn saida() -> PathBuf {
    raiz().join("target").join("upaon")
}
