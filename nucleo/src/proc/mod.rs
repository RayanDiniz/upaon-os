//! Processos e agendador.
//!
//! Cada processo tem o próprio espaço de endereços (a metade baixa), uma
//! pilha no núcleo e um estado. O processo 0 é o próprio núcleo: é o monitor
//! com o prompt `upaon>`, que também faz o papel de "ocioso" quando ninguém
//! mais tem o que fazer.
//!
//! O agendador é preemptivo e de revezamento simples: a cada tique do
//! relógio (100 por segundo) o processo que está rodando vai para o fim da
//! fila e o próximo pronto roda. Um processo também pode passar a vez antes
//! (`ceder`), dormir (`dormir`) ou terminar (`sair`).
//!
//! Um processo que termina vira "terminado" e espera alguém (por enquanto,
//! o monitor) recolher o código de saída com `esperar`; só aí a memória e a
//! pilha dele voltam para o sistema.

pub mod elf;
pub mod initrd;

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use upaon_abi::memoria::{TAMANHO_PILHA, TOPO_PILHA};

use crate::memoria::paginas::Tabela;
use crate::memoria::pilhas::Pilha;
use crate::memoria::{self, TAMANHO_PAGINA, Tipo, fisica};
use crate::trava::Trava;
use crate::{arq, tempo};

pub type Pid = u32;

/// Código de saída de um processo encerrado pelo núcleo.
pub const CODIGO_ENCERRADO: i64 = -1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Estado {
    Pronto,
    Rodando,
    /// Dormindo até o tique dado.
    Dormindo(u64),
    Terminado(i64),
}

impl fmt::Display for Estado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Estado::Pronto => f.write_str("pronto"),
            Estado::Rodando => f.write_str("rodando"),
            Estado::Dormindo(_) => f.write_str("dormindo"),
            Estado::Terminado(codigo) => write!(f, "terminado ({codigo})"),
        }
    }
}

struct Processo {
    pid: Pid,
    nome: String,
    estado: Estado,
    /// Metade baixa do processo. O processo 0 (núcleo) não tem.
    espaco: Option<Tabela>,
    /// Pilha do núcleo do processo. O processo 0 usa a pilha do início.
    pilha: Option<Pilha>,
    /// Onde a troca de contexto guardou o `sp` enquanto ele não roda.
    sp: usize,
    /// Por que o núcleo encerrou o processo, se foi o caso.
    motivo: Option<String>,
}

struct Agendador {
    processos: BTreeMap<Pid, Box<Processo>>,
    fila: VecDeque<Pid>,
    atual: Pid,
    proximo_pid: Pid,
}

static AGENDADOR: Trava<Agendador> = Trava::new(Agendador {
    processos: BTreeMap::new(),
    fila: VecDeque::new(),
    atual: 0,
    proximo_pid: 1,
});

/// Registra o próprio núcleo como processo 0. Chamar uma vez, antes de
/// ligar as interrupções.
pub fn iniciar() {
    let mut ag = AGENDADOR.pegar();
    ag.processos.insert(
        0,
        Box::new(Processo {
            pid: 0,
            nome: "núcleo".to_string(),
            estado: Estado::Rodando,
            espaco: None,
            pilha: None,
            sp: 0,
            motivo: None,
        }),
    );
}

#[derive(Debug)]
pub enum ErroCriar {
    NaoEncontrado,
    Elf(elf::Erro),
    SemMemoria,
}

impl fmt::Display for ErroCriar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroCriar::NaoEncontrado => f.write_str("programa não encontrado"),
            ErroCriar::Elf(erro) => write!(f, "o programa {erro}"),
            ErroCriar::SemMemoria => f.write_str("faltou memória"),
        }
    }
}

/// Cria um processo com o programa `nome` do initrd. Ele entra no fim da
/// fila e começa a rodar na vez dele.
pub fn criar(nome: &str) -> Result<Pid, ErroCriar> {
    let programa = initrd::achar(nome).ok_or(ErroCriar::NaoEncontrado)?;
    criar_de(nome, programa.dados)
}

