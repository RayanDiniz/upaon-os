//! Passa ao linker o script de programas do Upaon da arquitetura alvo, e
//! grava no `upa` a chave raiz pública que o `cargo xtask` gerou.

fn main() {
    let arq = std::env::var("CARGO_CFG_TARGET_ARCH").expect("arquitetura alvo");
    let pasta = std::env::var("CARGO_MANIFEST_DIR").expect("pasta do pacote");
    let script = format!("{pasta}/../../libs/libupaon/programa-{arq}.ld");
    println!("cargo:rustc-link-arg-bins=-T{script}");
    println!("cargo:rerun-if-changed={script}");
    println!("cargo:rerun-if-env-changed=UPAON_CHAVE_RAIZ");
}
