//! Drivers dentro do núcleo. Por enquanto: o barramento PCI, o disco
//! virtio do QEMU (Etapa 5) e a placa de rede virtio (Etapa 6).

pub mod pci;
mod virtio;
mod virtio_blk;
mod virtio_net;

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
        if virtio_net::reconhece(&funcao) {
            if crate::rede::tem_placa() {
                crate::logln!(
                    "Aviso: a placa de rede em {funcao} ficou de fora (o Upaon usa uma só, por enquanto)"
                );
                continue;
            }
            match virtio_net::ligar(&funcao) {
                Ok(placa) => crate::rede::iniciar(placa),
                Err(e) => crate::logln!("Aviso: a placa de rede virtio em {funcao} não ligou: {e}"),
            }
        }
    }
}
