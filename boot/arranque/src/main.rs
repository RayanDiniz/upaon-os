//! `arranque`: o gerenciador de boot do Upaon, um programa UEFI em Rust
//! (`x86_64-unknown-uefi` e `aarch64-unknown-uefi`).
//!
//! Mostra a tela da ZinidTech com o menu das gerações (do disco
//! `upaon-dados`) e da imagem de boot, escolhe sozinho a geração em uso (ou
//! a anterior, se ela não ligou três vezes seguidas), confere a assinatura
//! Ed25519 do núcleo e do initrd, carrega o núcleo num endereço sorteado
//! (KASLR), monta as tabelas de páginas, sai dos serviços de boot do UEFI e
//! pula para o núcleo respondendo aos mesmos pedidos que o Limine responde
//! (ver `limine.rs`), então o núcleo não muda. O Limine continua na imagem
//! como reserva, no menu.

#![no_std]
#![no_main]

extern crate alloc;

mod arena;
mod assinatura;
mod elf;
mod estado;
mod ext2;
#[cfg(target_arch = "x86_64")]
mod faltas;
mod instalacao;
mod limine;
mod paginas;
mod pular;
mod tela;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use uefi::boot::{self, MemoryType};
use uefi::mem::memory_map::MemoryMap;
use uefi::prelude::*;
use uefi::proto::console::gop::{GraphicsOutput, PixelFormat};
use uefi::proto::console::text::{Key, ScanCode};
use uefi::proto::rng::Rng;
use uefi::table::cfg::ConfigTableEntry;
use uefi::{CStr16, guid};

use arena::{Arena, PAGINA};
use limine::{Entrada, tipo};
use paginas::{Arvore, Tipo};

/// Onde começa o mapa direto da memória física, como no Limine.
const HHDM: u64 = 0xffff_8000_0000_0000;
/// O tamanho da pilha com que o núcleo começa.
const PILHA: u64 = 64 * 1024;
const VERSAO: &str = env!("CARGO_PKG_VERSION");

/// Escreve no console do UEFI (que o QEMU leva também para a serial).
macro_rules! dizer {
    ($($arg:tt)*) => {{
        let mut texto = String::new();
        let _ = write!(texto, $($arg)*);
        texto.push_str("\r\n");
        uefi::system::with_stdout(|saida| {
            let _ = saida.write_str(&texto);
        });
    }};
}

/// Quantas linhas de andamento já foram escritas na tela.
static PASSOS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Um passo depois de sair do UEFI: só na tela, que continua mapeada, sem
/// os serviços do UEFI (o console e o relógio já não existem).
fn passo_sem_uefi(tela: Option<&limine::Tela>, texto: &str) {
    serial(texto);
    if let Some(t) = tela.filter(|t| !t.copia) {
        let n = PASSOS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        tela::Pintor::novo(t).passo(n, texto);
    }
}

/// O mapa de memória que o UEFI entregou ao sair.
struct MapaFinal {
    inicio: *const u8,
    tamanho: usize,
    passo: usize,
}

impl MapaFinal {
    fn entradas(&self) -> impl Iterator<Item = uefi::mem::memory_map::MemoryDescriptor> + '_ {
        (0..self.tamanho / self.passo).map(move |i| {
            // SEGURANÇA: o UEFI escreveu `tamanho` bytes de descritores,
            // um a cada `passo` bytes.
            unsafe {
                (self.inicio.add(i * self.passo) as *const uefi::mem::memory_map::MemoryDescriptor)
                    .read_unaligned()
            }
        })
    }
}

/// Sai dos serviços de boot do UEFI, com várias tentativas: o
/// `ExitBootServices` recusa quando o mapa de memória mudou desde o
/// `GetMemoryMap`, e numa máquina lenta (o VirtualBox sobre o Hyper-V) os
/// eventos do próprio firmware mudam o mapa entre as duas chamadas. Cada
/// recusa aparece na tela; se nenhuma tentativa der certo, a mensagem fica
/// na tela em vez de a máquina reiniciar.
fn sair_do_uefi(tela: Option<&limine::Tela>) -> MapaFinal {
    const TENTATIVAS: usize = 20;
    // Lugar de sobra para o mapa: ele cresce um pouco entre as tentativas.
    let paginas = 32;
    let memoria = boot::allocate_pages(
        boot::AllocateType::AnyPages,
        MemoryType::LOADER_DATA,
        paginas,
    )
    .expect("sem memória para o mapa de memória");
    let buffer = memoria.as_ptr();
    let st = uefi::table::system_table_raw().expect("sem tabela do sistema");
    // SEGURANÇA: a tabela do sistema e a dos serviços de boot vêm do
    // firmware e valem até o `ExitBootServices` dar certo.
    let bs = unsafe { &*st.as_ref().boot_services };
    let imagem = boot::image_handle().as_ptr();
    passo_sem_uefi(
        tela,
        "lendo o mapa de memória e saindo dos serviços de boot",
    );
    for tentativa in 1..=TENTATIVAS {
        let mut tamanho = paginas * PAGINA as usize;
        let mut chave = 0usize;
        let mut passo = 0usize;
        let mut versao = 0u32;
        // SEGURANÇA: o buffer tem `tamanho` bytes, alinhado em página; os
        // outros ponteiros são variáveis locais. Depois de uma recusa do
        // `ExitBootServices` só se pode chamar o `GetMemoryMap` e o próprio
        // `ExitBootServices` de novo, e é só o que se chama aqui (o desenho
        // na tela é escrita direta na memória de vídeo).
        let lido = unsafe {
            (bs.get_memory_map)(
                &mut tamanho,
                buffer.cast(),
                &mut chave,
                &mut passo,
                &mut versao,
            )
        };
        if lido != Status::SUCCESS {
            passo_sem_uefi(
                tela,
                &alloc_livre::linha(format_args!(
                    "GetMemoryMap recusou, tentativa {tentativa} (código {:#x})",
                    lido.0
                )),
            );
            continue;
        }
        if tentativa == 1 {
            passo_sem_uefi(
                tela,
                &alloc_livre::linha(format_args!(
                    "mapa lido ({} entradas); chamando o ExitBootServices",
                    tamanho / passo.max(1)
                )),
            );
        }
        // SEGURANÇA: a chave é do mapa lido logo acima.
        let saida = unsafe { (bs.exit_boot_services)(imagem, chave) };
        if saida == Status::SUCCESS {
            return MapaFinal {
                inicio: buffer,
                tamanho,
                passo,
            };
        }
        passo_sem_uefi(
            tela,
            &alloc_livre::linha(format_args!(
                "ExitBootServices recusou, tentativa {tentativa} (código {:#x})",
                saida.0
            )),
        );
    }
    passo_sem_uefi(
        tela,
        "erro: o UEFI não deixou sair dos serviços de boot; desligue a máquina",
    );
    loop {
        core::hint::spin_loop();
    }
}

