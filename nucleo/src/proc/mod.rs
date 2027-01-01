//! Processos e agendador.
//!
//! Cada processo tem o próprio espaço de endereços (a metade baixa), uma
//! pilha no núcleo, descritores abertos, uma pasta atual e um pai. O
//! processo 0 é o próprio núcleo. Com o `farol` rodando (processo 1), o
//! processo 0 só faz o papel de "ocioso": roda quando ninguém mais tem o que
//! fazer. No modo monitor, ele é o prompt `upaon>` e entra no revezamento.
//!
//! O agendador é preemptivo e de revezamento simples: a cada tique do
//! relógio (100 por segundo) o processo que está rodando vai para o fim da
//! fila e o próximo pronto roda. Um processo também pode passar a vez antes
//! (`ceder`), dormir (`dormir`), esperar um evento (`bloquear`: teclado,
//! canal, filho terminando) ou terminar (`sair`).
//!
//! Um processo que termina fecha os descritores, passa os filhos para o
//! processo 1 e vira "terminado", esperando o pai recolher o código de
//! saída com `esperar`; só aí a memória e a pilha dele voltam para o
//! sistema.
//!
//! Com vários processadores (Etapa 11), a fila é uma só e cada processador
//! tem o próprio processo atual e um processo ocioso só dele (o 0 no
//! primeiro). Um processo marca em que processador está (`rodando_em`) do
//! momento em que é escolhido até a troca seguinte terminar, quando o
//! processador já guardou o contexto dele (`terminar_troca`); só então
//! outro processador pode escolhê-lo ou o pai pode recolhê-lo. Como um
//! aviso (`acordar`) pode chegar de outro processador entre a conferência
//! e o `bloquear`, quem bloqueia acorda sozinho depois de dois tiques e
//! confere de novo.

pub mod elf;
pub mod initrd;

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use upaon_abi::memoria::{FIM_MAPAS, INICIO_MAPAS, MAXIMO_ARGUMENTOS, TAMANHO_PILHA, TOPO_PILHA};
use upaon_abi::usuario::MAXIMO_GRUPOS;

use crate::arq::MAX_CPUS;
use crate::arquivos::Descritor;
use crate::memoria::paginas::Tabela;
use crate::memoria::pilhas::Pilha;
use crate::memoria::{self, TAMANHO_PAGINA, Tipo, fisica};
use crate::trava::Trava;
use crate::{arq, tempo};

pub type Pid = u32;

/// Quem é o dono de um processo (Etapa 7). As permissões dos arquivos são
/// conferidas com o usuário `efetivo`, que é a raiz (0) num programa da
/// raiz marcado com `COMO_DONO` (o `elevar`); o `uid` é quem abriu a
/// sessão.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Credenciais {
    pub uid: u32,
    pub efetivo: u32,
    pub gid: u32,
    pub grupos: [u32; MAXIMO_GRUPOS],
    pub quantos_grupos: usize,
    /// O que o processo pode usar além dos arquivos (os bits de
    /// `upaon_abi::acesso`, Etapa 15): um app de fora só tem o que a
    /// pessoa deu.
    pub acessos: u32,
}

impl Credenciais {
    pub const RAIZ: Credenciais = Credenciais {
        uid: 0,
        efetivo: 0,
        gid: 0,
        grupos: [0; MAXIMO_GRUPOS],
        quantos_grupos: 0,
        acessos: upaon_abi::acesso::TODOS,
    };

    pub fn raiz(&self) -> bool {
        self.efetivo == 0
    }

    pub fn pode(&self, acesso: u32) -> bool {
        self.acessos & acesso == acesso
    }

    pub fn no_grupo(&self, grupo: u32) -> bool {
        self.gid == grupo || self.grupos[..self.quantos_grupos].contains(&grupo)
    }
}

/// Código de saída de um processo encerrado pelo núcleo.
pub const CODIGO_ENCERRADO: i64 = -1;
/// O processo que adota os órfãos (o `farol`).
const PID_INICIAL: Pid = 1;

/// Algo que um processo bloqueado espera.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Evento {
    /// Chegou algo do teclado ou da serial.
    Entrada,
    /// Um canal ganhou bytes, espaço ou perdeu uma ponta.
    Canal(u64),
    /// Um filho do processo dado terminou.
    Filho(Pid),
    /// Algo mudou na rede (e, por garantia, a cada 50 ms).
    Rede,
    /// Chegou um evento do toque, do mouse ou do teclado para o dono dos
    /// eventos (o serviço `entrada`).
    Eventos,
    /// O anel do som ganhou espaço (Etapa 12).
    Som,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Estado {
    Pronto,
    Rodando,
    /// Dormindo até o tique dado.
    Dormindo(u64),
    Bloqueado(Evento),
    Terminado(i64),
}

impl fmt::Display for Estado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Estado::Pronto => f.write_str("pronto"),
            Estado::Rodando => f.write_str("rodando"),
            Estado::Dormindo(_) => f.write_str("dormindo"),
            Estado::Bloqueado(_) => f.write_str("esperando"),
            Estado::Terminado(codigo) => write!(f, "terminado ({codigo})"),
        }
    }
}

