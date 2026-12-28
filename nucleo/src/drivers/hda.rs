//! Som pelo Intel High Definition Audio (HDA, Etapa 12): o controlador de
//! som dos PCs, do VirtualBox e do QEMU (`-device intel-hda` com um codec
//! `hda-duplex` ou `hda-output`).
//!
//! O controlador conversa com o codec (o chip que tem os conversores e as
//! saídas) por dois anéis na memória: o CORB, com os comandos (os
//! "verbos"), e o RIRB, com as respostas. Na partida, o driver:
//!
//! 1. reinicia o controlador e procura, nos codecs que responderam, o
//!    primeiro com saídas analógicas (nos PCs, o codec da placa-mãe vem
//!    junto com o do HDMI, que não tem);
//! 2. no grupo de funções de áudio do codec, liga todas as saídas
//!    (alto-falante, fone e saída de linha) que chegam a um conversor
//!    digital-analógico (DAC): segue as ligações de cada uma, escolhe a
//!    entrada certa nos seletores, tira o mudo da entrada usada nos
//!    misturadores e liga o amplificador do fone e o externo (EAPD) onde a
//!    saída tem. Todos os DACs usados tocam a mesma fila, então o som sai em
//!    todas as saídas ao mesmo tempo, como num PC sem a detecção do plugue
//!    (Etapa 12c: num PC de mesa, a caixa de som costuma ficar na saída de
//!    linha de trás, e o fone na frente);
//! 3. prepara uma fila de saída (stream) com um anel de 64 KiB na memória,
//!    em 48 kHz, 16 bits e dois canais.
//!
//! O anel toca sem parar. `/disp/som` escreve nele à frente do ponto que o
//! controlador está lendo; a cada tique, o driver apaga o pedaço que já
//! tocou, e o anel volta ao silêncio quando ninguém escreve. Quem escreve
//! com o anel cheio espera (`Evento::Som`). Sem interrupções, como os
//! outros drivers.

use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};

use super::pci::Funcao;
use crate::memoria::{self, fisica};
use crate::trava::Trava;

const CLASSE_MULTIMIDIA: u8 = 0x04;
const SUBCLASSE_HDA: u8 = 0x03;

const GCAP: usize = 0x00;
const GCTL: usize = 0x08;
const STATESTS: usize = 0x0E;
const INTCTL: usize = 0x20;
const CORBLBASE: usize = 0x40;
const CORBUBASE: usize = 0x44;
const CORBWP: usize = 0x48;
const CORBRP: usize = 0x4A;
const CORBCTL: usize = 0x4C;
const CORBSIZE: usize = 0x4E;
const RIRBLBASE: usize = 0x50;
const RIRBUBASE: usize = 0x54;
const RIRBWP: usize = 0x58;
const RINTCNT: usize = 0x5A;
const RIRBCTL: usize = 0x5C;
const RIRBSTS: usize = 0x5D;
const RIRBSIZE: usize = 0x5E;
const DPLBASE: usize = 0x70;
const DPUBASE: usize = 0x74;

/// Registros de uma fila (stream), a partir de `0x80 + 0x20 * n`.
const SD_CTL: usize = 0x00;
const SD_STS: usize = 0x03;
const SD_LPIB: usize = 0x04;
const SD_CBL: usize = 0x08;
const SD_LVI: usize = 0x0C;
const SD_FMT: usize = 0x12;
const SD_BDPL: usize = 0x18;
const SD_BDPU: usize = 0x1C;

/// 48 kHz, 16 bits, dois canais.
const FORMATO: u16 = 0x0011;
/// O número da fila nos comandos do codec (de 1 a 15).
const NUMERO_FILA: u32 = 1;

pub const TAMANHO_ANEL: usize = 64 * 1024;
const PEDACOS: usize = 4;
/// Quanto à frente do ponto de leitura a escrita começa (uns 10 ms).
const FOLGA: u64 = 2048;