/// Texto sem pedir memória (depois de uma recusa do `ExitBootServices` não
/// dá para usar o alocador do UEFI).
mod alloc_livre {
    pub struct Linha {
        bytes: [u8; 96],
        usados: usize,
    }

    impl core::ops::Deref for Linha {
        type Target = str;
        fn deref(&self) -> &str {
            core::str::from_utf8(&self.bytes[..self.usados]).unwrap_or("")
        }
    }

    impl core::fmt::Write for Linha {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let n = s.len().min(self.bytes.len() - self.usados);
            self.bytes[self.usados..self.usados + n].copy_from_slice(&s.as_bytes()[..n]);
            self.usados += n;
            Ok(())
        }
    }

    pub fn linha(texto: core::fmt::Arguments) -> Linha {
        let mut l = Linha {
            bytes: [0; 96],
            usados: 0,
        };
        let _ = core::fmt::Write::write_fmt(&mut l, texto);
        l
    }
}

/// Escreve uma linha direto na primeira porta serial (COM1), sem o UEFI:
/// funciona antes e depois de sair dos serviços de boot. No VirtualBox, com
/// a porta serial 1 ligada num arquivo, as linhas ficam nesse arquivo,
/// junto com as do núcleo. Sem porta serial, as escritas se perdem.
fn serial(texto: &str) {
    #[cfg(target_arch = "x86_64")]
    for b in "arranque: ".bytes().chain(texto.bytes()).chain(*b"\r\n") {
        // SEGURANÇA: só lê o estado e escreve um byte na COM1 (0x3f8); sem
        // a porta, a leitura dá 0xff e a escrita não faz nada.
        unsafe {
            for _ in 0..100_000 {
                let estado: u8;
                core::arch::asm!("in al, dx", out("al") estado, in("dx") 0x3fdu16, options(nomem, nostack));
                if estado & 0x20 != 0 {
                    break;
                }
            }
            core::arch::asm!("out dx, al", in("dx") 0x3f8u16, in("al") b, options(nomem, nostack));
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = texto;
}

/// Escreve um passo na serial e na tela (ver `tela::Pintor::passo`).
fn passo(tela: Option<&limine::Tela>, texto: &str) {
    dizer!("Upaon: {texto}");
    serial(texto);
    if let Some(t) = tela {
        // A hora do relógio do aparelho, para ver se um passo está lento
        // ou parado.
        let hora = uefi::runtime::get_time()
            .map(|h| alloc::format!("{:02}:{:02}:{:02} ", h.hour(), h.minute(), h.second()))
            .unwrap_or_default();
        let n = PASSOS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        tela::Pintor::novo(t).passo(n, &alloc::format!("{hora}{texto}"));
    }
}

#[entry]
fn main() -> Status {
    match arrancar() {
        Ok(()) => Status::SUCCESS,
        Err(erro) => {
            let texto = alloc::format!("erro: {erro}");
            passo(tela().as_ref(), &texto);
            boot::stall(core::time::Duration::from_secs(30));
            Status::LOAD_ERROR
        }
    }
}

/// Lê um arquivo da partição de onde o gerenciador de boot foi carregado.
fn ler(caminho: &str) -> Result<Vec<u8>, String> {
    let sfs = boot::get_image_file_system(boot::image_handle())
        .map_err(|e| alloc::format!("não achei a partição de boot: {e:?}"))?;
    let mut fs = uefi::fs::FileSystem::new(sfs);
    let mut nome = [0u16; 128];
    let nome = CStr16::from_str_with_buf(caminho, &mut nome)
        .map_err(|_| alloc::format!("caminho inválido: {caminho}"))?;
    fs.read(nome)
        .map_err(|e| alloc::format!("não consegui ler {caminho}: {e:?}"))
}

/// Números sorteados: o gerador do UEFI, se houver, misturado com o relógio
/// do processador.
fn sortear() -> u64 {
    let mut bytes = [0u8; 8];
    if let Ok(h) = boot::get_handle_for_protocol::<Rng>()
        && let Ok(mut rng) = boot::open_protocol_exclusive::<Rng>(h)
    {
        let _ = rng.get_rng(None, &mut bytes);
    }
    let relogio: u64;
    #[cfg(target_arch = "x86_64")]
    // SEGURANÇA: só lê o contador do processador.
    unsafe {
        relogio = core::arch::x86_64::_rdtsc();
    }
    #[cfg(target_arch = "aarch64")]
    // SEGURANÇA: só lê o contador do processador.
    unsafe {
        core::arch::asm!("mrs {}, cntvct_el0", out(reg) relogio);
    }
    let contagem = boot::get_next_monotonic_count().unwrap_or(0);
    u64::from_le_bytes(bytes)
        ^ relogio.rotate_left(17)
        ^ contagem.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// A tela do UEFI no modo em uso.
fn tela() -> Option<limine::Tela> {
    tela_no_modo(None, &mut Vec::new())
}

/// A tela do UEFI. Com acesso direto aos pontos, o desenho vai direto
/// para ela; sem (o virtio-gpu do QEMU só deixa copiar com `Blt`), o
/// desenho fica numa cópia na memória (`copia`). Com `desejada` (a
/// resolução de `config/tela.toml`, Etapa 12e), troca para ela se o
/// firmware a tiver; em `modos`, deixa as resoluções que o firmware aceita.
fn tela_no_modo(
    desejada: Option<(usize, usize)>,
    modos: &mut Vec<(usize, usize)>,
) -> Option<limine::Tela> {
    let h = boot::get_handle_for_protocol::<GraphicsOutput>().ok()?;
    let mut gop = boot::open_protocol_exclusive::<GraphicsOutput>(h).ok()?;
    let atual = gop.current_mode_info();
    let formato_bom = |f: PixelFormat| {
        matches!(
            f,
            PixelFormat::Rgb | PixelFormat::Bgr | PixelFormat::BltOnly
        )
    };
    modos.extend(
        gop.modes()
            .filter(|m| formato_bom(m.info().pixel_format()))
            .map(|m| m.info().resolution()),
    );
    // A resolução que a pessoa escolheu, se o firmware tiver; senão,
    // escolhe de novo o modo em uso, como o Limine faz: no VirtualBox
    // (VMSVGA), sem isso a tela pode parar de mostrar o que o núcleo
    // desenha depois de sair do UEFI.
    let escolhido = desejada
        .and_then(|d| {
            gop.modes()
                .find(|m| m.info().resolution() == d && formato_bom(m.info().pixel_format()))
        })
        .or_else(|| {
            gop.modes().find(|m| {
                m.info().resolution() == atual.resolution()
                    && m.info().pixel_format() == atual.pixel_format()
            })
        });
    if let Some(m) = escolhido {
        let _ = gop.set_mode(&m);
    }
    let modo = gop.current_mode_info();
    let (largura, altura) = modo.resolution();
    let (cores, fisico, linha, copia) = match modo.pixel_format() {
        PixelFormat::Rgb => (
            [(8, 0), (8, 8), (8, 16)],
            gop.frame_buffer().as_mut_ptr() as u64,
            modo.stride() as u64 * 4,
            false,
        ),
        PixelFormat::Bgr => (
            [(8, 16), (8, 8), (8, 0)],
            gop.frame_buffer().as_mut_ptr() as u64,
            modo.stride() as u64 * 4,
            false,
        ),
        PixelFormat::BltOnly => {
            let bytes = largura * altura * 4;
            let paginas = bytes.div_ceil(PAGINA as usize);
            let memoria = boot::allocate_pages(
                boot::AllocateType::AnyPages,
                boot::MemoryType::LOADER_DATA,
                paginas,
            )
            .ok()?;
            // O `Blt` usa azul, verde, vermelho e um byte sem uso.
            (
                [(8, 16), (8, 8), (8, 0)],
                memoria.as_ptr() as u64,
                largura as u64 * 4,
                true,
            )
        }
        _ => return None,
    };
    Some(limine::Tela {
        fisico,
        largura: largura as u64,
        altura: altura as u64,
        linha,
        cores,
        copia,
    })
}

/// As tabelas de configuração do UEFI: o RSDP do ACPI e a árvore de
/// dispositivos.
fn tabelas_do_firmware() -> (Option<u64>, Option<u64>) {
    const ARVORE: uefi::Guid = guid!("b1b621d5-f19c-41a5-830b-d9152c69aae0");
    uefi::system::with_config_table(|tabelas| {
        let achar = |guid| {
            tabelas
                .iter()
                .find(|t| t.guid == guid)
                .map(|t| t.address as u64)
        };
        (
            achar(ConfigTableEntry::ACPI2_GUID).or(achar(ConfigTableEntry::ACPI_GUID)),
            achar(ARVORE),
        )
    })
}

fn tipo_no_protocolo(t: MemoryType) -> u64 {
    match t {
        MemoryType::CONVENTIONAL
        | MemoryType::BOOT_SERVICES_CODE
        | MemoryType::BOOT_SERVICES_DATA => tipo::LIVRE,
        MemoryType::LOADER_CODE | MemoryType::LOADER_DATA => tipo::CARREGADOR,
        MemoryType::ACPI_RECLAIM => tipo::ACPI_RECUPERAVEL,
        MemoryType::ACPI_NON_VOLATILE => tipo::ACPI_NVS,
        MemoryType::UNUSABLE => tipo::DEFEITUOSO,
        _ => tipo::RESERVADO,
    }
}

/// O que é memória de verdade (e entra no mapa direto).
fn e_memoria(t: MemoryType) -> bool {
    !matches!(
        t,
        MemoryType::MMIO | MemoryType::MMIO_PORT_SPACE | MemoryType::RESERVED
    ) && t != MemoryType::PERSISTENT_MEMORY
}

/// De onde vêm o núcleo e o initrd.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origem {
    /// A partição de boot (a imagem gravada no pendrive ou no CD).
    Imagem,
    /// Uma geração do disco de dados.
    Geracao(u32),
}

/// Uma linha do menu.
struct Item {
    titulo: String,
    origem: Origem,
    monitor: bool,
    limine: bool,
    /// Liga só o primeiro processador (`processadores=1`), para máquinas
    /// virtuais em que acordar os outros derruba a máquina.
    um_processador: bool,
    /// `modo=teste` ou `modo=instalar` (Etapa 12d): só na imagem.
    modo: Option<&'static str>,
    /// Fica no submenu "Opções avançadas".
    avancado: bool,
}

/// Os arquivos de um núcleo: núcleo, initrd, assinatura e lista de chaves.
struct Arquivos {
    nucleo: Vec<u8>,
    initrd: Vec<u8>,
}

fn ler_origem(origem: Origem, disco: Option<&ext2::Disco>) -> Result<Arquivos, String> {
    let lidos: [Vec<u8>; 5] = match origem {
        Origem::Imagem => [
            ler("\\boot\\nucleo.elf")?,
            ler("\\boot\\initrd.tar")?,
            ler("\\boot\\nucleo.sig")?,
            ler("\\boot\\chaves.toml")?,
            ler("\\boot\\chaves.sig")?,
        ],
        Origem::Geracao(n) => {
            let disco = disco.ok_or("sem o disco de dados")?;
            let mut lidos: [Vec<u8>; 5] = Default::default();
            for (i, nome) in [
                "nucleo.elf",
                "initrd.tar",
                "nucleo.sig",
                "chaves.toml",
                "chaves.sig",
            ]
            .iter()
            .enumerate()
            {
                lidos[i] = disco
                    .ler_arquivo(&alloc::format!("sistema/geracoes/{n}/boot/{nome}"))
                    .ok_or_else(|| alloc::format!("a geração {n} não tem boot/{nome}"))?;
            }
            lidos
        }
    };
    let [nucleo, initrd, sig, chaves, chaves_sig] = lidos;
    let texto = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    assinatura::conferir(
        &nucleo,
        &initrd,
        &texto(&sig),
        &texto(&chaves),
        &texto(&chaves_sig),
    )?;
    Ok(Arquivos { nucleo, initrd })
}

/// `espera`, `padrao` e `imagem` de `boot/arranque.toml`.
fn configuracao() -> (u64, String, bool) {
    let blocos = ler("\\boot\\arranque.toml")
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| libupa::texto::ler(&t).ok());
    let bloco = blocos.as_ref().and_then(|b| b.first());
    let espera = bloco
        .and_then(|b| b.valor("espera"))
        .and_then(|v| v.numero())
        .unwrap_or(3);
    let padrao = bloco
        .and_then(|b| b.texto("padrao"))
        .unwrap_or("upaon")
        .into();
    let imagem = bloco
        .and_then(|b| b.valor("imagem"))
        .is_some_and(|v| v.logico() == Some(true));
    (espera, padrao, imagem)
}

/// Mostra o menu (na tela e no console) e espera `espera` segundos; as
/// setas mudam a escolha, Enter liga, e qualquer tecla para a contagem. Os
/// itens avançados ficam num submenu, que "Opções avançadas" abre e
/// "Voltar" fecha; o menu começa na parte da escolha padrão.
fn menu(itens: &[Item], escolhido: usize, espera: u64, tela: Option<&limine::Tela>) -> usize {
    const AVANCADAS: &str = "Opções avançadas";
    const VOLTAR: &str = "Voltar";
    // Os itens de uma parte do menu, com a linha que troca de parte no fim.
    let parte = |avancado: bool| -> (Vec<Option<usize>>, Vec<&str>) {
        let mut indices: Vec<Option<usize>> = itens
            .iter()
            .enumerate()
            .filter(|(_, i)| i.avancado == avancado)
            .map(|(n, _)| Some(n))
            .collect();
        indices.push(None);
        let titulos = indices
            .iter()
            .map(|i| match i {
                Some(n) => itens[*n].titulo.as_str(),
                None if avancado => VOLTAR,
                None => AVANCADAS,
            })
            .collect();
        (indices, titulos)
    };
    let mut avancado = itens[escolhido].avancado;
    let (mut indices, mut titulos) = parte(avancado);
    let mut cursor = indices
        .iter()
        .position(|i| *i == Some(escolhido))
        .unwrap_or(0);
    dizer!("Upaon: menu de boot");
    for (n, i) in itens.iter().enumerate().filter(|(_, i)| !i.avancado) {
        dizer!("  {} {}", if n == escolhido { '>' } else { ' ' }, i.titulo);
    }
    dizer!("  {AVANCADAS}:");
    for (n, i) in itens.iter().enumerate().filter(|(_, i)| i.avancado) {
        dizer!(
            "    {} {}",
            if n == escolhido { '>' } else { ' ' },
            i.titulo
        );
    }
    let pintor = tela.map(tela::Pintor::novo);
    let topo = pintor.as_ref().map(|p| p.abertura()).unwrap_or(0);
    let rodape = "Setas: escolher   Enter: ligar";
    let mut linhas_antes = titulos.len();
    if let Some(p) = &pintor {
        p.menu(topo, &titulos, cursor, rodape, linhas_antes);
        p.mostrar();
    }
    let mut decimos = espera * 10;
    let mut contando = true;
    loop {
        if contando && decimos == 0 {
            if let Some(n) = indices[cursor] {
                return n;
            }
            return escolhido;
        }
        let tecla = uefi::system::with_stdin(|entrada| entrada.read_key())
            .ok()
            .flatten();
        match tecla {
            Some(Key::Special(ScanCode::UP)) => {
                cursor = cursor.checked_sub(1).unwrap_or(indices.len() - 1);
                contando = false;
            }
            Some(Key::Special(ScanCode::DOWN)) => {
                cursor = (cursor + 1) % indices.len();
                contando = false;
            }
            Some(Key::Printable(c)) if u16::from(c) == 13 => match indices[cursor] {
                Some(n) => return n,
                None => {
                    // Troca de parte.
                    contando = false;
                    avancado = !avancado;
                    linhas_antes = linhas_antes.max(titulos.len());
                    (indices, titulos) = parte(avancado);
                    cursor = 0;
                }
            },
            Some(_) => contando = false,
            None => {
                boot::stall(core::time::Duration::from_millis(100));
                decimos = decimos.saturating_sub(1);
                continue;
            }
        }
        if let Some(p) = &pintor {
            p.menu(topo, &titulos, cursor, rodape, linhas_antes);
            p.mostrar();
            linhas_antes = titulos.len();
        }
    }
}

/// Liga o Limine de reserva (`EFI/UPAON/LIMINE.EFI` da mesma partição).
fn ligar_limine() -> Result<(), String> {
    use uefi::proto::device_path::DevicePath;
    use uefi::proto::device_path::build::{self, DevicePathBuilder};
    use uefi::proto::loaded_image::LoadedImage;
    let imagem = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle())
        .map_err(|e| alloc::format!("{e:?}"))?;
    let aparelho = imagem.device().ok_or("sem a partição de boot")?;
    let caminho = boot::open_protocol_exclusive::<DevicePath>(aparelho)
        .map_err(|e| alloc::format!("{e:?}"))?;
    let mut espaco = Vec::new();
    let mut construtor = DevicePathBuilder::with_vec(&mut espaco);
    for no in caminho.node_iter() {
        construtor = construtor.push(&no).map_err(|e| alloc::format!("{e:?}"))?;
    }
    let completo = construtor
        .push(&build::media::FilePath {
            path_name: uefi::cstr16!("\\EFI\\UPAON\\LIMINE.EFI"),
        })
        .and_then(|c| c.finalize())
        .map_err(|e| alloc::format!("{e:?}"))?;
    let filho = boot::load_image(
        boot::image_handle(),
        boot::LoadImageSource::FromDevicePath {
            device_path: completo,
            boot_policy: uefi::proto::BootPolicy::ExactMatch,
        },
    )
    .map_err(|e| alloc::format!("não consegui carregar o Limine: {e:?}"))?;
    drop(caminho);
    drop(imagem);
    boot::start_image(filho).map_err(|e| alloc::format!("o Limine parou: {e:?}"))
}

