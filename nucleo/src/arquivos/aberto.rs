//! Arquivos abertos. Um descritor de processo aponta para um `Aberto`
//! compartilhado: processos filhos e `duplicar` dividem a mesma posição,
//! como no Unix.

use alloc::sync::Arc;
use alloc::vec::Vec;

use upaon_abi::{erro, modo};

use super::canal::{PontaEscrita, PontaLeitura, Tentativa};
use super::ramfs::Conteudo;
use crate::console;
use crate::hal::armazenamento::{Disco, ErroDisco, TAMANHO_SETOR};
use crate::proc::Evento;
use crate::trava::Trava;

pub type Descritor = Arc<Trava<Aberto>>;

pub enum Aberto {
    /// Teclado e serial para ler, serial e tela para escrever.
    Console,
    /// Lê sempre o fim e aceita qualquer escrita.
    Nulo,
    /// A saída de som (`/disp/som`, Etapa 12): amostras de 16 bits, dois
    /// canais, 48 kHz. Escrever com o anel cheio espera.
    Som,
    /// Arquivo da `ramfs`.
    Ram {
        conteudo: Conteudo,
        posicao: u64,
        modo: usize,
    },
    /// Arquivo do initrd.
    Estatico {
        dados: &'static [u8],
        posicao: u64,
    },
    /// Arquivo gerado na hora (`/info`).
    Gerado {
        dados: Vec<u8>,
        posicao: u64,
    },
    /// Arquivo num disco `ext2`.
    Disco {
        fs: Arc<super::ext2::Ext2>,
        inode: u32,
        posicao: u64,
        modo: usize,
    },
    /// Pasta (ler e escrever dão erro; serve para conferir que existe).
    Pasta,
    /// Conexão TCP: `ler` espera chegar algo; 0 é o outro lado fechou.
    Tcp(crate::rede::Conexao),
    /// Porta TCP em escuta (só serve para `aceitar`).
    Escuta(crate::rede::Escuta),
    Leitura(PontaLeitura),
    Escrita(PontaEscrita),
    /// Um disco ou uma partição inteira (`/disp/disco1`), para o
    /// instalador. Lê e escreve em setores inteiros.
    Bloco(Bloco),
}

/// Disco aberto em `/disp`. Ao fechar um disco inteiro em que se escreveu,
/// a tabela de partições é lida de novo.
pub struct Bloco {
    pub nome: alloc::string::String,
    pub disco: Arc<dyn Disco>,
    pub inteiro: bool,
    pub posicao: u64,
    pub modo: usize,
    pub escrito: bool,
}