struct Processo {
    pid: Pid,
    pai: Pid,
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
    descritores: Vec<Option<Descritor>>,
    pasta: String,
    /// Onde o próximo `mapear` começa.
    proximo_mapa: u64,
    credenciais: Credenciais,
    /// Onde a próxima memória emprestada é mapeada (numa faixa separada da
    /// de `mapear`, para o heap continuar crescendo sem buracos).
    proximo_emprestado: u64,
    /// Memória que não é só do processo (a tela, a memória compartilhada):
    /// sai das tabelas antes de elas serem liberadas, sem voltar para a
    /// memória livre.
    emprestadas: Vec<Emprestada>,
    /// O processador em que o processo roda, ou em que rodou até a troca
    /// terminar de guardar o contexto dele.
    rodando_em: Option<usize>,
    /// Bloqueado com vários processadores: acorda sozinho neste tique.
    prazo: Option<u64>,
}

/// Onde começa a faixa da memória emprestada de cada processo (a tela e a
/// memória compartilhada), dentro da faixa de `mapear` e longe do heap, que
/// começa até 1 TiB depois de `INICIO_MAPAS`.
const INICIO_EMPRESTADAS: u64 = 0x0000_6000_0000_0000;

/// Páginas mapeadas no processo que pertencem a outro dono.
pub struct Emprestada {
    inicio: u64,
    paginas: usize,
    /// Mantém a memória compartilhada viva enquanto o processo a usa.
    _guardar: Option<Arc<crate::memoria::compartilhada::Compartilhada>>,
}

/// Tira das tabelas as páginas emprestadas (sem liberar as páginas) e
/// depois libera o resto.
fn liberar_espaco(mut espaco: Tabela, emprestadas: Vec<Emprestada>) {
    for emprestada in &emprestadas {
        for i in 0..emprestada.paginas as u64 {
            espaco.desmapear(emprestada.inicio + i * TAMANHO_PAGINA);
        }
    }
    espaco.liberar_processo();
    drop(emprestadas);
}

struct Agendador {
    processos: BTreeMap<Pid, Box<Processo>>,
    fila: VecDeque<Pid>,
    /// O processo atual de cada processador.
    atual: [Pid; MAX_CPUS],
    /// O processo que cada processador deixou na última troca, até ela
    /// terminar.
    anterior: [Option<Pid>; MAX_CPUS],
    /// O processo ocioso de cada processador (o 0 no primeiro).
    ociosos: [Option<Pid>; MAX_CPUS],
    proximo_pid: Pid,
    /// Com o `farol` rodando, o processo 0 só roda quando ninguém mais pode.
    nucleo_ocioso: bool,
}

static AGENDADOR: Trava<Agendador> = Trava::new(Agendador {
    processos: BTreeMap::new(),
    fila: VecDeque::new(),
    atual: [0; MAX_CPUS],
    anterior: [None; MAX_CPUS],
    ociosos: [None; MAX_CPUS],
    proximo_pid: 1,
    nucleo_ocioso: false,
});

impl Agendador {
    /// O processo atual deste processador. Chamar com a trava pega (as
    /// interrupções desligadas, então o código não muda de processador).
    fn aqui(&self) -> Pid {
        self.atual[arq::cpu_atual()]
    }

    /// Se é um processo do próprio núcleo (o 0 ou um ocioso), que não
    /// bloqueia nem termina.
    fn do_nucleo(&self, pid: Pid) -> bool {
        pid == 0 || self.ociosos.contains(&Some(pid))
    }
}

/// Registra o próprio núcleo como processo 0. Chamar uma vez, antes de
/// ligar as interrupções.
pub fn iniciar() {
    let mut ag = AGENDADOR.pegar();
    ag.processos.insert(
        0,
        Box::new(Processo {
            pid: 0,
            pai: 0,
            nome: "núcleo".to_string(),
            estado: Estado::Rodando,
            espaco: None,
            pilha: None,
            sp: 0,
            motivo: None,
            descritores: Vec::new(),
            pasta: "/".to_string(),
            proximo_mapa: 0,
            credenciais: Credenciais::RAIZ,
            proximo_emprestado: INICIO_EMPRESTADAS,
            emprestadas: Vec::new(),
            rodando_em: Some(0),
            prazo: None,
        }),
    );
    ag.ociosos[0] = Some(0);
}

/// Cria o processo ocioso do processador `cpu` (Etapa 11), com a pilha em
/// que ele vai acordar. Chamado pelo primeiro processador antes de acordar
/// o outro.
#[cfg_attr(target_arch = "aarch64", allow(dead_code))] // só os vários processadores do x86_64
pub fn registrar_ocioso(cpu: usize, pilha: Pilha) {
    let mut ag = AGENDADOR.pegar();
    // Números do fim da faixa, para o `farol` continuar sendo o processo 1.
    let pid = Pid::MAX - cpu as Pid;
    ag.processos.insert(
        pid,
        Box::new(Processo {
            pid,
            pai: 0,
            nome: alloc::format!("ocioso {cpu}"),
            estado: Estado::Rodando,
            espaco: None,
            pilha: Some(pilha),
            sp: 0,
            motivo: None,
            descritores: Vec::new(),
            pasta: "/".to_string(),
            proximo_mapa: 0,
            credenciais: Credenciais::RAIZ,
            proximo_emprestado: INICIO_EMPRESTADAS,
            emprestadas: Vec::new(),
            rodando_em: Some(cpu),
            prazo: None,
        }),
    );
    ag.ociosos[cpu] = Some(pid);
    ag.atual[cpu] = pid;
}

