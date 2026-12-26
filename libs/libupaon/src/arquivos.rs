//! Arquivos, pastas e canais.

use alloc::string::String;
use alloc::vec::Vec;

use upaon_abi::{InfoArquivo, chamada, modo, tipo};

use crate::{Erro, bruto, resultado};

/// Um descritor aberto. Fecha sozinho quando sai de cena.
pub struct Arquivo {
    descritor: usize,
}

impl Arquivo {
    /// Abre `caminho` com os bits de `abi::modo`.
    pub fn abrir(caminho: &str, modo: usize) -> Result<Self, Erro> {
        // SEGURANÇA: o núcleo só lê o caminho.
        let descritor = resultado(unsafe {
            bruto::chamada3(
                chamada::ABRIR,
                caminho.as_ptr() as usize,
                caminho.len(),
                modo,
            )
        })?;
        Ok(Self { descritor })
    }

    /// Abre para ler.
    pub fn ler_de(caminho: &str) -> Result<Self, Erro> {
        Self::abrir(caminho, modo::LER)
    }

    /// Cria (ou apaga o conteúdo) e abre para escrever.
    pub fn criar(caminho: &str) -> Result<Self, Erro> {
        Self::abrir(caminho, modo::ESCREVER | modo::CRIAR | modo::TRUNCAR)
    }

    /// Usa um descritor que já existe (sem fechar no fim).
    pub fn do_descritor(descritor: usize) -> core::mem::ManuallyDrop<Self> {
        core::mem::ManuallyDrop::new(Self { descritor })
    }

    pub fn descritor(&self) -> usize {
        self.descritor
    }

    /// Entrega o descritor sem fechar.
    pub fn soltar(self) -> usize {
        let descritor = self.descritor;
        core::mem::forget(self);
        descritor
    }

    pub fn ler(&self, espaco: &mut [u8]) -> Result<usize, Erro> {
        crate::ler(self.descritor, espaco)
    }

    pub fn escrever(&self, bytes: &[u8]) -> Result<(), Erro> {
        crate::escrever_tudo(self.descritor, bytes)
    }

    /// Muda a posição: `de_onde` 0 = do início, 1 = da posição atual,
    /// 2 = do fim. Devolve a posição nova.
    pub fn posicionar(&self, deslocamento: i64, de_onde: usize) -> Result<u64, Erro> {
        // SEGURANÇA: a chamada não mexe na memória do programa.
        resultado(unsafe {
            bruto::chamada3(
                chamada::POSICIONAR,
                self.descritor,
                deslocamento as usize,
                de_onde,
            )
        })
        .map(|p| p as u64)
    }

    /// Lê tudo até o fim.
    pub fn ler_tudo(&self) -> Result<Vec<u8>, Erro> {
        let mut tudo = Vec::new();
        let mut espaco = [0u8; 1024];
        loop {
            let n = self.ler(&mut espaco)?;
            if n == 0 {
                return Ok(tudo);
            }
            tudo.extend_from_slice(&espaco[..n]);
        }
    }
}

impl Drop for Arquivo {
    fn drop(&mut self) {
        fechar(self.descritor);
    }
}

/// Fecha um descritor.
pub fn fechar(descritor: usize) {
    // SEGURANÇA: chamada sem ponteiros.
    unsafe { bruto::chamada1(chamada::FECHAR, descritor) };
}

/// Faz o descritor `para` apontar para o mesmo que `de`.
pub fn duplicar(de: usize, para: usize) -> Result<usize, Erro> {
    // SEGURANÇA: chamada sem ponteiros.
    resultado(unsafe { bruto::chamada2(chamada::DUPLICAR, de, para) })
}

/// Lê um arquivo inteiro.
pub fn ler_arquivo(caminho: &str) -> Result<Vec<u8>, Erro> {
    Arquivo::ler_de(caminho)?.ler_tudo()
}

/// Tipo, tamanho, permissões, dono e grupo de um caminho.
pub fn info(caminho: &str) -> Result<InfoArquivo, Erro> {
    let mut info = InfoArquivo::default();
    // SEGURANÇA: o núcleo lê o caminho e escreve só em `info`.
    resultado(unsafe {
        bruto::chamada3(
            chamada::INFO_ARQUIVO,
            caminho.as_ptr() as usize,
            caminho.len(),
            &mut info as *mut InfoArquivo as usize,
        )
    })?;
    Ok(info)
}

/// Uma entrada de pasta.
pub struct Entrada {
    pub nome: String,
    /// Um dos valores de `abi::tipo`.
    pub tipo: u8,
}

impl Entrada {
    pub fn e_pasta(&self) -> bool {
        self.tipo == tipo::PASTA
    }
}

/// As entradas de uma pasta, em ordem alfabética.
pub fn listar(caminho: &str) -> Result<Vec<Entrada>, Erro> {
    let mut espaco = alloc::vec![0u8; 1024];
    let n = loop {
        // SEGURANÇA: o núcleo lê o caminho e escreve até `espaco.len()`
        // bytes em `espaco`.
        let resposta = unsafe {
            bruto::chamada4(
                chamada::LISTAR_PASTA,
                caminho.as_ptr() as usize,
                caminho.len(),
                espaco.as_mut_ptr() as usize,
                espaco.len(),
            )
        };
        match resultado(resposta) {
            Ok(n) => break n,
            Err(Erro::EspacoPequeno) => espaco.resize(espaco.len() * 4, 0),
            Err(erro) => return Err(erro),
        }
    };
    Ok(espaco[..n]
        .split(|&b| b == 0)
        .filter(|e| e.len() > 1)
        .map(|e| Entrada {
            tipo: e[0],
            nome: String::from_utf8_lossy(&e[1..]).into_owned(),
        })
        .collect())
}

