//! Drivers dentro do núcleo. Por enquanto: o barramento PCI e o disco
//! virtio do QEMU (Etapa 5).

pub mod pci;
mod virtio;
mod virtio_blk;

/// Procura os dispositivos e liga os que o Upaon conhece.
pub fn iniciar() {
    for funcao in pci::funcoes() {
        if virtio_blk::reconhece(&funcao) {
            match virtio_blk::ligar(&funcao) {
                Ok(disco) => {
                    let nome = crate::hal::armazenamento::registrar(disco);
                    if let Some(disco) = crate::hal::armazenamento::achar(&nome) {
                        crate::logln!(
                            "Disco {nome}: virtio, {} MiB{}",
                            disco.setores() / 2048,
                            if disco.so_leitura() {
                                ", só leitura"
                            } else {
                                ""
                            }
                        );
                    }
                }
                Err(e) => crate::logln!("Aviso: o disco virtio em {funcao} não ligou: {e}"),
            }
        }
    }
}