/// O processador `cpu` não respondeu a tempo: o processo ocioso dele sai,
/// mas a pilha fica, porque ele pode acordar atrasado e ainda usá-la (ver
/// `arq::x86_64::cpus`).
#[cfg_attr(target_arch = "aarch64", allow(dead_code))]
pub fn abandonar_ocioso(cpu: usize) {
    let processo = {
        let mut ag = AGENDADOR.pegar();
        let Some(pid) = ag.ociosos[cpu].take() else {
            return;
        };
        ag.processos.remove(&pid)
    };
    core::mem::forget(processo);
}

/// O laço do processo ocioso de um dos outros processadores: espera
/// interrupções. Cada tique repassado pelo primeiro processador pode trocar
/// para um processo pronto.
#[cfg_attr(target_arch = "aarch64", allow(dead_code))] // só os vários processadores do x86_64
pub fn ocioso(_cpu: usize) -> ! {
    loop {
        arq::restaurar_interrupcoes(true);
        arq::esperar_interrupcao();
    }
}

/// Daqui em diante, o processo 0 só roda quando ninguém mais pode.
pub fn nucleo_ocioso() {
    AGENDADOR.pegar().nucleo_ocioso = true;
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

/// Como um processo novo começa.
pub struct Partida<'a> {
    pub nome: &'a str,
    /// Argumentos separados por bytes zero (o primeiro é o nome).
    pub argumentos: &'a [u8],
    /// Entrada, saída e erros.
    pub descritores: [Option<Descritor>; 3],
    pub pasta: &'a str,
    pub credenciais: Credenciais,
}

/// Cria um processo com o programa `nome` da pasta de programas, filho do
/// processo atual, com o console nos descritores 0 a 2. Usado pelo monitor
/// e para criar o `farol`.
pub fn criar(nome: &str) -> Result<Pid, ErroCriar> {
    let mut caminho = String::from(crate::arquivos::PASTA_PROGRAMAS);
    caminho.push('/');
    caminho.push_str(nome);
    let (programa, _) =
        crate::arquivos::ler_programa(&caminho).map_err(|_| ErroCriar::NaoEncontrado)?;
    let console = crate::arquivos::abrir(
        "/disp/console",
        upaon_abi::modo::LER | upaon_abi::modo::ESCREVER,
    )
    .map_err(|_| ErroCriar::SemMemoria)?;
    let mut argumentos = Vec::from(nome.as_bytes());
    argumentos.push(0);
    criar_de(
        programa.bytes(),
        Partida {
            nome,
            argumentos: &argumentos,
            descritores: [Some(console.clone()), Some(console.clone()), Some(console)],
            pasta: "/",
            credenciais: credenciais(),
        },
    )
}

/// Cria um processo a partir de um programa ELF já na memória, filho do
/// processo atual. Ele entra no fim da fila e começa a rodar na vez dele.
pub fn criar_de(programa: &[u8], partida: Partida) -> Result<Pid, ErroCriar> {
    let argumentos = &partida.argumentos[..partida.argumentos.len().min(MAXIMO_ARGUMENTOS)];
    let mut espaco = memoria::nova_tabela_processo().map_err(|_| ErroCriar::SemMemoria)?;
    // ASLR: o topo da pilha e o começo da memória de `mapear` também são
    // sorteados (até 256 MiB abaixo do topo e até 1 TiB acima do começo).
    let topo = TOPO_PILHA - elf::sortear(1 << 16) * TAMANHO_PAGINA;
    let primeiro_mapa = INICIO_MAPAS + elf::sortear(1 << 28) * TAMANHO_PAGINA;
    let preparo =
        carregar(programa, argumentos, &mut espaco, topo).and_then(|(entrada, sp_usuario)| {
            let pilha = Pilha::nova().map_err(|_| ErroCriar::SemMemoria)?;
            Ok((entrada, sp_usuario, pilha))
        });
    let (entrada, sp_usuario, pilha) = match preparo {
        Ok(pronto) => pronto,
        Err(erro) => {
            espaco.liberar_processo();
            return Err(erro);
        }
    };
    // Os argumentos ficam logo acima do `sp` do programa.
    let endereco_argumentos = topo - argumentos.len() as u64;
    // SEGURANÇA: a pilha é nova e ninguém mais a usa.
    let sp = unsafe {
        arq::contexto::preparar_processo(
            pilha.topo(),
            entrada,
            sp_usuario,
            [endereco_argumentos, argumentos.len() as u64],
        )
    };

    let [entrada0, saida, erros] = partida.descritores;
    let mut ag = AGENDADOR.pegar();
    let pid = ag.proximo_pid;
    ag.proximo_pid += 1;
    let pai = ag.aqui();
    ag.processos.insert(
        pid,
        Box::new(Processo {
            pid,
            pai,
            nome: partida.nome.to_string(),
            estado: Estado::Pronto,
            espaco: Some(espaco),
            pilha: Some(pilha),
            sp,
            motivo: None,
            descritores: alloc::vec![entrada0, saida, erros],
            pasta: partida.pasta.to_string(),
            proximo_mapa: primeiro_mapa,
            credenciais: partida.credenciais,
            proximo_emprestado: INICIO_EMPRESTADAS,
            emprestadas: Vec::new(),
            rodando_em: None,
            prazo: None,
        }),
    );
    ag.fila.push_back(pid);
    Ok(pid)
}

