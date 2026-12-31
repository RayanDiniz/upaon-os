//! Placa de vídeo virtio (virtio-gpu) do QEMU, só a parte 2D (Etapa 10).
//!
//! O firmware UEFI desenha na tela do virtio-gpu enquanto o gerenciador de
//! boot roda, mas a desliga quando o Upaon sai do UEFI. Então o driver cria
//! uma imagem (um "recurso") do tamanho da tela, com a memória por trás
//! dela na RAM, e põe essa imagem na saída de vídeo. O console e o `vitral`
//! desenham nessa memória; `enviar` copia um retângulo para o recurso
//! (`TRANSFER_TO_HOST_2D`) e pede para mostrar (`RESOURCE_FLUSH`).
//!
//! Especificação: seção 5.7 de
//! <https://docs.oasis-open.org/virtio/virtio/v1.2/virtio-v1.2.html>

use super::pci::Funcao;
use super::virtio::{self, Fila, Pedaco, Transporte};
use crate::memoria::{self, TAMANHO_PAGINA, fisica};
use crate::trava::Trava;

pub fn reconhece(funcao: &Funcao) -> bool {
    // 0x1050: virtio-gpu (só virtio 1.0).
    funcao.fabricante == virtio::FABRICANTE && funcao.id == 0x1050
}

// Comandos e respostas.
const PEGAR_TELAS: u32 = 0x0100;
const CRIAR_RECURSO_2D: u32 = 0x0101;
const SOLTAR_RECURSO: u32 = 0x0102;
const LIGAR_SAIDA: u32 = 0x0103;
const MOSTRAR: u32 = 0x0104;
const COPIAR_PARA_O_RECURSO: u32 = 0x0105;
const LIGAR_MEMORIA: u32 = 0x0106;
const DESLIGAR_MEMORIA: u32 = 0x0107;
const OK_SEM_DADOS: u32 = 0x1100;
const OK_TELAS: u32 = 0x1101;

/// B8G8R8X8: na memória, azul, verde, vermelho e um byte sem uso; num
/// `u32` lido em little-endian, o vermelho fica nos bits 16 a 23.
const FORMATO_BGRX: u32 = 2;
const TAMANHO_CABECALHO: usize = 24;

/// A maior resolução: a memória da tela é reservada para ela no começo,
/// e as trocas de resolução (Etapa 12e) usam a mesma memória.
const MAIOR: (usize, usize) = (2560, 1600);

/// As resoluções que o virtio-gpu oferece, além da que o QEMU sugere.
const RESOLUCOES: [(u32, u32); 11] = [
    (1024, 768),
    (1280, 720),
    (1280, 800),
    (1366, 768),
    (1440, 900),
    (1600, 900),
    (1680, 1050),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (2560, 1600),
];

/// Quantas saídas de vídeo (monitores) o driver usa, no máximo.
pub const MAIS_SAIDAS: usize = 4;

/// Uma saída de vídeo (Etapa 12e): se o QEMU diz que há um monitor nela, o
/// tamanho que ele prefere e o tamanho em uso (`None` quando desligada).
#[derive(Clone, Copy, Debug)]
pub struct Saida {
    pub detectada: bool,
    pub preferida: (u32, u32),
    pub tamanho: Option<(u32, u32)>,
}

struct Gpu {
    fila: Fila,
    /// Página do pedido e página da resposta.
    pedido: u64,
    resposta: u64,
    passo: usize,
    /// O recurso que está na tela agora (troca a cada resolução nova).
    recurso: u32,
    /// A memória da tela e quantos bytes ela tem.
    memoria: u64,
    bytes: usize,
    /// As saídas de vídeo, lado a lado na imagem da tela, na ordem.
    saidas: alloc::vec::Vec<Saida>,
    transporte: Transporte,
}

static GPU: Trava<Option<Gpu>> = Trava::new(None);

