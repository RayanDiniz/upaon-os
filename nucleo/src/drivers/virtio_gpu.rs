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
    _transporte: Transporte,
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
        _transporte: transporte,
    };
    // A primeira saída ligada diz o tamanho da tela.
    gpu.comando(&cabecalho(PEGAR_TELAS), OK_TELAS)?;
    let resposta = gpu.ler_resposta::<{ TAMANHO_CABECALHO + 16 * 24 }>();
    let palavra = |em: usize| u32::from_le_bytes(resposta[em..em + 4].try_into().unwrap());
    let (largura, altura) = (0..16)
        .map(|i| TAMANHO_CABECALHO + 24 * i)
        .find(|&em| palavra(em + 16) != 0)
        .map(|em| (palavra(em + 8) as usize, palavra(em + 12) as usize))
        .filter(|&(l, a)| l > 0 && a > 0)
        .unwrap_or((1280, 800));
    let largura = largura.min(MAIOR.0);
    let altura = altura.min(MAIOR.1);
    // A memória para a maior resolução; sem ela, só a de agora (e as
    // resoluções que cabem nela).
    let mut bytes = MAIOR.0 * MAIOR.1 * 4;
    let memoria_tela = match fisica::alocar_zerada(bytes.div_ceil(TAMANHO_PAGINA as usize)) {
        Some(m) => m,
        None => {
            bytes = largura * altura * 4;
            fisica::alocar_zerada(bytes.div_ceil(TAMANHO_PAGINA as usize))
                .ok_or("sem memória para a tela")?
        }
    };
    gpu.memoria = memoria_tela;
    gpu.bytes = bytes;
    gpu.por_na_tela(largura, altura)?;
    *GPU.pegar() = Some(gpu);
    let mut modos: alloc::vec::Vec<(u32, u32)> = RESOLUCOES
        .iter()
        .copied()
        .filter(|&(l, a)| (l * a * 4) as usize <= bytes)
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
    let memoria = {
        let mut guarda = GPU.pegar();
        let gpu = guarda.as_mut().ok_or("sem placa de vídeo")?;
        if largura * altura * 4 > gpu.bytes {
            return Err("resolução maior que a memória da tela");
        }
        gpu.por_na_tela(largura, altura)?;
        gpu.memoria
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
    /// Cria um recurso de `largura` x `altura` com a memória da tela, põe
    /// na saída de vídeo e solta o recurso anterior.
    fn por_na_tela(&mut self, largura: usize, altura: usize) -> Result<(), &'static str> {
        let antigo = self.recurso;
        let recurso = if antigo == 1 { 2 } else { 1 };
        let passo = largura * 4;
        let bytes = (passo * altura).min(self.bytes);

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

        let mut saida = cabecalho(LIGAR_SAIDA).to_vec();
        for valor in [0, 0, largura as u32, altura as u32, 0, recurso] {
            saida.extend_from_slice(&valor.to_le_bytes());
        }
        self.comando(&saida, OK_SEM_DADOS)?;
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
        Ok(())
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