fn arrancar() -> Result<(), String> {
    dizer!("Upaon: gerenciador de boot {VERSAO}");
    #[cfg(target_arch = "aarch64")]
    if pular::nivel() != 1 {
        return Err(alloc::format!(
            "o UEFI roda no EL{}, e o Upaon ainda só liga a partir do EL1",
            pular::nivel()
        ));
    }
    let (espera, padrao, imagem) = configuracao();

    // As gerações do disco de dados, da mais nova para a mais velha.
    let disco = ext2::Disco::achar();
    // A resolução escolhida nas Configurações (Etapa 12e): `resolucao =
    // "1920x1080"` em `config/tela.toml` do disco de dados.
    let desejada = disco
        .as_ref()
        .and_then(|d| d.ler_arquivo("config/tela.toml"))
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| {
            t.lines().find_map(|l| {
                let (chave, valor) = l.split('#').next()?.split_once('=')?;
                if chave.trim() != "resolucao" {
                    return None;
                }
                let (l, a) = valor.trim().trim_matches('"').split_once('x')?;
                Some((l.trim().parse().ok()?, a.trim().parse().ok()?))
            })
        });
    let mut modos = Vec::new();
    let tela = tela_no_modo(desejada, &mut modos);
    let mut geracoes: Vec<u32> = disco
        .as_ref()
        .and_then(|d| d.listar("sistema/geracoes"))
        .unwrap_or_default()
        .iter()
        .filter_map(|n| n.parse().ok())
        .filter(|n| {
            disco
                .as_ref()
                .and_then(|d| d.listar(&alloc::format!("sistema/geracoes/{n}/boot")))
                .is_some_and(|l| l.iter().any(|a| a == "nucleo.elf"))
        })
        .collect();
    geracoes.sort_unstable_by(|a, b| b.cmp(a));
    let ler_numero = |caminho: &str, base: u32| {
        disco
            .as_ref()
            .and_then(|d| d.ler_arquivo(caminho))
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|t| u64::from_str_radix(t.trim(), base).ok())
    };
    let em_uso = ler_numero("sistema/geracao", 10).map(|n| n as u32);
    let mut estado = estado::Estado::ler();
    if estado.id != 0 && ler_numero("sistema/partida-ok", 16) == Some(estado.id) {
        estado.tentativas = 0;
    }
    if estado.tentativas >= estado::MAXIMO_TENTATIVAS && estado.ultima != 0 {
        if estado.defeito != estado.ultima {
            dizer!(
                "Upaon: a geração {} não ligou {} vezes seguidas; voltando para a anterior",
                estado.ultima,
                estado::MAXIMO_TENTATIVAS
            );
        }
        estado.defeito = estado.ultima;
    }
    // A ordem de tentar: a em uso, depois as mais velhas que ela, sem a que
    // não ligou; por fim, a imagem de boot.
    let mut ordem: Vec<Origem> = Vec::new();
    if let Some(n) = em_uso.filter(|n| geracoes.contains(n)) {
        ordem.push(Origem::Geracao(n));
        ordem.extend(
            geracoes
                .iter()
                .filter(|g| **g < n)
                .map(|g| Origem::Geracao(*g)),
        );
    } else {
        ordem.extend(geracoes.iter().map(|g| Origem::Geracao(*g)));
    }
    ordem.retain(|o| *o != Origem::Geracao(estado.defeito));
    ordem.push(Origem::Imagem);

    // O menu (Etapa 12d): à vista, só o que uma pessoa usa. Na imagem,
    // testar e instalar; com o Upaon no disco, "Upaon", que liga a geração
    // em uso (ou, no primeiro boot, o núcleo da partição de boot). O resto
    // fica em "Opções avançadas": as gerações, para voltar a uma anterior,
    // e as reservas.
    let item = |titulo: String, origem: Origem, avancado: bool| Item {
        titulo,
        origem,
        monitor: false,
        limine: false,
        um_processador: false,
        modo: None,
        avancado,
    };
    let mut itens: Vec<Item> = Vec::new();
    if imagem {
        for (titulo, modo) in [
            ("Testar o Upaon", "teste"),
            ("Instalar o Upaon", "instalar"),
        ] {
            itens.push(Item {
                modo: Some(modo),
                ..item(titulo.into(), Origem::Imagem, false)
            });
        }
    }
    if !imagem || disco.is_some() {
        itens.push(item("Upaon".into(), ordem[0], false));
    }
    for g in &geracoes {
        let mut titulo = alloc::format!("Upaon, geração {g}");
        if Some(*g) == em_uso {
            titulo += " (em uso)";
        }
        if *g == estado.defeito {
            titulo += " (não ligou)";
        }
        itens.push(item(titulo, Origem::Geracao(*g), true));
    }
    itens.push(Item {
        um_processador: true,
        ..item("Upaon, com um processador só".into(), ordem[0], true)
    });
    itens.push(Item {
        monitor: true,
        ..item("Monitor do núcleo (testes)".into(), Origem::Imagem, true)
    });
    itens.push(Item {
        limine: true,
        ..item("Limine (reserva)".into(), Origem::Imagem, true)
    });
    let padrao_indice = match padrao.as_str() {
        "monitor" => itens.iter().position(|i| i.monitor),
        "limine" => itens.iter().position(|i| i.limine),
        // Na imagem, sem disco do Upaon no computador: testar.
        _ if imagem && disco.is_none() => itens.iter().position(|i| i.modo == Some("teste")),
        _ => itens.iter().position(|i| {
            !i.avancado && !i.monitor && !i.limine && !i.um_processador && i.modo.is_none()
        }),
    }
    .unwrap_or(0);
    let escolha = menu(&itens, padrao_indice, espera, tela.as_ref());
    let item = &itens[escolha];
    passo(
        tela.as_ref(),
        &alloc::format!("{}: lendo o núcleo", item.titulo),
    );
    if item.limine {
        return ligar_limine();
    }

    // Tenta a escolhida; se o núcleo dela não passa na conferência, segue a
    // ordem a partir dela.
    let mut tentar: Vec<Origem> = alloc::vec![item.origem];
    if let Some(i) = ordem.iter().position(|o| *o == item.origem) {
        tentar.extend(ordem[i + 1..].iter().copied());
    } else if !item.monitor {
        tentar.extend(ordem.iter().copied());
    }
    let (origem, arquivos) = {
        let mut achado = None;
        for origem in tentar {
            match ler_origem(origem, disco.as_ref()) {
                Ok(a) => {
                    achado = Some((origem, a));
                    break;
                }
                Err(e) => match origem {
                    Origem::Geracao(n) => dizer!("Upaon: recusei a geração {n}: {e}"),
                    Origem::Imagem => dizer!("Upaon: recusei o núcleo da imagem de boot: {e}"),
                },
            }
        }
        achado.ok_or("nenhum núcleo passou na conferência; não vou ligar")?
    };

    let id = sortear() | 1;
    let geracao = match origem {
        Origem::Geracao(n) => n,
        Origem::Imagem => 0,
    };
    estado.tentativas = if estado.ultima == geracao && geracao != 0 {
        estado.tentativas + 1
    } else {
        1
    };
    estado.ultima = geracao;
    estado.id = id;
    estado.gravar();
    let mut linha_de_comando = alloc::format!("partida={id:x}");
    if !modos.is_empty() {
        modos.sort_unstable();
        modos.dedup();
        let lista: Vec<String> = modos
            .iter()
            .take(40)
            .map(|(l, a)| alloc::format!("{l}x{a}"))
            .collect();
        linha_de_comando += &alloc::format!(" modos={}", lista.join(","));
    }
    if geracao != 0 {
        linha_de_comando += &alloc::format!(" geracao={geracao}");
    }
    if item.monitor {
        linha_de_comando += " monitor";
    }
    if item.um_processador {
        linha_de_comando += " processadores=1";
    }
    if let Some(modo) = item.modo {
        linha_de_comando += &alloc::format!(" modo={modo}");
        dizer!("Upaon: {}", item.titulo);
    }
    match origem {
        Origem::Geracao(n) => dizer!("Upaon: ligando a geração {n} (assinatura conferida)"),
        Origem::Imagem => dizer!("Upaon: ligando a imagem de boot (assinatura conferida)"),
    }
    let Arquivos {
        nucleo: nucleo_elf,
        initrd: initrd_arquivo,
    } = arquivos;

    passo(tela.as_ref(), "assinatura conferida; carregando o núcleo");
    let nucleo = elf::carregar(&nucleo_elf, sortear(), &|t| passo(tela.as_ref(), t))?;
    passo(
        tela.as_ref(),
        &alloc::format!(
            "núcleo carregado em {:#x}; reservando {} KiB para o initrd",
            nucleo.fisico,
            initrd_arquivo.len() / 1024
        ),
    );
    drop(nucleo_elf);
    let paginas_initrd = (initrd_arquivo.len() as u64).div_ceil(PAGINA) as usize;
    let initrd = arena::reservar_paginas(paginas_initrd.max(1), arena::Uso::Nucleo)
        .map_err(|e| alloc::format!("sem memória para o initrd: {e:?}"))?;
    // SEGURANÇA: as páginas foram reservadas para o initrd inteiro.
    unsafe {
        core::ptr::copy_nonoverlapping(
            initrd_arquivo.as_ptr(),
            initrd as *mut u8,
            initrd_arquivo.len(),
        )
    };
    let tamanho_initrd = initrd_arquivo.len() as u64;
    drop(initrd_arquivo);
    passo(
        tela.as_ref(),
        &alloc::format!("initrd copiado para {initrd:#x}"),
    );

    // Ligando da imagem, o que o instalador grava no disco vai junto, se a
    // imagem tiver (Etapa 11). Sem ele, o sistema liga igual.
    // A imagem traz a lista do que vai no `tar` (ver `instalacao.rs`); uma
    // imagem antiga traz o `tar` pronto.
    if origem == Origem::Imagem {
        passo(tela.as_ref(), "montando a instalação");
    }
    let instalacao = match origem {
        Origem::Imagem => match instalacao::montar(ler) {
            Some(Ok(tar)) => Some(tar),
            Some(Err(e)) => {
                dizer!("Upaon: não montei a instalação ({e}); ligando sem ela");
                None
            }
            None => ler("\\boot\\instalacao.tar").ok(),
        },
        Origem::Geracao(_) => None,
    };
    let instalacao = match instalacao {
        Some(dados) if !dados.is_empty() => {
            let paginas = (dados.len() as u64).div_ceil(PAGINA) as usize;
            match arena::reservar_paginas(paginas, arena::Uso::Nucleo) {
                Ok(endereco) => {
                    // SEGURANÇA: as páginas foram reservadas para o tar inteiro.
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            dados.as_ptr(),
                            endereco as *mut u8,
                            dados.len(),
                        )
                    };
                    Some((endereco, dados.len() as u64))
                }
                Err(e) => {
                    dizer!("Upaon: sem memória para a instalação ({e:?}); ligando sem ela");
                    None
                }
            }
        }
        _ => None,
    };

    let (rsdp, arvore) = tabelas_do_firmware();

    // Até onde vai a memória, para o mapa direto e o mapa no próprio
    // endereço.
    let mapa = boot::memory_map(MemoryType::LOADER_DATA)
        .map_err(|e| alloc::format!("sem o mapa de memória: {e:?}"))?;
    let fim_memoria = mapa
        .entries()
        .filter(|d| e_memoria(d.ty))
        .map(|d| d.phys_start + d.page_count * PAGINA)
        .max()
        .unwrap_or(0);
    let entradas_uefi = mapa.entries().count();
    drop(mapa);

    // Arena: uma página de tabela intermediária a cada 1 GiB em cada árvore
    // (mais as do núcleo), respostas, mapa de memória e a pilha.
    let gibs = fim_memoria.div_ceil(1 << 30) as usize + 1;
    let paginas_arena = 64
        + 4 * gibs
        + (nucleo.tamanho / PAGINA) as usize / 512
        + 4
        + (PILHA / PAGINA) as usize
        + (entradas_uefi + 64) * 32 / PAGINA as usize;
    passo(
        tela.as_ref(),
        &alloc::format!(
            "memória até {:#x} ({} entradas); montando as tabelas de páginas",
            fim_memoria,
            entradas_uefi
        ),
    );
    let mut arena = Arena::nova(paginas_arena)
        .map_err(|e| alloc::format!("sem memória para o gerenciador de boot: {e:?}"))?;

    // O núcleo só recebe a tela com acesso direto aos pontos.
    let tela_do_nucleo = tela.as_ref().filter(|t| !t.copia);
    let respostas = limine::Respostas {
        hhdm: HHDM,
        tela: tela_do_nucleo,
        initrd: (initrd, tamanho_initrd),
        instalacao,
        linha_de_comando: &linha_de_comando,
        rsdp,
        arvore,
        versao: VERSAO,
    };
    let resposta_mapa = limine::responder(&nucleo, &respostas, &mut arena);

    let mut alta = Arvore::nova(&mut arena);
    #[cfg(target_arch = "aarch64")]
    let mut baixa = Arvore::nova(&mut arena);
    #[cfg(target_arch = "x86_64")]
    let baixa = &mut alta as *mut Arvore;
    let pilha = arena.reservar(PILHA, 16);
    {
        #[cfg(target_arch = "x86_64")]
        // SEGURANÇA: no x86_64 as duas metades ficam na mesma árvore; os
        // dois nomes nunca são usados ao mesmo tempo numa expressão.
        let baixa = unsafe { &mut *baixa };
        baixa.mapear_grande(&mut arena, 0, 0, fim_memoria, Tipo::Normal);
    }
    alta.mapear_grande(&mut arena, HHDM, 0, fim_memoria, Tipo::Normal);
    if let Some(t) = tela_do_nucleo {
        alta.mapear_grande(
            &mut arena,
            HHDM + t.fisico,
            t.fisico,
            t.linha * t.altura,
            Tipo::Normal,
        );
    }
    alta.mapear(&mut arena, nucleo.virtual_, nucleo.fisico, nucleo.tamanho);

    passo(
        tela.as_ref(),
        &alloc::format!(
            "núcleo em {:#x}, saindo do UEFI{}",
            nucleo.virtual_,
            if tela_do_nucleo.is_some() {
                ""
            } else {
                " (o núcleo fica sem a tela)"
            }
        ),
    );
    #[cfg(target_arch = "aarch64")]
    pular::sincronizar_caches(nucleo.fisico, nucleo.fisico + nucleo.tamanho);

    // Lugar para o mapa de memória, antes de sair (depois não dá para
    // pedir memória ao UEFI).
    let mut entradas: Vec<Entrada> = Vec::with_capacity(entradas_uefi + 64);
    let mapa = sair_do_uefi(tela.as_ref());
    passo_sem_uefi(tela.as_ref(), "saí do UEFI; montando o mapa de memória");
    for d in mapa.entradas() {
        let entrada = Entrada {
            base: d.phys_start,
            tamanho: d.page_count * PAGINA,
            tipo: tipo_no_protocolo(d.ty),
        };
        if entradas.len() == entradas.capacity() {
            break;
        }
        entradas.push(entrada);
    }
    // Os pedaços do núcleo vieram do UEFI como `LOADER_DATA`, às vezes
    // juntos com outros: cada um ganha a sua entrada de "núcleo e módulos".
    for (base, tamanho) in arena::do_nucleo() {
        let Some(i) = entradas
            .iter()
            .position(|e| e.base <= base && base + tamanho <= e.base + e.tamanho)
        else {
            continue;
        };
        if entradas.len() + 2 > entradas.capacity() {
            break;
        }
        let e = entradas[i];
        entradas[i] = Entrada {
            base,
            tamanho,
            tipo: tipo::NUCLEO_E_MODULOS,
        };
        if base > e.base {
            entradas.push(Entrada {
                base: e.base,
                tamanho: base - e.base,
                tipo: e.tipo,
            });
        }
        if base + tamanho < e.base + e.tamanho {
            entradas.push(Entrada {
                base: base + tamanho,
                tamanho: e.base + e.tamanho - (base + tamanho),
                tipo: e.tipo,
            });
        }
    }
    if let Some(t) = tela_do_nucleo
        && entradas.len() < entradas.capacity()
    {
        entradas.push(Entrada {
            base: t.fisico,
            tamanho: (t.linha * t.altura).next_multiple_of(PAGINA),
            tipo: tipo::TELA,
        });
    }
    entradas.sort_unstable_by_key(|e| e.base);
    // Junta vizinhas do mesmo tipo (o mapa do UEFI vem bem picado).
    let mut juntas: usize = 0;
    for i in 0..entradas.len() {
        if juntas > 0 {
            let anterior = &entradas[juntas - 1];
            if anterior.tipo == entradas[i].tipo
                && anterior.base + anterior.tamanho == entradas[i].base
            {
                entradas[juntas - 1].tamanho += entradas[i].tamanho;
                continue;
            }
        }
        entradas.swap(juntas, i);
        juntas += 1;
    }
    entradas.truncate(juntas);
    if let Some(resposta) = resposta_mapa {
        limine::responder_mapa(&mut arena, HHDM, resposta, &entradas);
    }
    let raiz_baixa = {
        #[cfg(target_arch = "aarch64")]
        {
            baixa.raiz
        }
        #[cfg(target_arch = "x86_64")]
        {
            alta.raiz
        }
    };
    let pulo = pular::Pulo {
        raiz: alta.raiz,
        raiz_baixa,
        pilha: HHDM + pilha + PILHA,
        entrada: nucleo.entrada,
    };
    #[cfg(target_arch = "x86_64")]
    faltas::ligar(tela_do_nucleo, HHDM);
    passo_sem_uefi(tela.as_ref(), "pulando para o núcleo");
    // SEGURANÇA: as tabelas mapeiam este código (memória no próprio
    // endereço), a pilha (mapa direto) e o núcleo.
    unsafe { pular::pular(&pulo) }
}
