//! O protocolo de boot do Limine, do lado do carregador: o núcleo do Upaon
//! continua o mesmo, com os mesmos pedidos, e este gerenciador de boot
//! responde a eles. Só os pedidos que o núcleo usa são respondidos.
//!
//! Os pedidos ficam na imagem do núcleo: cada um começa com 4 números
//! (os 2 comuns do protocolo e os 2 do tipo de pedido), a revisão, e o
//! ponteiro da resposta, que o carregador preenche com um endereço do mapa
//! direto.

use crate::arena::Arena;
use crate::elf::Nucleo;

const COMUM: [u64; 2] = [0xc7b1dd30df4c8b88, 0x0a82e883a194f07b];
const REVISAO_BASE: [u64; 2] = [0xf9562b2d5c95a6c8, 0x6a7b384944536bdc];
/// A maior revisão do protocolo que este carregador atende.
const MAIOR_REVISAO: u64 = 6;

const INFO_CARREGADOR: [u64; 2] = [0xf55038d8e2a1202f, 0x279426fcf5f59740];
const HHDM: [u64; 2] = [0x48dcf1cb8ad2b852, 0x63984e959a98244b];
const QUADRO: [u64; 2] = [0x9d5827dcd881dd75, 0xa3148604f6fab11b];
const MAPA_MEMORIA: [u64; 2] = [0x67cf3d9d378a806f, 0xe304acdfc50c3c62];
const MODULOS: [u64; 2] = [0x3e7e279702be32af, 0xca1c4f3bd1280cee];
const RSDP: [u64; 2] = [0xc5e77b6b397e7b43, 0x27637845accdcf3c];
const ENDERECO_NUCLEO: [u64; 2] = [0x71ba76863cc55f63, 0xb2644a48c516a487];
const LINHA_DE_COMANDO: [u64; 2] = [0x4b161536e598651e, 0xb390ad4a2f1f303a];
const ARVORE: [u64; 2] = [0xb40ddb48fb54bac7, 0x545081493f81ffb7];

/// Tipos do mapa de memória do protocolo.
pub mod tipo {
    pub const LIVRE: u64 = 0;
    pub const RESERVADO: u64 = 1;
    pub const ACPI_RECUPERAVEL: u64 = 2;
    pub const ACPI_NVS: u64 = 3;
    pub const DEFEITUOSO: u64 = 4;
    pub const CARREGADOR: u64 = 5;
    pub const NUCLEO_E_MODULOS: u64 = 6;
    pub const TELA: u64 = 7;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Entrada {
    pub base: u64,
    pub tamanho: u64,
    pub tipo: u64,
}

/// A tela que o UEFI deixou pronta.
pub struct Tela {
    pub fisico: u64,
    pub largura: u64,
    pub altura: u64,
    pub linha: u64,
    /// Vermelho, verde e azul: (bits, deslocamento).
    pub cores: [(u8, u8); 3],
    /// A tela do UEFI não dá acesso direto aos pontos (o virtio-gpu, por
    /// exemplo): `fisico` é uma cópia na memória, que vai para a tela pelo
    /// `Blt` do UEFI (`tela::mostrar`). O núcleo não a recebe; ele usa o
    /// driver da placa.
    pub copia: bool,
}

/// O que o carregador responde ao núcleo.
pub struct Respostas<'a> {
    pub hhdm: u64,
    pub tela: Option<&'a Tela>,
    /// O initrd: endereço físico e tamanho.
    pub initrd: (u64, u64),
    /// O `tar` de instalação, quando ligado da imagem (Etapa 11).
    pub instalacao: Option<(u64, u64)>,
    pub linha_de_comando: &'a str,
    pub rsdp: Option<u64>,
    pub arvore: Option<u64>,
    pub versao: &'a str,
}

#[repr(C)]
struct Arquivo {
    revisao: u64,
    endereco: u64,
    tamanho: u64,
    caminho: u64,
    texto: u64,
    tipo_midia: u32,
    _livre: u32,
    tftp_ip: u32,
    tftp_porta: u32,
    particao: u32,
    disco_mbr: u32,
    uuids: [u8; 48],
}

#[repr(C)]
struct QuadroV0 {
    endereco: u64,
    largura: u64,
    altura: u64,
    linha: u64,
    bits_por_ponto: u16,
    modelo: u8,
    vermelho: (u8, u8),
    verde: (u8, u8),
    azul: (u8, u8),
    _livre: [u8; 7],
    edid_tamanho: u64,
    edid: u64,
}

/// Endereço físico para o mapa direto.
fn alto(hhdm: u64, fisico: u64) -> u64 {
    hhdm + fisico
}

/// Um texto C (terminado em zero) na arena, pelo mapa direto.
fn texto(arena: &mut Arena, hhdm: u64, t: &str) -> u64 {
    alto(hhdm, arena.copiar(t.as_bytes()))
}