/// Cria um processo a partir de um programa ELF já na memória.
pub fn criar_de(nome: &str, programa: &[u8]) -> Result<Pid, ErroCriar> {
    let mut espaco = memoria::nova_tabela_processo().map_err(|_| ErroCriar::SemMemoria)?;
    let preparo = carregar(programa, &mut espaco).and_then(|entrada| {
        let pilha = Pilha::nova().map_err(|_| ErroCriar::SemMemoria)?;
        Ok((entrada, pilha))
    });
    let (entrada, pilha) = match preparo {
        Ok(pronto) => pronto,
        Err(erro) => {
            espaco.liberar_processo();
            return Err(erro);
        }
    };
    // SEGURANÇA: a pilha é nova e ninguém mais a usa.
    let sp = unsafe { arq::contexto::preparar_processo(pilha.topo(), entrada, TOPO_PILHA) };

    let mut ag = AGENDADOR.pegar();
    let pid = ag.proximo_pid;
    ag.proximo_pid += 1;
    ag.processos.insert(
        pid,
        Box::new(Processo {
            pid,
            nome: nome.to_string(),
            estado: Estado::Pronto,
            espaco: Some(espaco),
            pilha: Some(pilha),
            sp,
            motivo: None,
        }),
    );
    ag.fila.push_back(pid);
    Ok(pid)
}

/// Carrega o programa e mapeia a pilha do usuário. Devolve a entrada.
fn carregar(programa: &[u8], espaco: &mut Tabela) -> Result<u64, ErroCriar> {
    let entrada = elf::carregar(programa, espaco).map_err(ErroCriar::Elf)?;
    let base = TOPO_PILHA - TAMANHO_PILHA;
    for pagina in (base..TOPO_PILHA).step_by(TAMANHO_PAGINA as usize) {
        let fisico = fisica::alocar_zerada(1).ok_or(ErroCriar::SemMemoria)?;
        if espaco
            .mapear_pagina(pagina, fisico, Tipo::UsuarioDados)
            .is_err()
        {
            fisica::liberar(fisico, 1);
            return Err(ErroCriar::SemMemoria);
        }
    }
    Ok(entrada)
}

/// Número do processo que está rodando.
pub fn atual() -> Pid {
    AGENDADOR.pegar().atual
}

/// Roda `f` com o espaço de endereços do processo atual (`None` no
/// processo 0). As interrupções ficam desligadas enquanto isso.
pub fn com_espaco_atual<R>(f: impl FnOnce(Option<&Tabela>) -> R) -> R {
    let ag = AGENDADOR.pegar();
    let processo = &ag.processos[&ag.atual];
    f(processo.espaco.as_ref())
}

impl Agendador {
    /// Acorda quem já dormiu o bastante.
    fn acordar(&mut self) {
        let agora = tempo::tiques();
        let mut acordados = Vec::new();
        for processo in self.processos.values_mut() {
            if let Estado::Dormindo(ate) = processo.estado
                && agora >= ate
            {
                processo.estado = Estado::Pronto;
                acordados.push(processo.pid);
            }
        }
        self.fila.extend(acordados);
    }

    /// Escolhe o próximo processo. Devolve o que a troca precisa, ou
    /// `None` se o atual continua.
    fn escolher(&mut self) -> Option<Troca> {
        self.acordar();
        let atual = self.atual;
        if let Some(processo) = self.processos.get_mut(&atual)
            && processo.estado == Estado::Rodando
        {
            processo.estado = Estado::Pronto;
            self.fila.push_back(atual);
        }
        // A fila pode ter pids que já terminaram ou foram encerrados.
        let proximo = loop {
            let pid = self.fila.pop_front()?;
            if self.processos.get(&pid).map(|p| p.estado) == Some(Estado::Pronto) {
                break pid;
            }
        };
        self.processos.get_mut(&proximo)?.estado = Estado::Rodando;
        if proximo == atual {
            return None;
        }
        self.atual = proximo;
        let guardar_sp = &raw mut self.processos.get_mut(&atual)?.sp;
        let novo = &self.processos[&proximo];
        Some(Troca {
            guardar_sp,
            novo_sp: novo.sp,
            espaco: novo.espaco.as_ref().map(|t| t as *const Tabela),
            topo_pilha: novo.pilha.as_ref().map(Pilha::topo),
        })
    }
}

/// O que é preciso para trocar de processo, tirado de dentro da trava.
struct Troca {
    guardar_sp: *mut usize,
    novo_sp: usize,
    espaco: Option<*const Tabela>,
    topo_pilha: Option<u64>,
}

