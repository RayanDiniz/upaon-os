//! Drivers dentro do núcleo. Por enquanto: o barramento PCI, o disco
//! virtio do QEMU (Etapa 5), a placa de rede virtio (Etapa 6), a fonte de
//! entropia virtio (Etapa 9), a placa de vídeo, o teclado e o toque
//! virtio (Etapa 10) e, para os PCs e o VirtualBox, os discos SATA (AHCI)
//! e NVMe, a placa de rede Intel PRO/1000 e o USB (xHCI) com teclados,
//! mouses e telas de toque (Etapa 11). O som pelo Intel HDA (Etapa 12).
//! Hubs USB e pendrives e as placas de rede dos PCs: Intel I219, I210/I211
//! e I225/I226 e Realtek RTL8111/8168 e RTL8125, e a rede pelo USB (celular
//! ancorado e adaptadores, Etapa 12c).

mod ahci;
mod e1000;
pub mod hda;
pub mod hid;
mod igb;
mod nvme;
pub mod pci;
mod rtl8168;
mod usb_armazenamento;
mod usb_rede;
mod virtio;
mod virtio_blk;
pub mod virtio_gpu;
mod virtio_input;
mod virtio_net;
pub mod virtio_rng;
mod xhci;

/// A cada tique do relógio: os eventos do teclado e do toque, e o anel do
/// som.
pub fn sondar_entrada() {
    virtio_input::sondar();
    xhci::sondar();
    hda::sondar();
    if crate::arq::botao_de_energia() {
        BOTAO_DE_ENERGIA.store(true, core::sync::atomic::Ordering::Relaxed);
    }
}

/// O botão de energia foi apertado: o núcleo ocioso roda o `desligar`.
static BOTAO_DE_ENERGIA: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Diz se o botão de energia foi apertado (uma vez só).
pub fn botao_de_energia_apertado() -> bool {
    BOTAO_DE_ENERGIA.swap(false, core::sync::atomic::Ordering::Relaxed)
}

