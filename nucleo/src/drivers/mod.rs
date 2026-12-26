//! Drivers dentro do núcleo. Por enquanto: o barramento PCI, o disco
//! virtio do QEMU (Etapa 5), a placa de rede virtio (Etapa 6), a fonte de
//! entropia virtio (Etapa 9) e a placa de vídeo, o teclado e o toque
//! virtio (Etapa 10).

pub mod pci;
mod virtio;
mod virtio_blk;
pub mod virtio_gpu;
mod virtio_input;
mod virtio_net;
pub mod virtio_rng;

/// A cada tique do relógio: os eventos do teclado e do toque.
pub fn sondar_entrada() {
    virtio_input::sondar();
}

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
        if virtio_rng::reconhece(&funcao) {
            match virtio_rng::ligar(&funcao) {
                Ok(fonte) => {
                    crate::sorteio::usar_fonte(fonte);
                    crate::logln!("Entropia: virtio-rng");
                }
                Err(e) => crate::logln!("Aviso: a fonte de entropia em {funcao} não ligou: {e}"),
            }
        }
        if virtio_gpu::reconhece(&funcao) {
            match virtio_gpu::ligar(&funcao) {
                Ok((largura, altura)) => {
                    crate::logln!("Tela: virtio-gpu, {largura}x{altura}")
                }
                Err(e) => crate::logln!("Aviso: a placa de vídeo em {funcao} não ligou: {e}"),
            }
        }
        if virtio_input::reconhece(&funcao) {
            match virtio_input::ligar(&funcao) {
                Ok(nome) => crate::logln!("Entrada: {nome} (virtio)"),
                Err(e) => {
                    crate::logln!("Aviso: o dispositivo de entrada em {funcao} não ligou: {e}")
                }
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
