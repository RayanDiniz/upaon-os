//! O gerenciador de boot leva a chave raiz pública (`UPAON_CHAVE_RAIZ`,
//! passada pelo `cargo xtask`) para conferir o núcleo.

fn main() {
    println!("cargo:rerun-if-env-changed=UPAON_CHAVE_RAIZ");
}