/// Responde aos pedidos que acha na imagem do núcleo. O mapa de memória é
/// respondido depois, por `responder_mapa`, que devolve onde fica a
/// resposta (o mapa só fica pronto ao sair dos serviços de boot).
pub fn responder(nucleo: &Nucleo, r: &Respostas, arena: &mut Arena) -> Option<u64> {
    let hhdm = r.hhdm;
    let mut resposta_mapa = None;
    let imagem = nucleo.fisico;
    for em in (0..nucleo.tamanho.saturating_sub(48)).step_by(8) {
        let ponteiro = (imagem + em) as *mut u64;
        // SEGURANÇA: `em + 48` está dentro da imagem do núcleo copiada.
        let ler = |i: usize| unsafe { ponteiro.add(i).read_unaligned() };
        if [ler(0), ler(1)] == REVISAO_BASE {
            // O núcleo pede uma revisão: grava a que vale e diz se atende.
            let pedida = ler(2);
            // SEGURANÇA: idem.
            unsafe {
                ponteiro.add(1).write_unaligned(pedida.min(MAIOR_REVISAO));
                if pedida <= MAIOR_REVISAO {
                    ponteiro.add(2).write_unaligned(0);
                }
            }
            continue;
        }
        if [ler(0), ler(1)] != COMUM {
            continue;
        }
        let id = [ler(2), ler(3)];
        let resposta = match id {
            INFO_CARREGADOR => {
                let nome = texto(arena, hhdm, "Upaon (gerenciador de boot próprio)");
                let versao = texto(arena, hhdm, r.versao);
                arena.guardar([0u64, nome, versao])
            }
            HHDM => arena.guardar([0u64, hhdm]),
            ENDERECO_NUCLEO => arena.guardar([0u64, nucleo.fisico, nucleo.virtual_]),
            LINHA_DE_COMANDO => {
                let linha = texto(arena, hhdm, r.linha_de_comando);
                arena.guardar([0u64, linha])
            }
            RSDP => match r.rsdp {
                Some(fisico) => arena.guardar([0u64, fisico]),
                None => continue,
            },
            ARVORE => match r.arvore {
                Some(fisico) => arena.guardar([0u64, alto(hhdm, fisico)]),
                None => continue,
            },
            QUADRO => match r.tela {
                Some(t) => {
                    let quadro = arena.guardar(QuadroV0 {
                        endereco: alto(hhdm, t.fisico),
                        largura: t.largura,
                        altura: t.altura,
                        linha: t.linha,
                        bits_por_ponto: 32,
                        modelo: 1,
                        vermelho: t.cores[0],
                        verde: t.cores[1],
                        azul: t.cores[2],
                        _livre: [0; 7],
                        edid_tamanho: 0,
                        edid: 0,
                    });
                    let lista = arena.guardar(alto(hhdm, quadro));
                    arena.guardar([0u64, 1, alto(hhdm, lista)])
                }
                None => continue,
            },
            MODULOS => {
                let vazio = texto(arena, hhdm, "");
                let mut modulo = |caminho: &str, (endereco, tamanho): (u64, u64)| {
                    let caminho = texto(arena, hhdm, caminho);
                    let arquivo = arena.guardar(Arquivo {
                        revisao: 0,
                        endereco: alto(hhdm, endereco),
                        tamanho,
                        caminho,
                        texto: vazio,
                        tipo_midia: 0,
                        _livre: 0,
                        tftp_ip: 0,
                        tftp_porta: 0,
                        particao: 0,
                        disco_mbr: 0,
                        uuids: [0; 48],
                    });
                    alto(hhdm, arquivo)
                };
                let mut lista = [modulo("/boot/initrd.tar", r.initrd), 0];
                let mut quantos = 1;
                if let Some(instalacao) = r.instalacao {
                    lista[1] = modulo("/boot/instalacao.tar", instalacao);
                    quantos = 2;
                }
                let lista = arena.guardar(lista);
                arena.guardar([0u64, quantos, alto(hhdm, lista)])
            }
            MAPA_MEMORIA => {
                let resposta = arena.guardar([0u64, 0, 0]);
                resposta_mapa = Some(resposta);
                resposta
            }
            _ => continue,
        };
        // SEGURANÇA: o ponteiro da resposta é o sexto número do pedido.
        unsafe { ponteiro.add(5).write_unaligned(alto(hhdm, resposta)) };
    }
    resposta_mapa
}

/// Preenche a resposta do mapa de memória com `entradas`, gravadas na
/// arena (já reservada: depois de sair dos serviços de boot não dá para
/// reservar memória do UEFI, mas a arena é nossa).
pub fn responder_mapa(arena: &mut Arena, hhdm: u64, resposta: u64, entradas: &[Entrada]) {
    let lista = arena.reservar(entradas.len() as u64 * 8, 8);
    for (i, e) in entradas.iter().enumerate() {
        let entrada = arena.guardar(Entrada {
            base: e.base,
            tamanho: e.tamanho,
            tipo: e.tipo,
        });
        // SEGURANÇA: `lista` tem lugar para todas as entradas.
        unsafe { (lista as *mut u64).add(i).write(alto(hhdm, entrada)) };
    }
    // SEGURANÇA: a resposta foi reservada por `responder`.
    unsafe { (resposta as *mut [u64; 3]).write([0, entradas.len() as u64, alto(hhdm, lista)]) };
}