/// Procura os dispositivos e liga os que o Upaon conhece.
pub fn iniciar() {
    // Os pendrives entram por último na lista dos discos, depois dos discos
    // internos: o `disco0` de um PC continua sendo o disco de dentro.
    let mut pendrives = alloc::vec::Vec::new();
    // A rede pelo USB tem a preferência: quem liga o celular ou um adaptador
    // quer usar essa rede. A placa do PCI fica para o fim.
    let mut redes_usb = alloc::vec::Vec::new();
    let mut placa_pci = None;
    for funcao in pci::funcoes() {
        if virtio_blk::reconhece(&funcao) {
            match virtio_blk::ligar(&funcao) {
                Ok(disco) => registrar_disco(disco, "virtio"),
                Err(e) => crate::logln!("Aviso: o disco virtio em {funcao} não ligou: {e}"),
            }
        }
        if xhci::reconhece(&funcao) {
            match xhci::ligar(&funcao) {
                Ok(achados) => {
                    for nome in achados.nomes {
                        crate::logln!("Entrada: {nome}");
                    }
                    pendrives.extend(achados.discos);
                    redes_usb.extend(achados.redes);
                }
                Err(e) => crate::logln!("Aviso: o controlador USB em {funcao} não ligou: {e}"),
            }
        }
        if nvme::reconhece(&funcao) {
            match nvme::ligar(&funcao) {
                Ok(disco) => registrar_disco(disco, "NVMe"),
                Err(e) => crate::logln!("Aviso: o disco NVMe em {funcao} não ligou: {e}"),
            }
        }
        if ahci::reconhece(&funcao) {
            match ahci::ligar(&funcao) {
                Ok(discos) => {
                    for disco in discos {
                        registrar_disco(disco, "SATA");
                    }
                }
                Err(e) => crate::logln!("Aviso: o controlador SATA em {funcao} não ligou: {e}"),
            }
        }
        if hda::reconhece(&funcao) {
            match hda::ligar(&funcao) {
                Ok(texto) => crate::logln!("Som: {texto}"),
                Err(e) => crate::logln!("Aviso: o controlador de som em {funcao} não ligou: {e}"),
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
        type Ligar = fn(
            &pci::Funcao,
        )
            -> Result<alloc::boxed::Box<dyn crate::hal::rede::Placa>, &'static str>;
        let rede: Option<(&str, Ligar)> = if virtio_net::reconhece(&funcao) {
            Some(("virtio", virtio_net::ligar))
        } else if e1000::reconhece(&funcao) {
            Some((e1000::nome(&funcao), e1000::ligar))
        } else if igb::reconhece(&funcao) {
            Some((igb::nome(&funcao), igb::ligar))
        } else if rtl8168::reconhece(&funcao) {
            Some((rtl8168::nome(&funcao), rtl8168::ligar))
        } else {
            None
        };
        if let Some((tipo, ligar)) = rede {
            if placa_pci.is_some() {
                crate::logln!(
                    "Aviso: a placa de rede em {funcao} ficou de fora (o Upaon usa uma só, por enquanto)"
                );
                continue;
            }
            placa_pci = Some((funcao, tipo, ligar));
        }
    }
    for rede in redes_usb {
        if crate::rede::tem_placa() {
            crate::logln!(
                "Aviso: a placa de rede USB ficou de fora (o Upaon usa uma só, por enquanto)"
            );
            continue;
        }
        match usb_rede::ligar(rede) {
            Ok((placa, tipo)) => crate::rede::iniciar(placa, tipo),
            Err(e) => crate::logln!("Aviso: a placa de rede USB não ligou: {e}"),
        }
    }
    if let Some((funcao, tipo, ligar)) = placa_pci {
        if crate::rede::tem_placa() {
            crate::logln!(
                "Aviso: a placa de rede {tipo} em {funcao} ficou de fora (a rede USB tem a preferência)"
            );
        } else {
            match ligar(&funcao) {
                Ok(placa) => crate::rede::iniciar(placa, tipo),
                Err(e) => crate::logln!("Aviso: a placa de rede {tipo} em {funcao} não ligou: {e}"),
            }
        }
    }
    for granel in pendrives {
        match usb_armazenamento::ligar(granel) {
            Ok((disco, nome)) => registrar_disco(disco, &alloc::format!("USB, {nome}")),
            Err(e) => crate::logln!("Aviso: o pendrive USB não ligou: {e}"),
        }
    }
}

/// Do núcleo ocioso: os aparelhos USB ligados e tirados com o sistema
/// rodando. Os teclados e mouses já funcionam; os pendrives entram na lista
/// dos discos, e a rede pelo USB liga se ainda não houver placa.
pub fn trabalhar_usb() {
    for achados in xhci::trabalhar() {
        for nome in achados.nomes {
            crate::logln!("Entrada: {nome}");
        }
        for rede in achados.redes {
            if crate::rede::tem_placa() {
                crate::logln!(
                    "Aviso: a placa de rede USB ficou de fora (o Upaon usa uma só, por enquanto)"
                );
                continue;
            }
            match usb_rede::ligar(rede) {
                Ok((placa, tipo)) => crate::rede::iniciar(placa, tipo),
                Err(e) => crate::logln!("Aviso: a placa de rede USB não ligou: {e}"),
            }
        }
        for granel in achados.discos {
            match usb_armazenamento::ligar(granel) {
                Ok((disco, nome)) => registrar_disco(disco, &alloc::format!("USB, {nome}")),
                Err(e) => crate::logln!("Aviso: o pendrive USB não ligou: {e}"),
            }
        }
    }
}

/// A lista dos aparelhos USB (`/info/usb`).
pub fn listar_usb() -> alloc::string::String {
    xhci::listar()
}

fn registrar_disco(disco: alloc::sync::Arc<dyn crate::hal::armazenamento::Disco>, tipo: &str) {
    let (mib, so_leitura) = (disco.setores() / 2048, disco.so_leitura());
    let nome = crate::hal::armazenamento::registrar(disco);
    crate::logln!(
        "Disco {nome}: {tipo}, {mib} MiB{}",
        if so_leitura { ", só leitura" } else { "" }
    );
    let prefixo = alloc::format!("{nome}p");
    for (particao, d) in crate::hal::armazenamento::listar() {
        if particao.starts_with(&prefixo) {
            crate::logln!("Disco {particao}: partição, {} MiB", d.setores() / 2048);
        }
    }
}
