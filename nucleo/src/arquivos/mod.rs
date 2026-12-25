//! Sistema de arquivos virtual (VFS).
//!
//! Junta vários sistemas de arquivos numa árvore só, cada um montado numa
//! pasta:
//!
//! | Pasta                | Sistema  | O que tem                                   |
//! |----------------------|----------|---------------------------------------------|
//! | `/`                  | `ramfs`  | Tudo o que é criado ou mudado, na memória   |
//! | `/sistema/atual/bin` | `tarfs`  | Os programas do initrd, só para leitura      |
//! | `/info`              | `infofs` | Informações vivas do núcleo e dos processos |
//! | `/disp`              | `disp`   | `console` e `nulo`                          |
//!
//! Discos com `ext2` são montados depois, em qualquer pasta, com
//! `montar` (o `farol` monta o disco de dados em `/usuarios` no boot).
//!
//! Os erros são os códigos de `upaon_abi::erro`, que vão direto para os
//! programas.
//!
//! Desde a Etapa 7, cada arquivo e pasta tem dono, grupo e permissões, como
//! no Unix, e a VFS confere tudo com o usuário efetivo do processo atual
//! (`proc::credenciais`): ler e escrever um arquivo, criar e apagar numa
//! pasta (escrever e executar na pasta), listar uma pasta (ler) e passar
//! por cada pasta do caminho (executar). A raiz pode tudo, menos executar
//! um arquivo sem nenhum bit de execução. O núcleo (processo 0) é raiz.

pub mod aberto;
pub mod caminho;
pub mod canal;
pub mod ext2;
mod infofs;
mod ramfs;
mod tarfs;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use upaon_abi::{erro, modo, tipo};

pub use aberto::{Aberto, Descritor};

use crate::proc::initrd;
use crate::trava::Trava;

/// Pasta dos programas do sistema.
pub const PASTA_PROGRAMAS: &str = "/sistema/atual/bin";
/// Prefixo, dentro do initrd, dos programas.
const PREFIXO_PROGRAMAS: &str = "bin/";
/// Prefixo, dentro do initrd, dos arquivos copiados para a raiz.
const PREFIXO_RAIZ: &str = "raiz/";

/// Pastas que existem desde o início (ver `docs/02-pastas.md`), com as
/// permissões. Todas são da raiz; em `/temp` qualquer um escreve.
const PASTAS_INICIAIS: &[(&str, u32)] = &[
    ("/config", 0o755),
    ("/estado", 0o755),
    ("/estado/diario", 0o755),
    ("/temp", 0o777),
    ("/usuarios", 0o755),
    ("/raiz", 0o700),
    ("/sistema", 0o755),
    ("/sistema/atual", 0o755),
    ("/sistema/atual/bin", 0o755),
    ("/info", 0o555),
    ("/disp", 0o755),
];

fn e_pasta_inicial(absoluto: &str) -> bool {
    PASTAS_INICIAIS.iter().any(|(p, _)| *p == absoluto)
}

/// Tipo, tamanho, permissões, dono e grupo de um caminho.
#[derive(Clone, Copy, Debug)]
pub struct Meta {
    pub tipo: u8,
    pub tamanho: u64,
    pub modo: u32,
    pub dono: u32,
    pub grupo: u32,
}

/// O que se quer fazer com um arquivo ou pasta.
pub const LER: u32 = 4;
pub const ESCREVER: u32 = 2;
pub const EXECUTAR: u32 = 1;

/// Diz se `c` pode fazer `acesso` (junção de `LER`, `ESCREVER`,
/// `EXECUTAR`) em algo com `meta`.
pub fn permite(c: &crate::proc::Credenciais, meta: &Meta, acesso: u32) -> bool {
    if c.raiz() {
        // A raiz só não executa um arquivo que ninguém pode executar.
        return acesso & EXECUTAR == 0 || meta.tipo == tipo::PASTA || meta.modo & 0o111 != 0;
    }
    let bits = if c.efetivo == meta.dono {
        meta.modo >> 6
    } else if c.no_grupo(meta.grupo) {
        meta.modo >> 3
    } else {
        meta.modo
    } & 7;
    bits & acesso == acesso
}