const VERBO_PARAMETRO: u32 = 0xF00;
const VERBO_LIGACAO: u32 = 0xF02;
const VERBO_CONFIG: u32 = 0xF1C;
const VERBO_ESCOLHER: u32 = 0x701;
const VERBO_ENERGIA: u32 = 0x705;
const VERBO_FILA: u32 = 0x706;
const VERBO_PINO: u32 = 0x707;
const VERBO_EAPD: u32 = 0x70C;
/// Verbos de 4 bits (a carga tem 16 bits).
const VERBO_FORMATO: u32 = 0x2;
const VERBO_AMPLIFICADOR: u32 = 0x3;

const PARAM_NOS: u32 = 0x04;
const PARAM_TIPO_GRUPO: u32 = 0x05;
const PARAM_WIDGET: u32 = 0x09;
const PARAM_PINO: u32 = 0x0C;
const PARAM_LISTA: u32 = 0x0E;
const PARAM_AMP_ENTRADA: u32 = 0x0D;
const PARAM_AMP_SAIDA: u32 = 0x12;

const WIDGET_DAC: u32 = 0;
const WIDGET_MISTURADOR: u32 = 2;
const WIDGET_SELETOR: u32 = 3;
const WIDGET_PINO: u32 = 4;

pub fn reconhece(funcao: &Funcao) -> bool {
    let classe = funcao.ler32(0x08);
    (classe >> 24) as u8 == CLASSE_MULTIMIDIA && (classe >> 16) as u8 == SUBCLASSE_HDA
}

struct Som {
    registros: usize,
    /// Os registros da fila de saída.
    fila: usize,
    anel: u64,
    /// Bytes que o controlador já tocou e que já foram escritos, desde o
    /// começo (não voltam a zero).
    tocado: u64,
    escrito: u64,
    /// O último ponto de leitura visto (dentro do anel).
    ultimo_lpib: u32,
}

static SOM: Trava<Option<Som>> = Trava::new(None);

/// O que o `/info/som` e o `som info` mostram.
static DESCRICAO: Trava<Option<alloc::string::String>> = Trava::new(None);

pub fn existe() -> bool {
    SOM.pegar().is_some()
}

pub fn descricao() -> Option<alloc::string::String> {
    DESCRICAO.pegar().clone()
}

struct Controlador {
    registros: usize,
    corb: u64,
    rirb: u64,
    corb_tamanho: u16,
    rirb_tamanho: u16,
    rirb_lido: u16,
}

impl Controlador {
    fn l8(&self, r: usize) -> u8 {
        // SEGURANÇA: registro do controlador, mapeado como dispositivo.
        unsafe { read_volatile((self.registros + r) as *const u8) }
    }
    fn l16(&self, r: usize) -> u16 {
        // SEGURANÇA: a mesma de `l8`.
        unsafe { read_volatile((self.registros + r) as *const u16) }
    }
    fn l32(&self, r: usize) -> u32 {
        // SEGURANÇA: a mesma de `l8`.
        unsafe { read_volatile((self.registros + r) as *const u32) }
    }
    fn e8(&self, r: usize, v: u8) {
        // SEGURANÇA: a mesma de `l8`.
        unsafe { write_volatile((self.registros + r) as *mut u8, v) }
    }
    fn e16(&self, r: usize, v: u16) {
        // SEGURANÇA: a mesma de `l8`.
        unsafe { write_volatile((self.registros + r) as *mut u16, v) }
    }
    fn e32(&self, r: usize, v: u32) {
        // SEGURANÇA: a mesma de `l8`.
        unsafe { write_volatile((self.registros + r) as *mut u32, v) }
    }

