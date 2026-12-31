//! `libupaon`: a base de todo programa do Upaon.
//!
//! Embrulha as chamadas de sistema em funções Rust, dá aos programas um
//! heap (`Vec`, `String`, `Box`), arquivos, processos, canais e rede, oferece
//! `imprimir!` e `imprimirln!` e define o ponto de entrada com a macro
//! `programa!`:
//!
//! ```ignore
//! #![no_std]
//! #![no_main]
//!
//! libupaon::programa!(principal);
//!
//! fn principal() -> i32 {
//!     libupaon::imprimirln!("Olá!");
//!     0
//! }
//! ```
//!
//! O programa é PIE, ligado a partir de `abi::memoria::INICIO_PROGRAMA`
//! pelos scripts `programa-<arquitetura>.ld` desta pasta (o `build.rs` de
//! cada programa passa o script ao linker). O núcleo o carrega num lugar
//! sorteado a cada execução (ASLR).

#![no_std]
// As funções `unsafe` explicam o que garantir numa seção "# Segurança",
// em português; o clippy só reconhece o título em inglês.
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

pub mod arquivos;
pub mod bruto;
pub mod energia;
mod heap;
pub mod processo;
pub mod rede;
pub mod tela;
pub mod usuario;

use core::fmt::{self, Write};

pub use upaon_abi as abi;
use upaon_abi::{chamada, descritor, erro};

/// Erro devolvido por uma chamada de sistema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erro {
    ChamadaDesconhecida,
    EnderecoInvalido,
    DescritorInvalido,
    NaoEncontrado,
    JaExiste,
    NaoEPasta,
    EPasta,
    PastaNaoVazia,
    SoLeitura,
    EspacoPequeno,
    CanalFechado,
    ProcessoInvalido,
    NaoExecutavel,
    SemMemoria,
    ArgumentoInvalido,
    NaoSuportado,
    SemEspaco,
    SemRede,
    Recusado,
    TempoEsgotado,
    SemPermissao,
    Ocupado,
    Outro(isize),
}

impl Erro {
    pub fn de_codigo(codigo: isize) -> Self {
        match codigo {
            erro::CHAMADA_DESCONHECIDA => Erro::ChamadaDesconhecida,
            erro::ENDERECO_INVALIDO => Erro::EnderecoInvalido,
            erro::DESCRITOR_INVALIDO => Erro::DescritorInvalido,
            erro::NAO_ENCONTRADO => Erro::NaoEncontrado,
            erro::JA_EXISTE => Erro::JaExiste,
            erro::NAO_E_PASTA => Erro::NaoEPasta,
            erro::E_PASTA => Erro::EPasta,
            erro::PASTA_NAO_VAZIA => Erro::PastaNaoVazia,
            erro::SO_LEITURA => Erro::SoLeitura,
            erro::ESPACO_PEQUENO => Erro::EspacoPequeno,
            erro::CANAL_FECHADO => Erro::CanalFechado,
            erro::PROCESSO_INVALIDO => Erro::ProcessoInvalido,
            erro::NAO_EXECUTAVEL => Erro::NaoExecutavel,
            erro::SEM_MEMORIA => Erro::SemMemoria,
            erro::ARGUMENTO_INVALIDO => Erro::ArgumentoInvalido,
            erro::NAO_SUPORTADO => Erro::NaoSuportado,
            erro::SEM_ESPACO => Erro::SemEspaco,
            erro::SEM_REDE => Erro::SemRede,
            erro::RECUSADO => Erro::Recusado,
            erro::TEMPO_ESGOTADO => Erro::TempoEsgotado,
            erro::SEM_PERMISSAO => Erro::SemPermissao,
            erro::OCUPADO => Erro::Ocupado,
            outro => Erro::Outro(outro),
        }
    }
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let texto = match self {
            Erro::ChamadaDesconhecida => "chamada de sistema desconhecida",
            Erro::EnderecoInvalido => "endereço inválido",
            Erro::DescritorInvalido => "descritor inválido",
            Erro::NaoEncontrado => "não existe",
            Erro::JaExiste => "já existe",
            Erro::NaoEPasta => "não é uma pasta",
            Erro::EPasta => "é uma pasta",
            Erro::PastaNaoVazia => "a pasta não está vazia",
            Erro::SoLeitura => "só leitura",
            Erro::EspacoPequeno => "espaço pequeno demais",
            Erro::CanalFechado => "ninguém mais lê deste canal",
            Erro::ProcessoInvalido => "processo inválido",
            Erro::NaoExecutavel => "não é um programa",
            Erro::SemMemoria => "faltou memória",
            Erro::ArgumentoInvalido => "argumento inválido",
            Erro::NaoSuportado => "o Upaon ainda não sabe fazer isso",
            Erro::SemEspaco => "o disco está cheio",
            Erro::SemRede => "sem rede (a interface não tem endereço ou servidor de DNS)",
            Erro::Recusado => "a conexão foi recusada",
            Erro::TempoEsgotado => "não respondeu a tempo",
            Erro::SemPermissao => "sem permissão",
            Erro::Ocupado => "está em uso",
            Erro::Outro(codigo) => return write!(f, "erro {codigo}"),
        };
        f.write_str(texto)
    }
}