/// A pasta que contém `absoluto` (`/` para `/a`).
fn pai(absoluto: &str) -> &str {
    match absoluto.trim_end_matches('/').rfind('/') {
        Some(0) | None => "/",
        Some(i) => &absoluto[..i],
    }
}

/// Confere a permissão de passar (executar) por cada pasta antes de
/// `absoluto`.
fn conferir_caminho(absoluto: &str) -> Result<(), isize> {
    let c = crate::proc::credenciais();
    if c.raiz() {
        return Ok(());
    }
    let mut fim = 0;
    loop {
        let ate = if fim == 0 { "/" } else { &absoluto[..fim] };
        let meta = metadados(ate)?;
        if meta.tipo != tipo::PASTA {
            return Err(erro::NAO_E_PASTA);
        }
        if !permite(&c, &meta, EXECUTAR) {
            return Err(erro::SEM_PERMISSAO);
        }
        match absoluto[fim + 1..].find('/') {
            Some(i) => fim = fim + 1 + i,
            None => return Ok(()),
        }
    }
}

/// Confere o caminho e o `acesso` no próprio `absoluto`, e devolve os dados
/// dele.
pub fn conferir(absoluto: &str, acesso: u32) -> Result<Meta, isize> {
    conferir_caminho(absoluto)?;
    let meta = metadados(absoluto)?;
    if !permite(&crate::proc::credenciais(), &meta, acesso) {
        return Err(erro::SEM_PERMISSAO);
    }
    Ok(meta)
}

/// Confere que dá para criar ou apagar algo dentro da pasta de
/// `absoluto` (escrever e executar nela).
fn conferir_pai(absoluto: &str) -> Result<(), isize> {
    conferir(pai(absoluto), ESCREVER | EXECUTAR).map(|_| ())
}

/// Passa para o processo atual o que ele acabou de criar.
fn dar_ao_processo(absoluto: &str, modo: u32) {
    let c = crate::proc::credenciais();
    if c.efetivo != 0 || c.gid != 0 {
        let _ = mudar(absoluto, modo, c.efetivo, c.gid);
    }
}

/// Os dados de um caminho, sem conferir permissões.
pub fn metadados(absoluto: &str) -> Result<Meta, isize> {
    let (montagem, relativo) = resolver(absoluto);
    let (tipo, tamanho, (modo, dono, grupo)) = match montagem {
        Montagem::Ram => {
            let (t, n, d) = ramfs::metadados(relativo)?;
            (t, n, (d.modo, d.dono, d.grupo))
        }
        Montagem::Tar => tarfs::metadados(PREFIXO_PROGRAMAS, relativo)?,
        Montagem::Info => {
            let (t, n) = infofs::info(relativo)?;
            (t, n, (if t == tipo::PASTA { 0o555 } else { 0o444 }, 0, 0))
        }
        Montagem::Disp => {
            let (t, n) = infofs::info_disp(relativo)?;
            (t, n, (if t == tipo::PASTA { 0o755 } else { 0o666 }, 0, 0))
        }
        Montagem::Disco(fs) => {
            let (t, n, _) = fs.info(relativo)?;
            (t, n, fs.dono(relativo)?)
        }
    };
    Ok(Meta {
        tipo,
        tamanho,
        modo,
        dono,
        grupo,
    })
}

/// Muda permissões, dono e grupo, sem conferir quem pede.
fn mudar(absoluto: &str, modo: u32, dono: u32, grupo: u32) -> Result<(), isize> {
    match resolver(absoluto) {
        (Montagem::Ram, relativo) => ramfs::mudar_dono(
            relativo,
            ramfs::Dono {
                modo: modo & 0o7777,
                dono,
                grupo,
            },
        ),
        (Montagem::Disco(fs), relativo) => fs.mudar_dono(relativo, modo, dono, grupo),
        _ => Err(erro::SO_LEITURA),
    }
}