/// Liga a placa e troca a memória da tela pela dela.
pub fn ligar(funcao: &Funcao) -> Result<(usize, usize), &'static str> {
    let transporte = Transporte::novo(funcao)?;
    transporte.combinar(0)?;
    let fila = transporte.fila(0, 16)?;
    transporte.pronto();
    let pedido = fisica::alocar_zerada(1).ok_or("sem memória para a placa de vídeo")?;
    let resposta = fisica::alocar_zerada(1).ok_or("sem memória para a placa de vídeo")?;
    let mut gpu = Gpu {
        fila,
        pedido,
        resposta,
        passo: 0,
        recurso: 0,
        memoria: 0,
        bytes: 0,
        saidas: alloc::vec::Vec::new(),
        transporte,
    };
    // Quantas saídas a placa tem (`num_scanouts`, na configuração dela).
    // SEGURANÇA: a configuração do virtio-gpu tem 16 bytes, mapeados pelo
    // transporte; `num_scanouts` fica no byte 8.
    let quantas = unsafe { core::ptr::read_volatile((gpu.transporte.config + 8) as *const u32) };
    let quantas = (quantas as usize).clamp(1, MAIS_SAIDAS);
    // A primeira saída ligada diz o tamanho da tela; as outras com monitor
    // ficam desligadas até o `vitral` pedir (Etapa 12e).
    gpu.comando(&cabecalho(PEGAR_TELAS), OK_TELAS)?;
    let resposta = gpu.ler_resposta::<{ TAMANHO_CABECALHO + 16 * 24 }>();
    let palavra = |em: usize| u32::from_le_bytes(resposta[em..em + 4].try_into().unwrap());
    for i in 0..quantas {
        let em = TAMANHO_CABECALHO + 24 * i;
        let (l, a) = (palavra(em + 8), palavra(em + 12));
        gpu.saidas.push(Saida {
            detectada: palavra(em + 16) != 0,
            preferida: if l > 0 && a > 0 { (l, a) } else { (0, 0) },
            tamanho: None,
        });
    }
    let (largura, altura) = gpu
        .saidas
        .iter()
        .find(|s| s.detectada && s.preferida.0 > 0)
        .map(|s| (s.preferida.0 as usize, s.preferida.1 as usize))
        .unwrap_or((1280, 800));
    let largura = largura.min(MAIOR.0);
    let altura = altura.min(MAIOR.1);
    // A memória para a maior resolução (duas vezes, com mais de uma saída,
    // para dois monitores lado a lado); sem ela, menos.
    let vezes = if quantas > 1 { 2 } else { 1 };
    let mut memoria_tela = None;
    let mut bytes = 0;
    for tentativa in [
        MAIOR.0 * MAIOR.1 * 4 * vezes,
        MAIOR.0 * MAIOR.1 * 4,
        largura * altura * 4,
    ] {
        if let Some(m) = fisica::alocar_zerada(tentativa.div_ceil(TAMANHO_PAGINA as usize)) {
            memoria_tela = Some(m);
            bytes = tentativa;
            break;
        }
    }
    let memoria_tela = memoria_tela.ok_or("sem memória para a tela")?;
    gpu.memoria = memoria_tela;
    gpu.bytes = bytes;
    let mut tamanhos = alloc::vec![None; quantas];
    tamanhos[0] = Some((largura as u32, altura as u32));
    gpu.arrumar(&tamanhos)?;
    *GPU.pegar() = Some(gpu);
    let mut modos: alloc::vec::Vec<(u32, u32)> = RESOLUCOES
        .iter()
        .copied()
        .filter(|&(l, a)| (l * a * 4) as usize <= bytes && l as usize <= MAIOR.0)
        .collect();
    modos.push((largura as u32, altura as u32));
    crate::tela::definir_modos(modos, true);
    trocar_memoria_da_tela(memoria_tela, largura, altura);
    Ok((largura, altura))
}

/// Troca a resolução na hora (Etapa 12e): um recurso novo do tamanho
/// pedido, com a mesma memória, vai para a tela, e o console passa a usar
/// o tamanho novo.
pub fn mudar(largura: usize, altura: usize) -> Result<(), &'static str> {
    let mut tamanhos: alloc::vec::Vec<Option<(u32, u32)>> =
        saidas().iter().map(|s| s.tamanho).collect();
    if tamanhos.is_empty() {
        return Err("sem placa de vídeo");
    }
    tamanhos[0] = Some((largura as u32, altura as u32));
    arrumar(&tamanhos)
}

/// Apaga ou acende as saídas de vídeo (Etapa 13: o celular suspenso). Com
/// a tela apagada, as saídas ficam sem imagem; ao acender, cada uma volta
/// ao tamanho de antes.
pub fn acender(acesa: bool) -> Result<(), &'static str> {
    let mut guarda = GPU.pegar();
    let gpu = guarda.as_mut().ok_or("sem placa de vídeo")?;
    for saida in 0..gpu.saidas.len() {
        let Some((l, a)) = gpu.saidas[saida].tamanho else {
            continue;
        };
        let x: u32 = gpu.saidas[..saida]
            .iter()
            .filter_map(|s| s.tamanho)
            .map(|(l, _)| l)
            .sum();
        let (retangulo, recurso) = if acesa {
            ([x, 0, l, a], gpu.recurso)
        } else {
            ([0; 4], 0)
        };
        let mut ligar = cabecalho(LIGAR_SAIDA).to_vec();
        for valor in retangulo {
            ligar.extend_from_slice(&valor.to_le_bytes());
        }
        for valor in [saida as u32, recurso] {
            ligar.extend_from_slice(&valor.to_le_bytes());
        }
        gpu.comando(&ligar, OK_SEM_DADOS)?;
    }
    if acesa {
        let (largura, altura) = gpu
            .saidas
            .iter()
            .filter_map(|s| s.tamanho)
            .fold((0, 0), |(l, a), (sl, sa)| {
                (l + sl as usize, a.max(sa as usize))
            });
        gpu.mostrar(0, 0, largura, altura);
    }
    Ok(())
}