    fn esperar(&self, mut pronto: impl FnMut(&Self) -> bool) -> bool {
        for _ in 0..5_000_000u64 {
            if pronto(self) {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn reiniciar(&self) -> Result<(), &'static str> {
        self.e32(GCTL, self.l32(GCTL) & !1);
        if !self.esperar(|c| c.l32(GCTL) & 1 == 0) {
            return Err("o controlador de som não entrou no reinício");
        }
        self.e32(GCTL, self.l32(GCTL) | 1);
        if !self.esperar(|c| c.l32(GCTL) & 1 == 1) {
            return Err("o controlador de som não saiu do reinício");
        }
        // Os codecs avisam que existem em até 521 µs depois do reinício.
        self.esperar(|c| c.l16(STATESTS) != 0);
        Ok(())
    }

    /// O maior tamanho de anel que o controlador aceita (256, 16 ou 2
    /// entradas), e o código dele.
    fn tamanho(capacidade: u8) -> (u16, u8) {
        if capacidade & 0x40 != 0 {
            (256, 2)
        } else if capacidade & 0x20 != 0 {
            (16, 1)
        } else {
            (2, 0)
        }
    }

    fn ligar_aneis(&mut self) -> Result<(), &'static str> {
        // Para os dois anéis antes de mexer.
        self.e8(CORBCTL, 0);
        self.e8(RIRBCTL, 0);
        self.esperar(|c| c.l8(CORBCTL) & 2 == 0 && c.l8(RIRBCTL) & 2 == 0);
        let (corb_tamanho, codigo) = Self::tamanho(self.l8(CORBSIZE));
        self.e8(CORBSIZE, codigo);
        let (rirb_tamanho, codigo) = Self::tamanho(self.l8(RIRBSIZE));
        self.e8(RIRBSIZE, codigo);
        self.corb_tamanho = corb_tamanho;
        self.rirb_tamanho = rirb_tamanho;
        self.e32(CORBLBASE, self.corb as u32);
        self.e32(CORBUBASE, (self.corb >> 32) as u32);
        self.e32(RIRBLBASE, self.rirb as u32);
        self.e32(RIRBUBASE, (self.rirb >> 32) as u32);
        // Zera o ponteiro de leitura do CORB (o bit 15 liga e desliga o
        // reinício) e o de escrita do RIRB.
        self.e16(CORBRP, 1 << 15);
        self.esperar(|c| c.l16(CORBRP) & (1 << 15) != 0);
        self.e16(CORBRP, 0);
        self.esperar(|c| c.l16(CORBRP) & (1 << 15) == 0);
        self.e16(CORBWP, 0);
        self.e16(RIRBWP, 1 << 15);
        self.e16(RINTCNT, 0xFF);
        self.rirb_lido = 0;
        self.e8(CORBCTL, 2);
        self.e8(RIRBCTL, 2);
        if !self.esperar(|c| c.l8(CORBCTL) & 2 != 0 && c.l8(RIRBCTL) & 2 != 0) {
            return Err("os anéis de comandos do som não ligaram");
        }
        Ok(())
    }

    /// Manda um comando e espera a resposta.
    fn comando(&mut self, palavra: u32) -> Option<u32> {
        let wp = (self.l16(CORBWP) & 0xFF).wrapping_add(1) % self.corb_tamanho;
        let corb = memoria::fisico_para_virtual(self.corb) as *mut u32;
        // SEGURANÇA: o CORB é deste driver e tem `corb_tamanho` entradas.
        unsafe { write_volatile(corb.add(wp as usize), palavra) };
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        self.e16(CORBWP, wp);
        let proximo = (self.rirb_lido + 1) % self.rirb_tamanho;
        if !self.esperar(|c| c.l16(RIRBWP) & 0xFF == proximo) {
            return None;
        }
        self.rirb_lido = proximo;
        // Limpa o aviso de resposta: alguns controladores (o do QEMU) param
        // de responder depois de RINTCNT respostas sem isso.
        self.e8(RIRBSTS, 0x05);
        let rirb = memoria::fisico_para_virtual(self.rirb) as *const u32;
        // SEGURANÇA: o RIRB é deste driver; cada resposta tem 8 bytes.
        Some(unsafe { read_volatile(rirb.add(2 * proximo as usize)) })
    }

    fn verbo(&mut self, codec: u32, no: u32, verbo: u32, carga: u32) -> u32 {
        self.comando(codec << 28 | no << 20 | verbo << 8 | (carga & 0xFF))
            .unwrap_or(0)
    }

    fn verbo4(&mut self, codec: u32, no: u32, verbo: u32, carga: u32) -> u32 {
        self.comando(codec << 28 | no << 20 | verbo << 16 | (carga & 0xFFFF))
            .unwrap_or(0)
    }

    fn parametro(&mut self, codec: u32, no: u32, parametro: u32) -> u32 {
        self.verbo(codec, no, VERBO_PARAMETRO, parametro)
    }

    /// As ligações de entrada de um nó.
    fn ligacoes(&mut self, codec: u32, no: u32) -> Vec<u32> {
        let info = self.parametro(codec, no, PARAM_LISTA);
        let longa = info & 0x80 != 0;
        let quantas = (info & 0x7F) as usize;
        let mut lista = Vec::new();
        let por_resposta = if longa { 2 } else { 4 };
        let mut i = 0;
        while i < quantas {
            let r = self.verbo(codec, no, VERBO_LIGACAO, i as u32);
            for j in 0..por_resposta {
                if lista.len() >= quantas {
                    break;
                }
                let n = if longa {
                    (r >> (16 * j)) & 0xFFFF
                } else {
                    (r >> (8 * j)) & 0xFF
                };
                lista.push(n);
            }
            i += por_resposta;
        }
        lista
    }

    /// Liga o amplificador de saída do nó, sem mudo, em 3/4 do ganho, e,
    /// num misturador, a entrada `entrada` (a do caminho), sem mudo.
    fn ligar_amplificador(&mut self, codec: u32, no: u32, entrada: Option<u32>) {
        let ganho = |caps: u32| {
            let passos = (caps >> 8) & 0x7F;
            if passos == 0 { 0 } else { passos * 3 / 4 }
        };
        let widget = self.parametro(codec, no, PARAM_WIDGET);
        // A entrada primeiro: alguns codecs (e o do QEMU) guardam um ganho só
        // por nó, e o da saída tem que ficar por último.
        if widget & (1 << 1) != 0 {
            let indice = entrada.unwrap_or(0);
            let ganho_entrada = ganho(self.parametro(codec, no, PARAM_AMP_ENTRADA));
            // Entrada `indice`, os dois canais, sem mudo.
            self.verbo4(
                codec,
                no,
                VERBO_AMPLIFICADOR,
                0x7000 | (indice & 0xF) << 8 | ganho_entrada,
            );
        }
        let saida = ganho(self.parametro(codec, no, PARAM_AMP_SAIDA));
        // Saída, os dois canais, sem mudo.
        self.verbo4(codec, no, VERBO_AMPLIFICADOR, 0xB000 | saida);
    }

    /// Procura um DAC a partir de `no`, seguindo as ligações (até 4 nós).
    /// Devolve o caminho, do `no` até o DAC, com a entrada usada em cada
    /// nó (nos seletores, ela já fica escolhida).
    fn caminho_ate_dac(
        &mut self,
        codec: u32,
        no: u32,
        fundo: u32,
    ) -> Option<Vec<(u32, Option<u32>)>> {
        if fundo > 4 {
            return None;
        }
        let tipo = (self.parametro(codec, no, PARAM_WIDGET) >> 20) & 0xF;
        if tipo == WIDGET_DAC {
            return Some(alloc::vec![(no, None)]);
        }
        if fundo > 0 && !matches!(tipo, WIDGET_MISTURADOR | WIDGET_SELETOR) {
            return None;
        }
        for (i, origem) in self.ligacoes(codec, no).into_iter().enumerate() {
            if let Some(mut resto) = self.caminho_ate_dac(codec, origem, fundo + 1) {
                if tipo != WIDGET_MISTURADOR {
                    self.verbo(codec, no, VERBO_ESCOLHER, i as u32);
                }
                resto.insert(0, (no, Some(i as u32)));
                return Some(resto);
            }
        }
        None
    }

    /// As saídas do codec que chegam a um DAC, cada uma com o caminho dela.
    /// Vazio se o codec não tem áudio ou saídas analógicas.
    fn saidas(&mut self, codec: u32) -> Vec<Saida> {
        let nos = self.parametro(codec, 0, PARAM_NOS);
        let (inicio, quantos) = ((nos >> 16) & 0xFF, nos & 0xFF);
        let Some(grupo) = (inicio..inicio + quantos)
            .find(|&n| self.parametro(codec, n, PARAM_TIPO_GRUPO) & 0xFF == 1)
        else {
            return Vec::new();
        };
        self.verbo(codec, grupo, VERBO_ENERGIA, 0);
        let nos = self.parametro(codec, grupo, PARAM_NOS);
        let (inicio, quantos) = ((nos >> 16) & 0xFF, nos & 0xFF);
        let mut saidas = Vec::new();
        for no in inicio..inicio + quantos {
            let tipo = (self.parametro(codec, no, PARAM_WIDGET) >> 20) & 0xF;
            if tipo != WIDGET_PINO {
                continue;
            }
            let caps = self.parametro(codec, no, PARAM_PINO);
            if caps & (1 << 4) == 0 {
                continue; // não é uma saída
            }
            let Some(aparelho) = tipo_de_saida(self.verbo(codec, no, VERBO_CONFIG, 0)) else {
                continue;
            };
            if let Some(caminho) = self.caminho_ate_dac(codec, no, 0) {
                saidas.push(Saida {
                    pino: no,
                    aparelho,
                    eapd: caps & (1 << 16) != 0,
                    caminho,
                });
            }
        }
        // Na ordem do texto: alto-falante, fone, saída de linha.
        saidas.sort_by_key(|s| match s.aparelho {
            1 => 0,
            2 => 1,
            _ => 2,
        });
        saidas
    }
}

/// Uma saída do codec e o caminho até o DAC dela.
struct Saida {
    pino: u32,
    aparelho: u32,
    eapd: bool,
    caminho: Vec<(u32, Option<u32>)>,
}

/// O tipo de saída de um pino, pela configuração dele: 0 saída de linha,
/// 1 alto-falante, 2 fone. Os outros (e os sem ligação física) não servem.
fn tipo_de_saida(config: u32) -> Option<u32> {
    let ligacao = config >> 30;
    let aparelho = (config >> 20) & 0xF;
    (ligacao != 1 && aparelho <= 2).then_some(aparelho)
}

fn nome_da_saida(aparelho: u32) -> &'static str {
    match aparelho {
        1 => "alto-falante",
        2 => "fone",
        _ => "saída de linha",
    }
}