/// Transforma a resposta de uma chamada em `Result`.
pub fn resultado(codigo: isize) -> Result<usize, Erro> {
    if codigo < 0 {
        Err(Erro::de_codigo(codigo))
    } else {
        Ok(codigo as usize)
    }
}

/// Termina o processo com o código dado (0 = deu certo).
pub fn sair(codigo: i32) -> ! {
    // SEGURANÇA: `sair` não lê nem escreve memória do processo.
    unsafe { bruto::chamada1(chamada::SAIR, codigo as isize as usize) };
    // O núcleo nunca volta de `sair`.
    loop {
        core::hint::spin_loop();
    }
}

/// Escreve bytes num descritor. Devolve quantos foram escritos.
pub fn escrever(descritor: usize, bytes: &[u8]) -> Result<usize, Erro> {
    // SEGURANÇA: o núcleo só lê `bytes.len()` bytes a partir de `bytes`,
    // que pertencem ao programa.
    resultado(unsafe {
        bruto::chamada3(
            chamada::ESCREVER,
            descritor,
            bytes.as_ptr() as usize,
            bytes.len(),
        )
    })
}

/// Escreve todos os bytes, em quantas chamadas precisar.
pub fn escrever_tudo(descritor: usize, mut bytes: &[u8]) -> Result<(), Erro> {
    while !bytes.is_empty() {
        let n = escrever(descritor, bytes)?;
        if n == 0 {
            return Err(Erro::CanalFechado);
        }
        bytes = &bytes[n..];
    }
    Ok(())
}

/// Lê bytes de um descritor. Devolve quantos foram lidos; 0 é o fim.
pub fn ler(descritor: usize, espaco: &mut [u8]) -> Result<usize, Erro> {
    // SEGURANÇA: o núcleo só escreve até `espaco.len()` bytes em `espaco`.
    resultado(unsafe {
        bruto::chamada3(
            chamada::LER,
            descritor,
            espaco.as_mut_ptr() as usize,
            espaco.len(),
        )
    })
}

/// Número deste processo.
pub fn meu_pid() -> u32 {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada0(chamada::MEU_PID) as u32 }
}

/// Para o processo por pelo menos `milissegundos`.
pub fn dormir(milissegundos: u64) {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada1(chamada::DORMIR, milissegundos as usize) };
}

/// Milissegundos desde que o aparelho ligou.
pub fn tempo() -> u64 {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada0(chamada::TEMPO) as u64 }
}

/// Os segundos desde 1/1/1970 (UTC), do relógio do aparelho. `None` se ele
/// não tem relógio.
pub fn relogio() -> Option<u64> {
    // SEGURANÇA: chamada sem ponteiros.
    let s = unsafe { bruto::chamada0(chamada::RELOGIO) } as u64;
    (s != 0).then_some(s)
}