/// As saídas de vídeo, ou nenhuma sem o virtio-gpu.
pub fn saidas() -> alloc::vec::Vec<Saida> {
    GPU.pegar()
        .as_ref()
        .map(|g| g.saidas.clone())
        .unwrap_or_default()
}

/// Liga, desliga e muda o tamanho das saídas de vídeo (Etapa 12e): um
/// tamanho por saída, na ordem, `None` para desligar. Os monitores ficam
/// lado a lado, alinhados por cima, numa imagem só; a primeira saída tem
/// de ficar ligada.
pub fn arrumar(tamanhos: &[Option<(u32, u32)>]) -> Result<(), &'static str> {
    let (memoria, largura, altura) = {
        let mut guarda = GPU.pegar();
        let gpu = guarda.as_mut().ok_or("sem placa de vídeo")?;
        let (largura, altura) = gpu.arrumar(tamanhos)?;
        (gpu.memoria, largura, altura)
    };
    trocar_memoria_da_tela(memoria, largura, altura);
    Ok(())
}

fn trocar_memoria_da_tela(memoria_tela: u64, largura: usize, altura: usize) {
    crate::tela::trocar_memoria(crate::tela::Quadro {
        endereco: memoria::fisico_para_virtual(memoria_tela) as *mut u8,
        fisico: memoria_tela,
        largura,
        altura,
        passo: largura * 4,
        bits_por_ponto: 32,
        deslocamento_r: 16,
        deslocamento_g: 8,
        deslocamento_b: 0,
    });
}

fn cabecalho(tipo: u32) -> [u8; TAMANHO_CABECALHO] {
    let mut c = [0u8; TAMANHO_CABECALHO];
    c[..4].copy_from_slice(&tipo.to_le_bytes());
    c
}

impl Gpu {
    /// Cria um recurso com a memória da tela, do tamanho de todos os
    /// monitores lado a lado, põe cada saída ligada no pedaço dela e solta
    /// o recurso anterior. Devolve o tamanho da imagem.
    fn arrumar(&mut self, tamanhos: &[Option<(u32, u32)>]) -> Result<(usize, usize), &'static str> {
        if tamanhos.len() != self.saidas.len() || tamanhos.first().copied().flatten().is_none() {
            return Err("a primeira saída de vídeo tem de ficar ligada");
        }
        let mut largura = 0usize;
        let mut altura = 0usize;
        for &(l, a) in tamanhos.iter().flatten() {
            if l < 640 || a < 480 || l as usize > MAIOR.0 || a as usize > MAIOR.1 {
                return Err("tamanho de monitor fora do que a placa aceita");
            }
            largura += l as usize;
            altura = altura.max(a as usize);
        }
        if largura * altura * 4 > self.bytes {
            return Err("os monitores não cabem na memória da tela");
        }
        let antigo = self.recurso;
        let recurso = if antigo == 1 { 2 } else { 1 };
        let passo = largura * 4;
        let bytes = passo * altura;

        let mut criar = cabecalho(CRIAR_RECURSO_2D).to_vec();
        for valor in [recurso, FORMATO_BGRX, largura as u32, altura as u32] {
            criar.extend_from_slice(&valor.to_le_bytes());
        }
        self.comando(&criar, OK_SEM_DADOS)?;

        let mut ligar_memoria = cabecalho(LIGAR_MEMORIA).to_vec();
        for valor in [recurso, 1] {
            ligar_memoria.extend_from_slice(&valor.to_le_bytes());
        }
        ligar_memoria.extend_from_slice(&self.memoria.to_le_bytes());
        ligar_memoria.extend_from_slice(&(bytes as u32).to_le_bytes());
        ligar_memoria.extend_from_slice(&0u32.to_le_bytes());
        self.comando(&ligar_memoria, OK_SEM_DADOS)?;

