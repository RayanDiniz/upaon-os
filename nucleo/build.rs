//! Passa o script do linker da arquitetura alvo para o núcleo.

fn main() {
    let arq = std::env::var("CARGO_CFG_TARGET_ARCH").expect("arquitetura alvo");
    let pasta = std::env::var("CARGO_MANIFEST_DIR").expect("pasta do pacote");
    println!("cargo:rustc-link-arg-bins=-T{pasta}/linker-{arq}.ld");
    println!("cargo:rerun-if-changed=linker-{arq}.ld");
}