/// `mudar_permissoes` (chmod): só o dono ou a raiz.
pub fn mudar_permissoes(absoluto: &str, modo: u32) -> Result<(), isize> {
    conferir_caminho(absoluto)?;
    let meta = metadados(absoluto)?;
    let c = crate::proc::credenciais();
    if !c.raiz() && c.efetivo != meta.dono {
        return Err(erro::SEM_PERMISSAO);
    }
    if modo & !upaon_abi::permissao::TODAS != 0 {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    mudar(absoluto, modo, meta.dono, meta.grupo)
}

/// `mudar_dono` (chown): só a raiz. `u32::MAX` deixa como está. Mudar o
/// dono tira a marca `COMO_DONO`, como no Unix.
pub fn mudar_dono(absoluto: &str, dono: u32, grupo: u32) -> Result<(), isize> {
    if !crate::proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    let meta = metadados(absoluto)?;
    let dono = if dono == u32::MAX { meta.dono } else { dono };
    let grupo = if grupo == u32::MAX { meta.grupo } else { grupo };
    let modo = if dono != meta.dono {
        meta.modo & !upaon_abi::permissao::COMO_DONO
    } else {
        meta.modo
    };
    mudar(absoluto, modo, dono, grupo)
}

#[derive(Clone)]
enum Montagem {
    Ram,
    Tar,
    Info,
    Disp,
    Disco(Arc<ext2::Ext2>),
}

/// Um disco montado.
struct Montado {
    pasta: String,
    disco: String,
    fs: Arc<ext2::Ext2>,
}

static MONTADOS: Trava<Vec<Montado>> = Trava::new(Vec::new());

const MONTAGENS: &[(&str, Montagem)] = &[
    (PASTA_PROGRAMAS, Montagem::Tar),
    ("/info", Montagem::Info),
    ("/disp", Montagem::Disp),
];

/// O resto do caminho, se `absoluto` está dentro de `ponto`.
fn dentro<'a>(absoluto: &'a str, ponto: &str) -> Option<&'a str> {
    let resto = absoluto.strip_prefix(ponto)?;
    (resto.is_empty() || resto.starts_with('/')).then_some(resto)
}

/// Qual sistema cuida do caminho absoluto, e o caminho dentro dele.
fn resolver(absoluto: &str) -> (Montagem, &str) {
    // Os discos montados primeiro, do ponto mais longo para o mais curto.
    let mut melhor: Option<(usize, Arc<ext2::Ext2>)> = None;
    for m in MONTADOS.pegar().iter() {
        if dentro(absoluto, &m.pasta).is_some()
            && melhor.as_ref().is_none_or(|(n, _)| m.pasta.len() > *n)
        {
            melhor = Some((m.pasta.len(), m.fs.clone()));
        }
    }
    if let Some((n, fs)) = melhor {
        return (Montagem::Disco(fs), &absoluto[n..]);
    }
    for (ponto, montagem) in MONTAGENS {
        if let Some(resto) = dentro(absoluto, ponto) {
            return (montagem.clone(), resto);
        }
    }
    (Montagem::Ram, absoluto)
}

fn e_ponto_de_montagem(absoluto: &str) -> bool {
    MONTADOS.pegar().iter().any(|m| m.pasta == absoluto)
}

/// Monta o `ext2` de um disco na `pasta` (absoluta, já existente).
/// `origem` é o nome do disco (`disco1`) ou `rotulo=<nome do volume>`.
pub fn montar(origem: &str, pasta: &str) -> Result<(), isize> {
    use crate::hal::armazenamento;
    let (nome, disco) = match origem.strip_prefix("rotulo=") {
        Some(rotulo) => armazenamento::listar()
            .into_iter()
            .find(|(_, d)| ext2::rotulo(d.as_ref()).as_deref() == Some(rotulo))
            .ok_or(erro::NAO_ENCONTRADO)?,
        None => (
            String::from(origem),
            armazenamento::achar(origem).ok_or(erro::NAO_ENCONTRADO)?,
        ),
    };
    if !crate::proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    if !matches!(info(pasta), Ok((tipo::PASTA, _))) {
        return Err(erro::NAO_E_PASTA);
    }
    {
        let montados = MONTADOS.pegar();
        if montados.iter().any(|m| m.pasta == pasta) {
            return Err(erro::JA_EXISTE);
        }
        if montados.iter().any(|m| m.disco == nome) {
            return Err(erro::JA_EXISTE);
        }
    }
    let fs = ext2::Ext2::montar(disco).map_err(|e| {
        crate::logln!("Não montei {nome} em {pasta}: {e}.");
        erro::NAO_SUPORTADO
    })?;
    crate::console::registrar_fmt(format_args!(
        "{nome} ({}) montado em {pasta}{}\n",
        fs.rotulo,
        if fs.so_leitura { ", só leitura" } else { "" }
    ));
    MONTADOS.pegar().push(Montado {
        pasta: String::from(pasta),
        disco: nome,
        fs,
    });
    Ok(())
}