        let mut x = 0u32;
        for (saida, tamanho) in tamanhos.iter().enumerate() {
            // Uma saída desligada recebe o recurso 0. Só manda o comando se
            // ela estava ligada, ou se é para ligar.
            let (retangulo, r) = match *tamanho {
                Some((l, a)) => ([x, 0, l, a], recurso),
                None if self.saidas[saida].tamanho.is_some() => ([0; 4], 0),
                None => continue,
            };
            let mut ligar = cabecalho(LIGAR_SAIDA).to_vec();
            for valor in retangulo {
                ligar.extend_from_slice(&valor.to_le_bytes());
            }
            for valor in [saida as u32, r] {
                ligar.extend_from_slice(&valor.to_le_bytes());
            }
            self.comando(&ligar, OK_SEM_DADOS)?;
            if let Some((l, _)) = *tamanho {
                x += l;
            }
            self.saidas[saida].tamanho = *tamanho;
        }
        self.recurso = recurso;
        self.passo = passo;

        if antigo != 0 {
            let mut desligar = cabecalho(DESLIGAR_MEMORIA).to_vec();
            for valor in [antigo, 0] {
                desligar.extend_from_slice(&valor.to_le_bytes());
            }
            let _ = self.comando(&desligar, OK_SEM_DADOS);
            let mut soltar = cabecalho(SOLTAR_RECURSO).to_vec();
            for valor in [antigo, 0] {
                soltar.extend_from_slice(&valor.to_le_bytes());
            }
            let _ = self.comando(&soltar, OK_SEM_DADOS);
        }
        Ok((largura, altura))
    }

    /// Manda um comando e confere o tipo da resposta.
    fn comando(&mut self, pedido: &[u8], esperado: u32) -> Result<(), &'static str> {
        let destino = memoria::fisico_para_virtual(self.pedido) as *mut u8;
        // SEGURANÇA: a página do pedido é deste driver e cabe o comando.
        unsafe { core::ptr::copy_nonoverlapping(pedido.as_ptr(), destino, pedido.len()) };
        self.fila.enviar(&[
            Pedaco {
                fisico: self.pedido,
                tamanho: pedido.len() as u32,
                escrita: false,
            },
            Pedaco {
                fisico: self.resposta,
                tamanho: TAMANHO_PAGINA as u32,
                escrita: true,
            },
        ])?;
        let tipo = u32::from_le_bytes(self.ler_resposta::<4>());
        if tipo == esperado {
            Ok(())
        } else {
            Err("a placa de vídeo recusou um comando")
        }
    }

    fn ler_resposta<const N: usize>(&self) -> [u8; N] {
        let mut bytes = [0u8; N];
        let origem = memoria::fisico_para_virtual(self.resposta) as *const u8;
        // SEGURANÇA: a página da resposta é deste driver e o dispositivo
        // já terminou de escrever nela.
        unsafe { core::ptr::copy_nonoverlapping(origem, bytes.as_mut_ptr(), N) };
        bytes
    }

    fn mostrar(&mut self, x: usize, y: usize, largura: usize, altura: usize) {
        let retangulo = [x as u32, y as u32, largura as u32, altura as u32];
        let mut copiar = cabecalho(COPIAR_PARA_O_RECURSO).to_vec();
        for valor in retangulo {
            copiar.extend_from_slice(&valor.to_le_bytes());
        }
        let deslocamento = (y * self.passo + x * 4) as u64;
        copiar.extend_from_slice(&deslocamento.to_le_bytes());
        copiar.extend_from_slice(&self.recurso.to_le_bytes());
        copiar.extend_from_slice(&0u32.to_le_bytes());
        let mut mostrar = cabecalho(MOSTRAR).to_vec();
        for valor in retangulo {
            mostrar.extend_from_slice(&valor.to_le_bytes());
        }
        mostrar.extend_from_slice(&self.recurso.to_le_bytes());
        mostrar.extend_from_slice(&0u32.to_le_bytes());
        // Um erro aqui só deixa de atualizar a tela uma vez.
        let _ = self.comando(&copiar, OK_SEM_DADOS);
        let _ = self.comando(&mostrar, OK_SEM_DADOS);
    }
}

/// Manda um retângulo da memória da tela para a tela. Sem virtio-gpu (a
/// tela simples do firmware), não precisa: não faz nada.
pub fn enviar(x: usize, y: usize, largura: usize, altura: usize) {
    if let Some(gpu) = GPU.pegar().as_mut() {
        gpu.mostrar(x, y, largura, altura);
    }
}

/// Manda a tela inteira, sem esperar a trava: só para a tela de erro.
pub fn enviar_no_panico(largura: usize, altura: usize) {
    // SEGURANÇA: só no pânico, com as interrupções desligadas e um
    // processador só.
    if let Some(gpu) = unsafe { GPU.forcar() }.as_mut() {
        gpu.mostrar(0, 0, largura, altura);
    }
}