/// Carrega o programa, mapeia a pilha do usuário abaixo de `topo` e copia
/// os argumentos para o topo dela. Devolve a entrada e o `sp` inicial do
/// programa.
fn carregar(
    programa: &[u8],
    argumentos: &[u8],
    espaco: &mut Tabela,
    topo: u64,
) -> Result<(u64, u64), ErroCriar> {
    let entrada = elf::carregar(programa, espaco).map_err(ErroCriar::Elf)?;
    let base = topo - TAMANHO_PILHA;
    for pagina in (base..topo).step_by(TAMANHO_PAGINA as usize) {
        let fisico = fisica::alocar_zerada(1).ok_or(ErroCriar::SemMemoria)?;
        if espaco
            .mapear_pagina(pagina, fisico, Tipo::UsuarioDados)
            .is_err()
        {
            fisica::liberar(fisico, 1);
            return Err(ErroCriar::SemMemoria);
        }
    }
    let inicio = topo - argumentos.len() as u64;
    for (i, &byte) in argumentos.iter().enumerate() {
        let (fisico, _) = espaco
            .traduzir_usuario(inicio + i as u64)
            .expect("pilha mapeada acima");
        // SEGURANÇA: página da pilha do processo, acabada de mapear, vista
        // pelo mapa direto.
        unsafe { (memoria::fisico_para_virtual(fisico) as *mut u8).write(byte) };
    }
    Ok((entrada, inicio & !0xF))
}

/// Quem é o dono do processo atual.
pub fn credenciais() -> Credenciais {
    let ag = AGENDADOR.pegar();
    ag.processos
        .get(&ag.aqui())
        .map(|p| p.credenciais)
        .unwrap_or(Credenciais::RAIZ)
}

/// Troca o dono do processo atual.
pub fn trocar_credenciais(credenciais: Credenciais) {
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    if let Some(p) = ag.processos.get_mut(&atual) {
        p.credenciais = credenciais;
    }
}

/// Troca os acessos do filho `pid` do processo atual e dos processos que
/// ele criou, sem passar dos do processo atual. `false` quando `pid` não é
/// um filho deste processo.
pub fn dar_acessos(pid: Pid, acessos: u32) -> bool {
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    let limite = ag
        .processos
        .get(&atual)
        .map(|p| p.credenciais.acessos)
        .unwrap_or(0);
    if pid == atual || ag.processos.get(&pid).is_none_or(|p| p.pai != atual) {
        return false;
    }
    let acessos = acessos & limite;
    // O filho e, de geração em geração, os processos que ele criou.
    let mut alcancados = alloc::vec![pid];
    let mut i = 0;
    while i < alcancados.len() {
        let pai = alcancados[i];
        for p in ag.processos.values() {
            if p.pai == pai && p.pid != pai && !alcancados.contains(&p.pid) {
                alcancados.push(p.pid);
            }
        }
        i += 1;
    }
    for pid in alcancados {
        if let Some(p) = ag.processos.get_mut(&pid) {
            p.credenciais.acessos = acessos;
        }
    }
    true
}

/// O usuário (o que abriu a sessão) de um processo, se ele existe.
pub fn usuario_de(pid: Pid) -> Option<u32> {
    AGENDADOR
        .pegar()
        .processos
        .get(&pid)
        .map(|p| p.credenciais.uid)
}

/// Número do processo que está rodando.
pub fn atual() -> Pid {
    AGENDADOR.pegar().aqui()
}

/// Roda `f` com o espaço de endereços do processo atual (`None` no
/// processo 0). As interrupções ficam desligadas enquanto isso.
pub fn com_espaco_atual<R>(f: impl FnOnce(Option<&Tabela>) -> R) -> R {
    let ag = AGENDADOR.pegar();
    let processo = &ag.processos[&ag.aqui()];
    f(processo.espaco.as_ref())
}