pub fn ligar(funcao: &Funcao) -> Result<alloc::string::String, &'static str> {
    if existe() {
        return Err("o Upaon usa um controlador de som só, por enquanto");
    }
    let base = funcao
        .janela(0)
        .ok_or("o controlador de som não tem a janela de registros")?;
    funcao.ligar();
    let registros = memoria::mapear_dispositivo(base, 0x4000);
    let paginas = fisica::alocar_zerada(1).ok_or("sem memória para o som")?;
    let mut c = Controlador {
        registros,
        // O CORB (1 KiB) e o RIRB (2 KiB) na mesma página.
        corb: paginas,
        rirb: paginas + 1024,
        corb_tamanho: 2,
        rirb_tamanho: 2,
        rirb_lido: 0,
    };
    c.reiniciar()?;
    c.e32(INTCTL, 0);
    c.e32(DPLBASE, 0);
    c.e32(DPUBASE, 0);
    c.ligar_aneis()?;
    let codecs = c.l16(STATESTS);
    if codecs == 0 {
        return Err("nenhum codec de som");
    }
    // O primeiro codec com saídas analógicas.
    let (codec, ligadas) = (0..15u32)
        .filter(|i| codecs & (1 << i) != 0)
        .map(|codec| (codec, c.saidas(codec)))
        .find(|(_, ligadas)| !ligadas.is_empty())
        .ok_or("o codec não tem uma saída com conversor")?;
    let mut dacs: Vec<u32> = Vec::new();
    for saida in &ligadas {
        for &(no, entrada) in &saida.caminho {
            c.verbo(codec, no, VERBO_ENERGIA, 0);
            c.ligar_amplificador(codec, no, entrada);
        }
        // A saída ligada (no fone, com o amplificador de fone) e o EAPD, que
        // liga o amplificador externo de alguns notebooks.
        let controle = if saida.aparelho == 2 { 0xC0 } else { 0x40 };
        c.verbo(codec, saida.pino, VERBO_PINO, controle);
        if saida.eapd {
            c.verbo(codec, saida.pino, VERBO_EAPD, 0x02);
        }
        let dac = saida.caminho.last().map_or(saida.pino, |&(no, _)| no);
        if !dacs.contains(&dac) {
            dacs.push(dac);
        }
    }
    // Todos os DACs tocam a mesma fila, no mesmo formato.
    for &dac in &dacs {
        c.verbo4(codec, dac, VERBO_FORMATO, FORMATO as u32);
        c.verbo(codec, dac, VERBO_FILA, NUMERO_FILA << 4);
    }

    // A fila de saída: a primeira, depois das de entrada.
    let gcap = c.l16(GCAP);
    let (entradas, saidas) = (((gcap >> 8) & 0xF) as usize, ((gcap >> 12) & 0xF) as usize);
    if saidas == 0 {
        return Err("o controlador de som não tem filas de saída");
    }
    let fila = registros + 0x80 + 0x20 * entradas;
    let anel = fisica::alocar_zerada(TAMANHO_ANEL / 4096).ok_or("sem memória para o som")?;
    let lista = fisica::alocar_zerada(1).ok_or("sem memória para o som")?;
    let pedaco = TAMANHO_ANEL / PEDACOS;
    let bdl = memoria::fisico_para_virtual(lista) as *mut u32;
    for i in 0..PEDACOS {
        let endereco = anel + (i * pedaco) as u64;
        // SEGURANÇA: a lista é desta página; cada entrada tem 16 bytes.
        unsafe {
            write_volatile(bdl.add(4 * i), endereco as u32);
            write_volatile(bdl.add(4 * i + 1), (endereco >> 32) as u32);
            write_volatile(bdl.add(4 * i + 2), pedaco as u32);
            write_volatile(bdl.add(4 * i + 3), 0);
        }
    }
    let f = Controlador {
        registros: fila,
        corb: 0,
        rirb: 0,
        corb_tamanho: 1,
        rirb_tamanho: 1,
        rirb_lido: 0,
    };
    // Reinicia a fila e prepara.
    f.e8(SD_CTL, 1);
    f.esperar(|f| f.l8(SD_CTL) & 1 != 0);
    f.e8(SD_CTL, 0);
    f.esperar(|f| f.l8(SD_CTL) & 1 == 0);
    f.e32(SD_BDPL, lista as u32);
    f.e32(SD_BDPU, (lista >> 32) as u32);
    f.e32(SD_CBL, TAMANHO_ANEL as u32);
    f.e16(SD_LVI, (PEDACOS - 1) as u16);
    f.e16(SD_FMT, FORMATO);
    f.e8(SD_CTL + 2, (NUMERO_FILA << 4) as u8);
    f.e8(SD_STS, 0x1C);
    // Liga: o anel toca silêncio até alguém escrever.
    f.e8(SD_CTL, 2);
    let nomes: Vec<alloc::string::String> = ligadas
        .iter()
        .map(|s| {
            let dac = s.caminho.last().map_or(s.pino, |&(no, _)| no);
            alloc::format!(
                "{} (nó {}, conversor {dac})",
                nome_da_saida(s.aparelho),
                s.pino
            )
        })
        .collect();
    let texto = alloc::format!("Intel HDA, codec {codec}, {}", nomes.join(", "));
    *DESCRICAO.pegar() = Some(texto.clone());
    *SOM.pegar() = Some(Som {
        registros,
        fila,
        anel,
        tocado: 0,
        escrito: 0,
        ultimo_lpib: 0,
    });
    Ok(texto)
}