/// A data e a hora (UTC) de segundos desde 1/1/1970: (ano, mês, dia, hora,
/// minuto, segundo).
pub fn data(segundos: u64) -> (u64, u64, u64, u64, u64, u64) {
    let dias = segundos / 86_400;
    let resto = segundos % 86_400;
    let z = dias + 719_468;
    let era = z / 146_097;
    let dia_da_era = z - era * 146_097;
    let ano_da_era =
        (dia_da_era - dia_da_era / 1460 + dia_da_era / 36_524 - dia_da_era / 146_096) / 365;
    let dia_do_ano = dia_da_era - (365 * ano_da_era + ano_da_era / 4 - ano_da_era / 100);
    let mp = (5 * dia_do_ano + 2) / 153;
    let dia = dia_do_ano - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = ano_da_era + era * 400 + (mes <= 2) as u64;
    (ano, mes, dia, resto / 3600, resto % 3600 / 60, resto % 60)
}

/// Passa a vez para o próximo processo.
pub fn ceder() {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada0(chamada::CEDER) };
}

/// Desliga o aparelho. Só volta se não der.
pub fn desligar() -> Erro {
    // SEGURANÇA: chamada sem ponteiros.
    Erro::de_codigo(unsafe { bruto::chamada0(chamada::DESLIGAR) })
}

/// Reinicia o aparelho. Só volta se não der.
pub fn reiniciar() -> Erro {
    // SEGURANÇA: chamada sem ponteiros.
    Erro::de_codigo(unsafe { bruto::chamada0(chamada::REINICIAR) })
}

/// Nome e versão do sistema, como "Upaon 0.12.0 (aarch64)".
pub fn info_sistema(espaco: &mut [u8]) -> Result<&str, Erro> {
    // SEGURANÇA: o núcleo só escreve até `espaco.len()` bytes em `espaco`.
    let n = resultado(unsafe {
        bruto::chamada2(
            chamada::INFO_SISTEMA,
            espaco.as_mut_ptr() as usize,
            espaco.len(),
        )
    })?;
    core::str::from_utf8(&espaco[..n]).map_err(|_| Erro::Outro(0))
}

// Argumentos do programa, guardados pela entrada `_start`.
static mut ARGUMENTOS: (*const u8, usize) = (core::ptr::null(), 0);

#[doc(hidden)]
pub unsafe fn _guardar_argumentos(endereco: *const u8, tamanho: usize) {
    // SEGURANÇA: chamada uma vez, pela entrada, antes de qualquer leitura;
    // o programa tem uma linha de execução só.
    unsafe { ARGUMENTOS = (endereco, tamanho) };
}

/// Os argumentos do programa. O primeiro é o nome com que ele foi chamado.
pub fn argumentos() -> impl Iterator<Item = &'static str> {
    // SEGURANÇA: o núcleo deixa os argumentos na pilha do processo, que não
    // muda de lugar, e a entrada guardou endereço e tamanho antes de tudo.
    let bytes: &'static [u8] = unsafe {
        let (endereco, tamanho) = ARGUMENTOS;
        if endereco.is_null() {
            &[]
        } else {
            core::slice::from_raw_parts(endereco, tamanho)
        }
    };
    bytes
        .split(|&b| b == 0)
        .filter(|a| !a.is_empty())
        .filter_map(|a| core::str::from_utf8(a).ok())
}

/// Saída padrão (descritor 1), para usar com `write!`.
pub struct Saida;

impl Write for Saida {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        escrever_tudo(descritor::SAIDA, texto.as_bytes()).map_err(|_| fmt::Error)
    }
}

/// Saída de erros (descritor 2), para usar com `write!`.
pub struct Erros;

impl Write for Erros {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        escrever_tudo(descritor::ERROS, texto.as_bytes()).map_err(|_| fmt::Error)
    }
}

#[doc(hidden)]
pub fn _imprimir(descritor: usize, args: fmt::Arguments) {
    // Junta o texto antes de mandar, para uma linha sair inteira numa
    // chamada só e não se misturar com a de outro processo.
    let mut juntos = Juntar {
        descritor,
        bytes: [0; 256],
        tamanho: 0,
    };
    let _ = juntos.write_fmt(args);
    let _ = juntos.esvaziar();
}