/// Reserva `tamanho` bytes (arredondados para páginas) de memória nova e
/// zerada para o processo atual. Devolve o endereço.
pub fn mapear(tamanho: u64) -> Option<u64> {
    let paginas = tamanho.div_ceil(TAMANHO_PAGINA);
    if paginas == 0 {
        return None;
    }
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    let processo = ag.processos.get_mut(&atual)?;
    let inicio = processo.proximo_mapa;
    let fim = inicio.checked_add(paginas * TAMANHO_PAGINA)?;
    if fim > INICIO_EMPRESTADAS {
        return None;
    }
    let espaco = processo.espaco.as_mut()?;
    for pagina in (inicio..fim).step_by(TAMANHO_PAGINA as usize) {
        let fisico = fisica::alocar_zerada(1)?;
        if espaco
            .mapear_pagina(pagina, fisico, Tipo::UsuarioDados)
            .is_err()
        {
            fisica::liberar(fisico, 1);
            // O que já foi mapeado fica com o processo (volta quando ele terminar).
            processo.proximo_mapa = pagina;
            return None;
        }
    }
    processo.proximo_mapa = fim;
    Some(inicio)
}

/// Mapeia no processo atual as páginas físicas dadas, que não são dele
/// (a tela, uma memória compartilhada). Devolve o endereço.
pub fn mapear_emprestadas(
    paginas: &[u64],
    guardar: Option<Arc<crate::memoria::compartilhada::Compartilhada>>,
) -> Option<u64> {
    if paginas.is_empty() {
        return None;
    }
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    let processo = ag.processos.get_mut(&atual)?;
    let inicio = processo.proximo_emprestado;
    let fim = inicio.checked_add(paginas.len() as u64 * TAMANHO_PAGINA)?;
    if fim > FIM_MAPAS {
        return None;
    }
    let espaco = processo.espaco.as_mut()?;
    for (i, &fisico) in paginas.iter().enumerate() {
        let virtual_ = inicio + i as u64 * TAMANHO_PAGINA;
        if espaco
            .mapear_pagina(virtual_, fisico, Tipo::UsuarioDados)
            .is_err()
        {
            for j in 0..i as u64 {
                espaco.desmapear(inicio + j * TAMANHO_PAGINA);
            }
            return None;
        }
    }
    processo.proximo_emprestado = fim;
    processo.emprestadas.push(Emprestada {
        inicio,
        paginas: paginas.len(),
        _guardar: guardar,
    });
    Some(inicio)
}

/// Tira do processo atual o mapa emprestado que começa em `inicio` (sem
/// liberar as páginas; a memória compartilhada volta para a memória livre
/// quando ninguém mais a usa).
pub fn desmapear_emprestada(inicio: u64) -> bool {
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    let Some(processo) = ag.processos.get_mut(&atual) else {
        return false;
    };
    let Some(i) = processo.emprestadas.iter().position(|e| e.inicio == inicio) else {
        return false;
    };
    let emprestada = processo.emprestadas.remove(i);
    if let Some(espaco) = processo.espaco.as_mut() {
        for j in 0..emprestada.paginas as u64 {
            espaco.desmapear(inicio + j * TAMANHO_PAGINA);
        }
    }
    drop(ag);
    drop(emprestada);
    true
}

// ---- Descritores e pasta atual ----

/// O descritor `numero` do processo atual.
pub fn descritor(numero: usize) -> Option<Descritor> {
    let ag = AGENDADOR.pegar();
    ag.processos[&ag.aqui()].descritores.get(numero)?.clone()
}

/// Guarda um descritor no primeiro número livre do processo atual.
pub fn instalar_descritor(descritor: Descritor) -> usize {
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    let lista = &mut ag
        .processos
        .get_mut(&atual)
        .expect("processo atual")
        .descritores;
    match lista.iter().position(Option::is_none) {
        Some(livre) => {
            lista[livre] = Some(descritor);
            livre
        }
        None => {
            lista.push(Some(descritor));
            lista.len() - 1
        }
    }
}

/// Máximo de descritores por processo.
const MAXIMO_DESCRITORES: usize = 256;

/// Põe `descritor` no número `numero` (fechando o que havia). Devolve o
/// que havia, para ser solto fora da trava.
pub fn trocar_descritor(
    numero: usize,
    descritor: Option<Descritor>,
) -> Result<Option<Descritor>, ()> {
    if numero >= MAXIMO_DESCRITORES {
        return Err(());
    }
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    let lista = &mut ag
        .processos
        .get_mut(&atual)
        .expect("processo atual")
        .descritores;
    if lista.len() <= numero {
        lista.resize(numero + 1, None);
    }
    Ok(core::mem::replace(&mut lista[numero], descritor))
}

/// Pasta atual do processo atual.
pub fn pasta_atual() -> String {
    let ag = AGENDADOR.pegar();
    ag.processos[&ag.aqui()].pasta.clone()
}

pub fn mudar_pasta(pasta: String) {
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    if let Some(p) = ag.processos.get_mut(&atual) {
        p.pasta = pasta;
    }
}

// ---- Agendador ----

impl Agendador {
    /// Acorda quem já dormiu o bastante e quem bloqueou com prazo vencido.
    fn acordar_dorminhocos(&mut self) {
        let agora = tempo::tiques();
        let mut acordados = Vec::new();
        for processo in self.processos.values_mut() {
            let venceu = match processo.estado {
                Estado::Dormindo(ate) => agora >= ate,
                Estado::Bloqueado(_) => processo.prazo.is_some_and(|p| agora >= p),
                _ => false,
            };
            if venceu {
                processo.estado = Estado::Pronto;
                processo.prazo = None;
                acordados.push(processo.pid);
            }
        }
        self.fila.extend(acordados);
    }