impl Som {
    fn lpib(&self) -> u32 {
        // SEGURANÇA: registro da fila, mapeado como dispositivo.
        unsafe { read_volatile((self.fila + SD_LPIB) as *const u32) }
    }

    fn anel(&self) -> *mut u8 {
        memoria::fisico_para_virtual(self.anel) as *mut u8
    }

    /// Avança o que já tocou e apaga esse pedaço do anel.
    fn atualizar(&mut self) -> bool {
        let _ = self.registros;
        let lpib = self.lpib() % TAMANHO_ANEL as u32;
        let andou = (lpib + TAMANHO_ANEL as u32 - self.ultimo_lpib) % TAMANHO_ANEL as u32;
        if andou == 0 {
            return false;
        }
        let inicio = self.ultimo_lpib as usize;
        let anel = self.anel();
        for (de, n) in pedacos(inicio, andou as usize) {
            // SEGURANÇA: o pedaço está dentro do anel, que é deste driver.
            unsafe { core::ptr::write_bytes(anel.add(de), 0, n) };
        }
        self.ultimo_lpib = lpib;
        self.tocado += andou as u64;
        true
    }

    /// Copia o que couber à frente do ponto de leitura.
    fn escrever(&mut self, bytes: &[u8]) -> usize {
        self.atualizar();
        self.escrito = self.escrito.max(self.tocado + FOLGA);
        let livre =
            (self.tocado + TAMANHO_ANEL as u64).saturating_sub(self.escrito + FOLGA) as usize;
        // De quatro em quatro bytes (um quadro: dois canais de 16 bits).
        let n = bytes.len().min(livre) & !3;
        let anel = self.anel();
        let mut lido = 0;
        for (de, m) in pedacos((self.escrito as usize) % TAMANHO_ANEL, n) {
            // SEGURANÇA: o pedaço está dentro do anel, que é deste driver,
            // e `bytes` tem `n` bytes.
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr().add(lido), anel.add(de), m) };
            lido += m;
        }
        self.escrito += n as u64;
        n
    }
}

/// `n` bytes do anel a partir de `inicio`, em até dois pedaços (o anel
/// dá a volta).
fn pedacos(inicio: usize, n: usize) -> impl Iterator<Item = (usize, usize)> {
    let primeiro = n.min(TAMANHO_ANEL - inicio);
    [(inicio, primeiro), (0, n - primeiro)]
        .into_iter()
        .filter(|&(_, m)| m > 0)
}

/// A cada tique: apaga o que já tocou e acorda quem espera espaço.
pub fn sondar() {
    let andou = match SOM.pegar().as_mut() {
        Some(som) => som.atualizar(),
        None => return,
    };
    if andou {
        crate::proc::acordar(crate::proc::Evento::Som);
    }
}

/// Escreve no anel (o `/disp/som`). `Ok(None)` quando está cheio.
pub fn escrever(bytes: &[u8]) -> Result<Option<usize>, isize> {
    let mut guarda = SOM.pegar();
    let som = guarda.as_mut().ok_or(upaon_abi::erro::NAO_ENCONTRADO)?;
    Ok(match som.escrever(bytes) {
        0 if bytes.len() >= 4 => None,
        n => Some(n),
    })
}