/// Passa a vez para o próximo processo pronto, se houver. Devolve se
/// trocou (e, se trocou, só volta quando for a vez deste de novo).
pub fn ceder() -> bool {
    let interrupcoes = arq::desligar_interrupcoes_salvando();
    let troca = AGENDADOR.pegar().escolher();
    let trocou = troca.is_some();
    if let Some(troca) = troca {
        // SEGURANÇA: as interrupções estão desligadas e há um processador
        // só, então nada muda o agendador entre soltar a trava e trocar. O
        // espaço e a pilha do próximo processo existem até ele ser recolhido
        // por `esperar`, o que só acontece com ele terminado e fora da vez.
        // O processo de saída (mesmo terminado) só tem a pilha liberada
        // depois, por quem o recolher.
        unsafe {
            memoria::ativar_espaco(troca.espaco.map(|t| &*t));
            if let Some(topo) = troca.topo_pilha {
                arq::contexto::definir_pilha_nucleo(topo);
            }
            arq::contexto::trocar(troca.guardar_sp, troca.novo_sp);
        }
    }
    arq::restaurar_interrupcoes(interrupcoes);
    trocou
}

/// Chamado a cada tique do relógio, já fora do tratamento da interrupção
/// (o controlador já foi avisado): troca de processo se houver outro pronto.
pub fn tique() {
    ceder();
}

/// Põe o processo atual para dormir por `tiques` tiques.
pub fn dormir(tiques: u64) {
    {
        let mut ag = AGENDADOR.pegar();
        let atual = ag.atual;
        if atual == 0 {
            // O núcleo não dorme pelo agendador; quem precisa espera.
            return;
        }
        if let Some(processo) = ag.processos.get_mut(&atual) {
            processo.estado = Estado::Dormindo(tempo::tiques() + tiques.max(1));
        }
    }
    ceder();
}

/// Termina o processo atual com `codigo`. Não volta.
pub fn sair(codigo: i64) -> ! {
    terminar_atual(codigo, None)
}

/// Encerra o processo atual por um erro dele (por exemplo, acesso a
/// memória que não é dele). Não volta. Se o erro foi no próprio núcleo,
/// para tudo.
pub fn encerrar_atual(motivo: &str) -> ! {
    if atual() == 0 {
        panic!("o núcleo tentou encerrar a si mesmo: {motivo}");
    }
    terminar_atual(CODIGO_ENCERRADO, Some(motivo.to_string()))
}

fn terminar_atual(codigo: i64, motivo: Option<String>) -> ! {
    {
        let mut ag = AGENDADOR.pegar();
        let atual = ag.atual;
        assert!(atual != 0, "o processo 0 (núcleo) não termina");
        if let Some(processo) = ag.processos.get_mut(&atual) {
            processo.estado = Estado::Terminado(codigo);
            processo.motivo = motivo;
        }
    }
    // Como o processo não volta para a fila, esta troca nunca retorna. Há
    // sempre outro pronto: o processo 0.
    ceder();
    unreachable!("um processo terminado voltou a rodar");
}

/// Como um processo terminou.
pub struct Fim {
    pub nome: String,
    pub codigo: i64,
    pub motivo: Option<String>,
}

/// Se o processo `pid` terminou, recolhe: devolve a memória e a pilha dele
/// e diz como terminou. `None` se ainda roda ou se não existe.
pub fn esperar(pid: Pid) -> Option<Fim> {
    let processo = {
        let mut ag = AGENDADOR.pegar();
        if pid == ag.atual || !matches!(ag.processos.get(&pid)?.estado, Estado::Terminado(_)) {
            return None;
        }
        ag.processos.remove(&pid)?
    };
    let Estado::Terminado(codigo) = processo.estado else {
        unreachable!()
    };
    let Processo {
        nome,
        motivo,
        espaco,
        pilha,
        ..
    } = *processo;
    if let Some(espaco) = espaco {
        espaco.liberar_processo();
    }
    drop(pilha);
    Some(Fim {
        nome,
        codigo,
        motivo,
    })
}

/// Encerra o processo `pid` (que não pode ser o atual nem o 0). Depois
/// ainda é preciso recolher com `esperar`.
pub fn matar(pid: Pid, motivo: &str) -> bool {
    let mut ag = AGENDADOR.pegar();
    if pid == 0 || pid == ag.atual {
        return false;
    }
    match ag.processos.get_mut(&pid) {
        Some(processo) if !matches!(processo.estado, Estado::Terminado(_)) => {
            processo.estado = Estado::Terminado(CODIGO_ENCERRADO);
            processo.motivo = Some(motivo.to_string());
            true
        }
        _ => false,
    }
}

/// Resumo de um processo para o comando `processos`.
pub struct Resumo {
    pub pid: Pid,
    pub nome: String,
    pub estado: Estado,
}

pub fn listar() -> Vec<Resumo> {
    AGENDADOR
        .pegar()
        .processos
        .values()
        .map(|p| Resumo {
            pid: p.pid,
            nome: p.nome.clone(),
            estado: p.estado,
        })
        .collect()
}