fn com_caminho(numero: usize, caminho: &str) -> Result<(), Erro> {
    // SEGURANÇA: o núcleo só lê o caminho.
    resultado(unsafe { bruto::chamada2(numero, caminho.as_ptr() as usize, caminho.len()) })
        .map(|_| ())
}

pub fn criar_pasta(caminho: &str) -> Result<(), Erro> {
    com_caminho(chamada::CRIAR_PASTA, caminho)
}

/// Remove um arquivo ou uma pasta vazia.
pub fn remover(caminho: &str) -> Result<(), Erro> {
    com_caminho(chamada::REMOVER, caminho)
}

pub fn mudar_pasta(caminho: &str) -> Result<(), Erro> {
    com_caminho(chamada::MUDAR_PASTA, caminho)
}

pub fn renomear(de: &str, para: &str) -> Result<(), Erro> {
    // SEGURANÇA: o núcleo só lê os dois caminhos.
    resultado(unsafe {
        bruto::chamada4(
            chamada::RENOMEAR,
            de.as_ptr() as usize,
            de.len(),
            para.as_ptr() as usize,
            para.len(),
        )
    })
    .map(|_| ())
}

/// O caminho da pasta atual.
pub fn pasta_atual() -> String {
    let mut espaco = [0u8; 512];
    // SEGURANÇA: o núcleo escreve até `espaco.len()` bytes em `espaco`.
    let n = resultado(unsafe {
        bruto::chamada2(
            chamada::PASTA_ATUAL,
            espaco.as_mut_ptr() as usize,
            espaco.len(),
        )
    })
    .unwrap_or(0);
    String::from_utf8_lossy(&espaco[..n]).into_owned()
}

/// Cria um canal. Devolve (ponta de leitura, ponta de escrita).
pub fn criar_canal() -> Result<(Arquivo, Arquivo), Erro> {
    let mut pontas = [0i64; 2];
    // SEGURANÇA: o núcleo escreve só nos dois `i64`.
    resultado(unsafe { bruto::chamada1(chamada::CRIAR_CANAL, pontas.as_mut_ptr() as usize) })?;
    Ok((
        Arquivo {
            descritor: pontas[0] as usize,
        },
        Arquivo {
            descritor: pontas[1] as usize,
        },
    ))
}

/// Monta o `ext2` de um disco numa pasta. `origem` é o nome do disco
/// (`disco1`), `rotulo=<nome do volume>` ou uma pasta de um disco já
/// montado, que passa a aparecer também em `pasta` (uma ligação; montar de
/// novo na mesma pasta troca a ligação de uma vez).
pub fn montar(origem: &str, pasta: &str) -> Result<(), Erro> {
    // SEGURANÇA: o núcleo só lê os dois textos.
    resultado(unsafe {
        bruto::chamada4(
            chamada::MONTAR,
            origem.as_ptr() as usize,
            origem.len(),
            pasta.as_ptr() as usize,
            pasta.len(),
        )
    })
    .map(|_| ())
}

/// Desmonta o disco montado em `pasta`.
pub fn desmontar(pasta: &str) -> Result<(), Erro> {
    com_caminho(chamada::DESMONTAR, pasta)
}

/// Cria `para` como outro nome do arquivo `de` (uma ligação, como o `ln`
/// sem `-s`). Os dois precisam estar no mesmo disco.
pub fn ligar(de: &str, para: &str) -> Result<(), Erro> {
    // SEGURANÇA: o núcleo só lê os dois textos.
    resultado(unsafe {
        bruto::chamada4(
            chamada::LIGAR,
            de.as_ptr() as usize,
            de.len(),
            para.as_ptr() as usize,
            para.len(),
        )
    })
    .map(|_| ())
}

/// Liga (`true`) ou desliga o modo cru do console: cada tecla chega na
/// hora, sem aparecer na tela e sem esperar o Enter. O núcleo volta ao modo
/// normal sozinho quando o programa termina.
pub fn modo_cru(ligado: bool) {
    let _ = modo_console(ligado as usize);
}

/// Liga (`true`) ou desliga o modo sem eco: o console continua entregando
/// linhas, mas não mostra o que se digita (para senhas). Dá
/// `NaoSuportado` se a entrada não é o console (no `ponte shell`, por
/// exemplo).
pub fn sem_eco(ligado: bool) -> Result<(), Erro> {
    modo_console(if ligado { 2 } else { 0 })
}

fn modo_console(modo: usize) -> Result<(), Erro> {
    // SEGURANÇA: chamada sem ponteiros.
    resultado(unsafe {
        bruto::chamada2(chamada::MODO_CONSOLE, modo, upaon_abi::descritor::ENTRADA)
    })
    .map(|_| ())
}

/// Muda as permissões (`chmod`). Só o dono ou a raiz.
pub fn mudar_permissoes(caminho: &str, modo: u32) -> Result<(), Erro> {
    // SEGURANÇA: o núcleo só lê o caminho.
    resultado(unsafe {
        bruto::chamada3(
            chamada::MUDAR_PERMISSOES,
            caminho.as_ptr() as usize,
            caminho.len(),
            modo as usize,
        )
    })
    .map(|_| ())
}

/// Muda o dono e o grupo (`chown`). Só a raiz. `None` deixa como está.
pub fn mudar_dono(caminho: &str, dono: Option<u32>, grupo: Option<u32>) -> Result<(), Erro> {
    // SEGURANÇA: o núcleo só lê o caminho.
    resultado(unsafe {
        bruto::chamada4(
            chamada::MUDAR_DONO,
            caminho.as_ptr() as usize,
            caminho.len(),
            dono.unwrap_or(u32::MAX) as usize,
            grupo.unwrap_or(u32::MAX) as usize,
        )
    })
    .map(|_| ())
}