    fn pronto(&self, pid: Pid) -> bool {
        self.processos.get(&pid).map(|p| p.estado) == Some(Estado::Pronto)
    }

    /// Solta o processo que este processador deixou na última troca, que
    /// já terminou: outro processador pode escolhê-lo, e o pai, recolhê-lo.
    fn soltar_anterior(&mut self, cpu: usize) {
        if let Some(anterior) = self.anterior[cpu].take()
            && anterior != self.atual[cpu]
            && let Some(p) = self.processos.get_mut(&anterior)
            && p.rodando_em == Some(cpu)
        {
            p.rodando_em = None;
        }
    }

    /// Escolhe o próximo processo deste processador. Devolve o que a troca
    /// precisa, ou `None` se o atual continua.
    fn escolher(&mut self) -> Option<Troca> {
        let cpu = arq::cpu_atual();
        self.soltar_anterior(cpu);
        self.acordar_dorminhocos();
        let atual = self.atual[cpu];
        let ocioso = self.ociosos[cpu];
        if let Some(processo) = self.processos.get_mut(&atual)
            && processo.estado == Estado::Rodando
        {
            processo.estado = Estado::Pronto;
            // O ocioso só entra na fila no primeiro processador, antes do
            // `farol` (quando ele é o monitor).
            let fica_de_fora = Some(atual) == ocioso && (cpu != 0 || self.nucleo_ocioso);
            if !fica_de_fora {
                self.fila.push_back(atual);
            }
        }
        // A fila pode ter pids que já terminaram, dormem, foram encerrados
        // ou ainda estão em outro processador (esses esperam a vez deles).
        let mut adiados = Vec::new();
        let proximo = loop {
            match self.fila.pop_front() {
                // O ocioso de outro processador (o 0, no modo monitor) só
                // roda no dele.
                Some(pid) if self.pronto(pid) && self.do_nucleo(pid) && Some(pid) != ocioso => {
                    adiados.push(pid)
                }
                Some(pid) if self.pronto(pid) => match self.processos[&pid].rodando_em {
                    Some(outro) if outro != cpu => adiados.push(pid),
                    _ => break Some(pid),
                },
                Some(_) => continue,
                // Ninguém pronto: roda o ocioso deste processador.
                None => break ocioso.filter(|&o| self.pronto(o)),
            }
        };
        for pid in adiados.into_iter().rev() {
            self.fila.push_front(pid);
        }
        let proximo = proximo?;
        let novo = self.processos.get_mut(&proximo)?;
        novo.estado = Estado::Rodando;
        novo.rodando_em = Some(cpu);
        if proximo == atual {
            return None;
        }
        self.atual[cpu] = proximo;
        self.anterior[cpu] = Some(atual);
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
        // SEGURANÇA: as interrupções estão desligadas. O processo que sai e
        // o que entra estão marcados neste processador (`rodando_em`), então
        // nenhum outro os escolhe e nenhum pai os recolhe até a troca
        // terminar (`terminar_troca`): o espaço e as pilhas existem.
        unsafe {
            memoria::ativar_espaco(troca.espaco.map(|t| &*t));
            if let Some(topo) = troca.topo_pilha {
                arq::contexto::definir_pilha_nucleo(topo);
            }
            arq::contexto::trocar(troca.guardar_sp, troca.novo_sp);
        }
        terminar_troca();
    }
    arq::restaurar_interrupcoes(interrupcoes);
    trocou
}

/// Logo depois de uma troca, já no processo que entrou: o processador
/// guardou o contexto do que saiu, que fica livre para outro processador e
/// para ser recolhido.
pub fn terminar_troca() {
    let mut ag = AGENDADOR.pegar();
    let cpu = arq::cpu_atual();
    ag.soltar_anterior(cpu);
}

/// Chamado a cada tique do relógio, já fora do tratamento da interrupção
/// (o controlador já foi avisado): sonda a rede e troca de processo se
/// houver outro pronto.
pub fn tique() {
    crate::rede::sondar();
    crate::drivers::sondar_entrada();
    crate::tela::tique();
    if arq::cpus_ligados() > 1 {
        limpar_traducoes();
    }
    ceder();
}

/// O tique repassado aos outros processadores (Etapa 11): só a troca de
/// processo. Os dispositivos ficam com o primeiro.
#[cfg_attr(target_arch = "aarch64", allow(dead_code))] // só os vários processadores do x86_64
pub fn tique_outro() {
    limpar_traducoes();
    ceder();
}

/// Com vários processadores, cada um joga fora as traduções de página a
/// cada tique; as pilhas do núcleo liberadas só voltam a ser usadas depois
/// que todos fizeram isso (`memoria::pilhas`).
fn limpar_traducoes() {
    arq::limpar_traducoes();
    memoria::pilhas::traducoes_limpas(arq::cpu_atual());
}