/// Desmonta o disco montado em `pasta`.
pub fn desmontar(pasta: &str) -> Result<(), isize> {
    if !crate::proc::credenciais().raiz() {
        return Err(erro::SEM_PERMISSAO);
    }
    let fs = {
        let mut montados = MONTADOS.pegar();
        let i = montados
            .iter()
            .position(|m| m.pasta == pasta)
            .ok_or(erro::NAO_ENCONTRADO)?;
        montados.remove(i).fs
    };
    fs.descarregar();
    Ok(())
}

/// Um disco montado, para o `/info/montagens`.
pub struct InfoMontagem {
    pub disco: String,
    pub pasta: String,
    pub rotulo: String,
    pub so_leitura: bool,
    /// Tamanho e espaço livre, em KiB.
    pub total: u64,
    pub livre: u64,
}

pub fn montagens() -> Vec<InfoMontagem> {
    let montados: Vec<(String, String, Arc<ext2::Ext2>)> = MONTADOS
        .pegar()
        .iter()
        .map(|m| (m.disco.clone(), m.pasta.clone(), m.fs.clone()))
        .collect();
    montados
        .into_iter()
        .map(|(disco, pasta, fs)| {
            let (blocos, livres, bloco) = fs.espaco();
            InfoMontagem {
                disco,
                pasta,
                rotulo: fs.rotulo.clone(),
                so_leitura: fs.so_leitura,
                total: blocos * bloco as u64 / 1024,
                livre: livres * bloco as u64 / 1024,
            }
        })
        .collect()
}

/// Pede a todos os discos para gravar o que têm em cache (antes de
/// desligar ou reiniciar).
pub fn descarregar_tudo() {
    crate::hal::armazenamento::descarregar_todos();
}

/// Monta a árvore inicial: as pastas do sistema e os arquivos que o initrd
/// traz em `raiz/` (por exemplo, a configuração do `farol`).
pub fn iniciar() {
    for (pasta, modo) in PASTAS_INICIAIS {
        ramfs::criar_pasta(pasta).expect("pasta inicial");
        ramfs::mudar_dono(
            pasta,
            ramfs::Dono {
                modo: *modo,
                dono: 0,
                grupo: 0,
            },
        )
        .expect("pasta inicial");
    }
    for arquivo in initrd::arquivos() {
        if let Some(caminho) = arquivo.caminho.strip_prefix(PREFIXO_RAIZ)
            && arquivo.ligado_a.is_none()
            && !caminho.is_empty()
        {
            // O arquivo leva as permissões do `tar` (`/config/senhas` só a
            // raiz lê).
            let gravado = ramfs::gravar(caminho, arquivo.dados).and_then(|_| {
                let caminho = alloc::format!("/{caminho}");
                ramfs::mudar_dono(
                    &caminho,
                    ramfs::Dono {
                        modo: arquivo.modo,
                        dono: arquivo.dono,
                        grupo: arquivo.grupo,
                    },
                )
            });
            if let Err(e) = gravado {
                crate::logln!("Aviso: não copiei {caminho} do initrd (erro {e}).");
            }
        }
    }
}

/// Tipo e tamanho de um caminho absoluto. Precisa poder passar pelas
/// pastas do caminho.
pub fn info(absoluto: &str) -> Result<(u8, u64), isize> {
    conferir_caminho(absoluto)?;
    let (montagem, relativo) = resolver(absoluto);
    match montagem {
        Montagem::Ram => ramfs::info(relativo),
        Montagem::Tar => tarfs::info(PREFIXO_PROGRAMAS, relativo),
        Montagem::Info => infofs::info(relativo),
        Montagem::Disp => infofs::info_disp(relativo),
        Montagem::Disco(fs) => fs.info(relativo).map(|(t, n, _)| (t, n)),
    }
}