impl Bloco {
    /// Confere posição e tamanho (setores inteiros, dentro do disco) e
    /// devolve o setor e quantos bytes cabem.
    fn medir(&self, bytes: usize) -> Result<(u64, usize), isize> {
        if !self.posicao.is_multiple_of(TAMANHO_SETOR as u64)
            || !bytes.is_multiple_of(TAMANHO_SETOR)
        {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        let setor = self.posicao / TAMANHO_SETOR as u64;
        let resto = self.disco.setores().saturating_sub(setor) as usize * TAMANHO_SETOR;
        Ok((setor, bytes.min(resto)))
    }

    fn ler(&mut self, espaco: &mut [u8]) -> Result<usize, isize> {
        let (setor, n) = self.medir(espaco.len())?;
        self.disco
            .ler(setor, &mut espaco[..n])
            .map_err(|_| erro::ARGUMENTO_INVALIDO)?;
        self.posicao += n as u64;
        Ok(n)
    }

    fn escrever(&mut self, bytes: &[u8]) -> Result<usize, isize> {
        if self.modo & modo::ESCREVER == 0 {
            return Err(erro::DESCRITOR_INVALIDO);
        }
        let (setor, n) = self.medir(bytes.len())?;
        if n == 0 && !bytes.is_empty() {
            return Err(erro::SEM_ESPACO);
        }
        self.disco
            .escrever(setor, &bytes[..n])
            .map_err(|e| match e {
                ErroDisco::SoLeitura => erro::SO_LEITURA,
                _ => erro::ARGUMENTO_INVALIDO,
            })?;
        self.escrito = true;
        self.posicao += n as u64;
        Ok(n)
    }
}

impl Drop for Bloco {
    fn drop(&mut self) {
        if self.escrito {
            let _ = self.disco.descarregar();
            if self.inteiro {
                crate::hal::armazenamento::reler_particoes(&self.nome);
            }
        }
    }
}

fn da_rede(tentativa: crate::rede::Tentativa<usize>) -> Tentativa {
    match tentativa {
        crate::rede::Tentativa::Feito(n) => Tentativa::Feito(n),
        crate::rede::Tentativa::Esperar => Tentativa::Esperar(Evento::Rede),
        crate::rede::Tentativa::Erro(e) => Tentativa::Erro(e),
    }
}

fn ler_de(dados: &[u8], posicao: &mut u64, espaco: &mut [u8]) -> usize {
    let inicio = (*posicao as usize).min(dados.len());
    let n = espaco.len().min(dados.len() - inicio);
    espaco[..n].copy_from_slice(&dados[inicio..inicio + n]);
    *posicao += n as u64;
    n
}

impl Aberto {
    /// Tenta ler sem esperar.
    pub fn tentar_ler(&mut self, espaco: &mut [u8]) -> Tentativa {
        match self {
            Aberto::Console => match console::tentar_ler_linha(espaco) {
                Some(n) => Tentativa::Feito(n),
                None => Tentativa::Esperar(Evento::Entrada),
            },
            Aberto::Nulo => Tentativa::Feito(0),
            Aberto::Som => Tentativa::Erro(erro::DESCRITOR_INVALIDO),
            Aberto::Ram {
                conteudo,
                posicao,
                modo,
            } => {
                if *modo & modo::LER == 0 {
                    return Tentativa::Erro(erro::DESCRITOR_INVALIDO);
                }
                Tentativa::Feito(ler_de(&conteudo.pegar(), posicao, espaco))
            }
            Aberto::Estatico { dados, posicao } => Tentativa::Feito(ler_de(dados, posicao, espaco)),
            Aberto::Gerado { dados, posicao } => Tentativa::Feito(ler_de(dados, posicao, espaco)),
            Aberto::Disco {
                fs,
                inode,
                posicao,
                modo,
            } => {
                if *modo & modo::LER == 0 {
                    return Tentativa::Erro(erro::DESCRITOR_INVALIDO);
                }
                match fs.ler(*inode, *posicao, espaco) {
                    Ok(n) => {
                        *posicao += n as u64;
                        Tentativa::Feito(n)
                    }
                    Err(e) => Tentativa::Erro(e),
                }
            }
            Aberto::Pasta => Tentativa::Erro(erro::E_PASTA),
            Aberto::Tcp(conexao) => da_rede(conexao.ler(espaco)),
            Aberto::Escuta(_) => Tentativa::Erro(erro::DESCRITOR_INVALIDO),
            Aberto::Leitura(ponta) => ponta.tentar_ler(espaco),
            Aberto::Escrita(_) => Tentativa::Erro(erro::DESCRITOR_INVALIDO),
            Aberto::Bloco(b) => match b.ler(espaco) {
                Ok(n) => Tentativa::Feito(n),
                Err(e) => Tentativa::Erro(e),
            },
        }
    }

    /// Se ler e escrever nunca esperam (arquivos e discos, não console,
    /// rede ou canal): a chamada pode passar pedaços grandes de uma vez.
    pub fn nunca_espera(&self) -> bool {
        matches!(
            self,
            Aberto::Ram { .. }
                | Aberto::Estatico { .. }
                | Aberto::Gerado { .. }
                | Aberto::Disco { .. }
                | Aberto::Bloco(_)
        )
    }