/// Põe o processo atual para dormir por `tiques` tiques.
pub fn dormir(tiques: u64) {
    if !mudar_estado_atual(Estado::Dormindo(tempo::tiques() + tiques.max(1))) {
        return;
    }
    ceder();
}

/// Para o processo atual até `acordar(evento)`. Quem chama confere de novo
/// a condição na volta (pode ter acordado por outro motivo). Chamar com as
/// interrupções desligadas, logo depois de conferir a condição, para não
/// perder o aviso.
pub fn bloquear(evento: Evento) {
    let interrupcoes = arq::desligar_interrupcoes_salvando();
    if mudar_estado_atual(Estado::Bloqueado(evento)) {
        ceder();
    } else {
        // O núcleo não bloqueia pelo agendador: espera a próxima interrupção.
        arq::restaurar_interrupcoes(true);
        arq::esperar_interrupcao();
    }
    arq::restaurar_interrupcoes(interrupcoes);
}

/// Muda o estado do processo atual (que não seja do núcleo). Diz se
/// mudou.
fn mudar_estado_atual(estado: Estado) -> bool {
    let mut ag = AGENDADOR.pegar();
    let atual = ag.aqui();
    if ag.do_nucleo(atual) {
        return false;
    }
    // Com vários processadores, um aviso de outro pode ter chegado entre a
    // conferência de quem chama e aqui: acorda sozinho e confere de novo.
    let prazo = (matches!(estado, Estado::Bloqueado(_)) && arq::cpus_ligados() > 1)
        .then(|| tempo::tiques() + 2);
    if let Some(processo) = ag.processos.get_mut(&atual) {
        processo.estado = estado;
        processo.prazo = prazo;
    }
    true
}

/// Acorda quem espera `evento`.
pub fn acordar(evento: Evento) {
    let mut ag = AGENDADOR.pegar();
    let mut acordados = Vec::new();
    for processo in ag.processos.values_mut() {
        if processo.estado == Estado::Bloqueado(evento) {
            processo.estado = Estado::Pronto;
            processo.prazo = None;
            acordados.push(processo.pid);
        }
    }
    ag.fila.extend(acordados);
}

/// Termina o processo atual com `codigo`. Não volta.
pub fn sair(codigo: i64) -> ! {
    terminar_atual(codigo, None)
}

/// Encerra o processo atual por um erro dele (por exemplo, acesso a
/// memória que não é dele). Não volta. Se o erro foi no próprio núcleo,
/// para tudo.
pub fn encerrar_atual(motivo: &str) -> ! {
    let do_nucleo = {
        let ag = AGENDADOR.pegar();
        ag.do_nucleo(ag.aqui())
    };
    if do_nucleo {
        panic!("o núcleo tentou encerrar a si mesmo: {motivo}");
    }
    terminar_atual(CODIGO_ENCERRADO, Some(motivo.to_string()))
}

/// Marca o processo como terminado, passa os filhos para o processo 1 e
/// avisa o pai. Devolve os descritores, para serem fechados fora da trava.
fn marcar_terminado(
    ag: &mut Agendador,
    pid: Pid,
    codigo: i64,
    motivo: Option<String>,
) -> Vec<Option<Descritor>> {
    let adotivo = if ag
        .processos
        .get(&PID_INICIAL)
        .is_some_and(|p| !matches!(p.estado, Estado::Terminado(_)) && pid != PID_INICIAL)
    {
        PID_INICIAL
    } else {
        0
    };
    let mut adotou_terminado = false;
    for filho in ag.processos.values_mut() {
        if filho.pai == pid && filho.pid != pid {
            filho.pai = adotivo;
            adotou_terminado |= matches!(filho.estado, Estado::Terminado(_));
        }
    }
    let Some(processo) = ag.processos.get_mut(&pid) else {
        return Vec::new();
    };
    processo.estado = Estado::Terminado(codigo);
    processo.motivo = motivo;
    crate::console::soltar_modo_cru(pid);
    crate::tela::soltar(pid);
    crate::eventos::soltar(pid);
    let pai = processo.pai;
    let descritores = core::mem::take(&mut processo.descritores);
    // Avisa o pai, e o adotivo se ganhou um filho já terminado.
    for quem in [pai, if adotou_terminado { adotivo } else { pai }] {
        let mut acordados = Vec::new();
        if let Some(p) = ag.processos.get_mut(&quem)
            && p.estado == Estado::Bloqueado(Evento::Filho(quem))
        {
            p.estado = Estado::Pronto;
            acordados.push(quem);
        }
        ag.fila.extend(acordados);
    }
    descritores
}

fn terminar_atual(codigo: i64, motivo: Option<String>) -> ! {
    // Sem interrupções até a troca: se o relógio trocasse de processo no
    // meio, este (já terminado) não voltaria mais e os descritores nunca
    // seriam fechados (quem lê de um canal dele esperaria para sempre).
    let _ = arq::desligar_interrupcoes_salvando();
    let (pid, descritores) = {
        let mut ag = AGENDADOR.pegar();
        let atual = ag.aqui();
        assert!(!ag.do_nucleo(atual), "um processo do núcleo não termina");
        (
            atual,
            marcar_terminado(&mut ag, atual, codigo, motivo.clone()),
        )
    };
    if let Some(motivo) = motivo {
        registrar_encerrado(pid, &motivo);
    }
    // Fechar pode acordar outros processos (por exemplo, quem lê de um canal).
    drop(descritores);
    // Como o processo não volta para a fila, esta troca nunca retorna. Há
    // sempre o processo 0 para rodar.
    ceder();
    unreachable!("um processo terminado voltou a rodar");
}