/// Guarda até 256 bytes antes de chamar o núcleo.
struct Juntar {
    descritor: usize,
    bytes: [u8; 256],
    tamanho: usize,
}

impl Juntar {
    fn esvaziar(&mut self) -> fmt::Result {
        if self.tamanho > 0 {
            escrever_tudo(self.descritor, &self.bytes[..self.tamanho]).map_err(|_| fmt::Error)?;
            self.tamanho = 0;
        }
        Ok(())
    }
}

impl Write for Juntar {
    fn write_str(&mut self, texto: &str) -> fmt::Result {
        // Quebra só em fronteira de letra, para não cortar um "ã" no meio.
        for letra in texto.chars() {
            let mut utf8 = [0; 4];
            let bytes = letra.encode_utf8(&mut utf8).as_bytes();
            if self.tamanho + bytes.len() > self.bytes.len() {
                self.esvaziar()?;
            }
            self.bytes[self.tamanho..self.tamanho + bytes.len()].copy_from_slice(bytes);
            self.tamanho += bytes.len();
        }
        Ok(())
    }
}

/// Escreve texto na saída padrão, sem pular linha.
#[macro_export]
macro_rules! imprimir {
    ($($arg:tt)*) => {
        $crate::_imprimir($crate::abi::descritor::SAIDA, format_args!($($arg)*))
    };
}

/// Escreve uma linha na saída padrão.
#[macro_export]
macro_rules! imprimirln {
    () => {
        $crate::_imprimir($crate::abi::descritor::SAIDA, format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::_imprimir($crate::abi::descritor::SAIDA, format_args!("{}\n", format_args!($($arg)*)))
    };
}

/// Escreve uma linha na saída de erros.
#[macro_export]
macro_rules! eimprimirln {
    ($($arg:tt)*) => {
        $crate::_imprimir($crate::abi::descritor::ERROS, format_args!("{}\n", format_args!($($arg)*)))
    };
}

/// Define o ponto de entrada `_start` do programa. A função dada devolve
/// o código de saída (0 = deu certo).
#[macro_export]
macro_rules! programa {
    ($principal:path) => {
        /// Entrada do programa. Só o núcleo chama, com o endereço e o
        /// tamanho dos argumentos.
        ///
        /// # Safety
        ///
        /// `argumentos` aponta para `tamanho` bytes que não mudam.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn _start(argumentos: *const u8, tamanho: usize) -> ! {
            // SEGURANÇA: o núcleo passa o endereço e o tamanho dos
            // argumentos, que ficam na pilha do processo.
            unsafe { $crate::_guardar_argumentos(argumentos, tamanho) };
            let codigo: i32 = $principal();
            $crate::sair(codigo)
        }
    };
}

/// Erro grave no programa: escreve a mensagem e sai com o código 101.
#[panic_handler]
fn panico(info: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Erros, "pânico no programa: {info}");
    sair(101)
}

/// Lê uma linha da entrada (sem o `\n` e o `\r`). `None` no fim da
/// entrada. O que passar da primeira linha (de um canal ou da rede podem
/// vir várias juntas) fica em `pendente` para a próxima vez.
pub fn ler_linha(pendente: &mut alloc::vec::Vec<u8>) -> Option<alloc::string::String> {
    let mut espaco = [0u8; 256];
    loop {
        if let Some(fim) = pendente.iter().position(|&b| b == b'\n') {
            let mut linha: alloc::vec::Vec<u8> = pendente.drain(..=fim).collect();
            linha.pop();
            if linha.ends_with(b"\r") {
                linha.pop();
            }
            return Some(alloc::string::String::from_utf8_lossy(&linha).into_owned());
        }
        let n = ler(descritor::ENTRADA, &mut espaco).ok()?;
        if n == 0 {
            return if pendente.is_empty() {
                None
            } else {
                let linha = core::mem::take(pendente);
                Some(alloc::string::String::from_utf8_lossy(&linha).into_owned())
            };
        }
        pendente.extend_from_slice(&espaco[..n]);
    }
}