    /// Tenta escrever sem esperar.
    pub fn tentar_escrever(&mut self, bytes: &[u8]) -> Tentativa {
        match self {
            Aberto::Console => {
                console::escrever_usuario(bytes);
                Tentativa::Feito(bytes.len())
            }
            Aberto::Nulo => Tentativa::Feito(bytes.len()),
            Aberto::Som => match crate::drivers::hda::escrever(bytes) {
                Ok(Some(n)) => Tentativa::Feito(n),
                Ok(None) => Tentativa::Esperar(Evento::Som),
                Err(e) => Tentativa::Erro(e),
            },
            Aberto::Ram {
                conteudo,
                posicao,
                modo,
            } => {
                if *modo & (modo::ESCREVER | modo::ACRESCENTAR) == 0 {
                    return Tentativa::Erro(erro::DESCRITOR_INVALIDO);
                }
                let mut dados = conteudo.pegar();
                if *modo & modo::ACRESCENTAR != 0 {
                    *posicao = dados.len() as u64;
                }
                let inicio = *posicao as usize;
                let fim = inicio + bytes.len();
                if fim > dados.len() {
                    dados.resize(fim, 0);
                }
                dados[inicio..fim].copy_from_slice(bytes);
                *posicao = fim as u64;
                Tentativa::Feito(bytes.len())
            }
            Aberto::Estatico { .. } | Aberto::Gerado { .. } => Tentativa::Erro(erro::SO_LEITURA),
            Aberto::Disco {
                fs,
                inode,
                posicao,
                modo,
            } => {
                if *modo & (modo::ESCREVER | modo::ACRESCENTAR) == 0 {
                    return Tentativa::Erro(erro::DESCRITOR_INVALIDO);
                }
                if *modo & modo::ACRESCENTAR != 0 {
                    match fs.tamanho(*inode) {
                        Ok(t) => *posicao = t,
                        Err(e) => return Tentativa::Erro(e),
                    }
                }
                match fs.escrever(*inode, *posicao, bytes) {
                    Ok(n) => {
                        *posicao += n as u64;
                        if n == 0 && !bytes.is_empty() {
                            return Tentativa::Erro(erro::SEM_ESPACO);
                        }
                        Tentativa::Feito(n)
                    }
                    Err(e) => Tentativa::Erro(e),
                }
            }
            Aberto::Pasta => Tentativa::Erro(erro::E_PASTA),
            Aberto::Tcp(conexao) => da_rede(conexao.escrever(bytes)),
            Aberto::Escuta(_) => Tentativa::Erro(erro::DESCRITOR_INVALIDO),
            Aberto::Escrita(ponta) => ponta.tentar_escrever(bytes),
            Aberto::Leitura(_) => Tentativa::Erro(erro::DESCRITOR_INVALIDO),
            Aberto::Bloco(b) => match b.escrever(bytes) {
                Ok(n) => Tentativa::Feito(n),
                Err(e) => Tentativa::Erro(e),
            },
        }
    }

    /// Muda a posição. `de_onde`: 0 = início, 1 = atual, 2 = fim.
    pub fn posicionar(&mut self, deslocamento: i64, de_onde: u64) -> Result<u64, isize> {
        let (posicao, tamanho) = match self {
            Aberto::Ram {
                conteudo, posicao, ..
            } => (posicao, conteudo.pegar().len() as u64),
            Aberto::Estatico { dados, posicao } => (posicao, dados.len() as u64),
            Aberto::Gerado { dados, posicao } => (posicao, dados.len() as u64),
            Aberto::Disco {
                fs, inode, posicao, ..
            } => (posicao, fs.tamanho(*inode)?),
            Aberto::Bloco(b) => (&mut b.posicao, b.disco.setores() * TAMANHO_SETOR as u64),
            _ => return Err(erro::DESCRITOR_INVALIDO),
        };
        let base = match de_onde {
            0 => 0,
            1 => *posicao as i64,
            2 => tamanho as i64,
            _ => return Err(erro::ARGUMENTO_INVALIDO),
        };
        let nova = base
            .checked_add(deslocamento)
            .ok_or(erro::ARGUMENTO_INVALIDO)?;
        if nova < 0 {
            return Err(erro::ARGUMENTO_INVALIDO);
        }
        *posicao = nova as u64;
        Ok(nova as u64)
    }
}

/// Lê do descritor `numero` do processo atual, esperando se for console
/// ou canal vazio. `espaco` é memória do núcleo.
///
/// Enquanto espera, não fica com nada do heap na pilha do núcleo: se o
/// processo for encerrado esperando, a pilha some sem rodar destrutores, e
/// um descritor guardado ali nunca seria fechado (um canal nunca veria o
/// fim).
pub fn ler(numero: usize, espaco: &mut [u8]) -> Result<usize, isize> {
    loop {
        let descritor = crate::proc::descritor(numero).ok_or(erro::DESCRITOR_INVALIDO)?;
        let tentativa = descritor.pegar().tentar_ler(espaco);
        drop(descritor);
        match tentativa {
            Tentativa::Feito(n) => return Ok(n),
            Tentativa::Erro(e) => return Err(e),
            Tentativa::Esperar(evento) => crate::proc::bloquear(evento),
        }
    }
}

/// Escreve no descritor `numero` do processo atual, esperando se for um
/// canal cheio. Devolve quantos bytes escreveu (pode ser menos que tudo,
/// num canal). Mesmo cuidado de `ler` ao esperar.
pub fn escrever(numero: usize, bytes: &[u8]) -> Result<usize, isize> {
    loop {
        let descritor = crate::proc::descritor(numero).ok_or(erro::DESCRITOR_INVALIDO)?;
        let tentativa = descritor.pegar().tentar_escrever(bytes);
        drop(descritor);
        match tentativa {
            Tentativa::Feito(n) => return Ok(n),
            Tentativa::Erro(e) => return Err(e),
            Tentativa::Esperar(evento) => crate::proc::bloquear(evento),
        }
    }
}