/// Como um processo terminou.
pub struct Fim {
    pub pid: Pid,
    pub nome: String,
    pub codigo: i64,
    pub motivo: Option<String>,
}

/// Se o processo `pid` terminou, recolhe: devolve a memória e a pilha dele
/// e diz como terminou. `None` se ainda roda ou se não existe. Só o pai
/// recolhe (`pid` 0 = qualquer filho terminado).
pub fn recolher(pid: Pid) -> Option<Fim> {
    let processo = {
        let mut ag = AGENDADOR.pegar();
        let pai = ag.aqui();
        let escolhido = ag
            .processos
            .values()
            .find(|p| {
                p.pai == pai
                    && p.pid != pai
                    && (pid == 0 || p.pid == pid)
                    && matches!(p.estado, Estado::Terminado(_))
                    // Ainda no meio da última troca, noutro processador.
                    && p.rodando_em.is_none()
            })?
            .pid;
        ag.processos.remove(&escolhido)?
    };
    let Estado::Terminado(codigo) = processo.estado else {
        unreachable!()
    };
    let Processo {
        pid,
        nome,
        motivo,
        espaco,
        pilha,
        descritores,
        emprestadas,
        ..
    } = *processo;
    drop(descritores);
    if let Some(espaco) = espaco {
        liberar_espaco(espaco, emprestadas);
    }
    drop(pilha);
    Some(Fim {
        pid,
        nome,
        codigo,
        motivo,
    })
}

/// Se o processo atual tem um filho `pid` (0 = qualquer) ainda vivo ou
/// esperando ser recolhido.
pub fn tem_filho(pid: Pid) -> bool {
    let ag = AGENDADOR.pegar();
    let pai = ag.aqui();
    ag.processos
        .values()
        .any(|p| p.pai == pai && p.pid != pai && (pid == 0 || p.pid == pid))
}

/// Espera um filho terminar e recolhe. `None` se não há filho assim.
pub fn esperar(pid: Pid) -> Option<Fim> {
    loop {
        let interrupcoes = arq::desligar_interrupcoes_salvando();
        if let Some(fim) = recolher(pid) {
            arq::restaurar_interrupcoes(interrupcoes);
            return Some(fim);
        }
        if !tem_filho(pid) {
            arq::restaurar_interrupcoes(interrupcoes);
            return None;
        }
        bloquear(Evento::Filho(atual()));
        arq::restaurar_interrupcoes(interrupcoes);
    }
}

/// Encerra o processo `pid`. Não encerra o 0 (núcleo) nem o 1 (`farol`).
/// Se for o atual, não volta. Depois o pai recolhe com `esperar`.
pub fn matar(pid: Pid, motivo: &str) -> bool {
    {
        let ag = AGENDADOR.pegar();
        if ag.do_nucleo(pid) || (pid == PID_INICIAL && ag.nucleo_ocioso) {
            return false;
        }
    }
    if pid == atual() {
        terminar_atual(CODIGO_ENCERRADO, Some(motivo.to_string()));
    }
    let descritores = {
        let mut ag = AGENDADOR.pegar();
        match ag.processos.get(&pid) {
            Some(p) if !matches!(p.estado, Estado::Terminado(_)) => {}
            _ => return false,
        }
        marcar_terminado(&mut ag, pid, CODIGO_ENCERRADO, Some(motivo.to_string()))
    };
    drop(descritores);
    registrar_encerrado(pid, motivo);
    true
}

/// Anota no diário do núcleo por que um processo foi encerrado. O `mare`
/// só diz que o programa foi encerrado; o motivo fica no `diario`.
fn registrar_encerrado(pid: Pid, motivo: &str) {
    let nome = AGENDADOR
        .pegar()
        .processos
        .get(&pid)
        .map(|p| p.nome.clone())
        .unwrap_or_default();
    crate::console::registrar_fmt(format_args!(
        "processo {pid} ({nome}) encerrado: {motivo}\n"
    ));
}

/// Resumo de um processo para o `ps` e o `/info/processos`.
pub struct Resumo {
    pub pid: Pid,
    pub pai: Pid,
    pub nome: String,
    pub estado: Estado,
    pub uid: u32,
}

pub fn listar() -> Vec<Resumo> {
    let ag = AGENDADOR.pegar();
    // Os ociosos dos outros processadores ficam de fora: são o núcleo.
    ag.processos
        .values()
        .filter(|p| p.pid == 0 || !ag.do_nucleo(p.pid))
        .map(|p| Resumo {
            pid: p.pid,
            pai: p.pai,
            nome: p.nome.clone(),
            estado: p.estado,
            uid: p.credenciais.uid,
        })
        .collect()
}