/// Entradas de uma pasta, em ordem alfabética. Precisa poder ler a pasta.
pub fn listar(absoluto: &str) -> Result<Vec<(u8, String)>, isize> {
    conferir(absoluto, LER)?;
    let (montagem, relativo) = resolver(absoluto);
    match montagem {
        Montagem::Ram => ramfs::listar(relativo),
        Montagem::Tar => tarfs::listar(PREFIXO_PROGRAMAS, relativo),
        Montagem::Info => infofs::listar(relativo),
        Montagem::Disp => infofs::listar_disp(relativo),
        Montagem::Disco(fs) => fs.listar(relativo),
    }
}

/// Abre um caminho absoluto com os bits de `upaon_abi::modo`.
pub fn abrir(absoluto: &str, modo: usize) -> Result<Descritor, isize> {
    let escrever = modo & (modo::ESCREVER | modo::ACRESCENTAR) != 0;
    conferir_caminho(absoluto)?;
    let mut criado = false;
    match metadados(absoluto) {
        Ok(meta) if meta.tipo == tipo::PASTA => {}
        Ok(meta) => {
            let mut acesso = 0;
            if modo & modo::LER != 0 {
                acesso |= LER;
            }
            if escrever || modo & modo::TRUNCAR != 0 {
                acesso |= ESCREVER;
            }
            if !permite(&crate::proc::credenciais(), &meta, acesso) {
                return Err(erro::SEM_PERMISSAO);
            }
        }
        Err(erro::NAO_ENCONTRADO) if escrever && modo & modo::CRIAR != 0 => {
            conferir_pai(absoluto)?;
            criado = true;
        }
        Err(e) => return Err(e),
    }
    let descritor = abrir_sem_conferir(absoluto, modo)?;
    if criado {
        dar_ao_processo(absoluto, 0o644);
    }
    Ok(descritor)
}

fn abrir_sem_conferir(absoluto: &str, modo: usize) -> Result<Descritor, isize> {
    let escrever = modo & (modo::ESCREVER | modo::ACRESCENTAR) != 0;
    let (montagem, relativo) = resolver(absoluto);
    let aberto = match montagem {
        Montagem::Ram => {
            if ramfs::info(relativo).is_ok_and(|(t, _)| t == tipo::PASTA) {
                if escrever {
                    return Err(erro::E_PASTA);
                }
                Aberto::Pasta
            } else {
                let conteudo = ramfs::abrir(
                    relativo,
                    escrever && modo & modo::CRIAR != 0,
                    escrever && modo & modo::TRUNCAR != 0,
                )?;
                Aberto::Ram {
                    conteudo,
                    posicao: 0,
                    modo,
                }
            }
        }
        Montagem::Tar | Montagem::Info if escrever => return Err(erro::SO_LEITURA),
        Montagem::Tar => match tarfs::abrir(PREFIXO_PROGRAMAS, relativo) {
            Ok(dados) => Aberto::Estatico { dados, posicao: 0 },
            Err(erro::E_PASTA) => Aberto::Pasta,
            Err(e) => return Err(e),
        },
        Montagem::Info => match infofs::abrir(relativo) {
            Ok(dados) => Aberto::Gerado { dados, posicao: 0 },
            Err(erro::E_PASTA) => Aberto::Pasta,
            Err(e) => return Err(e),
        },
        Montagem::Disp => match relativo.trim_matches('/') {
            "console" => Aberto::Console,
            "nulo" => Aberto::Nulo,
            "" => Aberto::Pasta,
            _ => return Err(erro::NAO_ENCONTRADO),
        },
        Montagem::Disco(fs) => match fs.info(relativo) {
            Ok((tipo::PASTA, _, _)) if escrever => return Err(erro::E_PASTA),
            Ok((tipo::PASTA, _, _)) => Aberto::Pasta,
            _ => {
                let inode = fs.abrir(
                    relativo,
                    escrever && modo & modo::CRIAR != 0,
                    escrever && modo & modo::TRUNCAR != 0,
                )?;
                Aberto::Disco {
                    fs,
                    inode,
                    posicao: 0,
                    modo,
                }
            }
        },
    };
    Ok(Arc::new(Trava::new(aberto)))
}

pub fn criar_pasta(absoluto: &str) -> Result<(), isize> {
    if metadados(absoluto).is_ok() {
        return Err(erro::JA_EXISTE);
    }
    conferir_pai(absoluto)?;
    match resolver(absoluto) {
        (Montagem::Ram, relativo) => ramfs::criar_pasta(relativo),
        (Montagem::Disco(fs), relativo) => fs.criar_pasta(relativo),
        _ => Err(erro::SO_LEITURA),
    }?;
    dar_ao_processo(absoluto, 0o755);
    Ok(())
}

pub fn remover(absoluto: &str) -> Result<(), isize> {
    if e_pasta_inicial(absoluto) || e_ponto_de_montagem(absoluto) {
        // As pastas do sistema e os pontos de montagem ficam.
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    conferir_pai(absoluto)?;
    match resolver(absoluto) {
        (Montagem::Ram, relativo) => ramfs::remover(relativo),
        (Montagem::Disco(fs), relativo) => fs.remover(relativo),
        _ => Err(erro::SO_LEITURA),
    }
}

pub fn renomear(de: &str, para: &str) -> Result<(), isize> {
    if e_pasta_inicial(de) || e_ponto_de_montagem(de) {
        return Err(erro::ARGUMENTO_INVALIDO);
    }
    conferir_pai(de)?;
    conferir_pai(para)?;
    match (resolver(de), resolver(para)) {
        ((Montagem::Ram, de), (Montagem::Ram, para)) => ramfs::renomear(de, para),
        ((Montagem::Disco(a), de), (Montagem::Disco(b), para)) if Arc::ptr_eq(&a, &b) => {
            a.renomear(de, para)
        }
        // Entre sistemas diferentes, quem copia é o programa (o `move`).
        ((Montagem::Ram | Montagem::Disco(_), _), (Montagem::Ram | Montagem::Disco(_), _)) => {
            Err(erro::NAO_SUPORTADO)
        }
        _ => Err(erro::SO_LEITURA),
    }
}

/// O conteúdo inteiro de um programa, para rodar. Do initrd, sem copiar.
pub enum Programa {
    Estatico(&'static [u8]),
    Copia(Vec<u8>),
}

impl Programa {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Programa::Estatico(dados) => dados,
            Programa::Copia(dados) => dados,
        }
    }
}

/// Lê um programa para rodar, conferindo a permissão de executar.
/// Devolve também os dados do arquivo (para a marca `COMO_DONO`).
pub fn ler_programa(absoluto: &str) -> Result<(Programa, Meta), isize> {
    let meta = conferir(absoluto, EXECUTAR)?;
    if meta.tipo == tipo::PASTA {
        return Err(erro::NAO_EXECUTAVEL);
    }
    ler_programa_sem_conferir(absoluto).map(|p| (p, meta))
}

fn ler_programa_sem_conferir(absoluto: &str) -> Result<Programa, isize> {
    match resolver(absoluto) {
        (Montagem::Tar, relativo) => tarfs::abrir(PREFIXO_PROGRAMAS, relativo)
            .map(Programa::Estatico)
            .map_err(|e| {
                if e == erro::E_PASTA {
                    erro::NAO_EXECUTAVEL
                } else {
                    e
                }
            }),
        (Montagem::Ram, relativo) => {
            let conteudo = ramfs::abrir(relativo, false, false)?;
            let copia = conteudo.pegar().clone();
            Ok(Programa::Copia(copia))
        }
        (Montagem::Disco(fs), relativo) => {
            let inode = fs.abrir(relativo, false, false)?;
            let mut copia = alloc::vec![0u8; fs.tamanho(inode)? as usize];
            let n = fs.ler(inode, 0, &mut copia)?;
            copia.truncate(n);
            Ok(Programa::Copia(copia))
        }
        _ => Err(erro::NAO_EXECUTAVEL),
    }
}
