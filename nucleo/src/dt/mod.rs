//! Leitor da árvore de dispositivos (Device Tree, formato FDT).
//!
//! Celulares, TVs e placas ARM descrevem o próprio hardware numa árvore:
//! cada nó é um dispositivo (a serial, o controlador de interrupções, o
//! relógio), com propriedades como `compatible` (que driver serve) e `reg`
//! (onde ficam os registros). O carregador entrega a árvore pronta na
//! memória; este módulo só lê, sem precisar do heap.
//!
//! Formato: <https://devicetree-specification.readthedocs.io>

const MAGICO: u32 = 0xd00d_feed;
const INICIO_NO: u32 = 1;
const FIM_NO: u32 = 2;
const PROPRIEDADE: u32 = 3;
const NADA: u32 = 4;
const FIM: u32 = 9;
/// Profundidade máxima de nós que o leitor acompanha.
const PROFUNDIDADE: usize = 16;

fn be32(bytes: &[u8], posicao: usize) -> Option<u32> {
    let pedaco = bytes.get(posicao..posicao + 4)?;
    Some(u32::from_be_bytes(pedaco.try_into().ok()?))
}

fn alinhar4(n: usize) -> usize {
    n.next_multiple_of(4)
}

/// Texto terminado em zero no começo de `bytes`.
fn texto_c(bytes: &[u8]) -> Option<&str> {
    let fim = bytes.iter().position(|&b| b == 0)?;
    core::str::from_utf8(&bytes[..fim]).ok()
}

#[derive(Clone, Copy)]
pub struct Arvore<'a> {
    estrutura: &'a [u8],
    textos: &'a [u8],
}

#[derive(Clone, Copy)]
pub struct No<'a> {
    arvore: Arvore<'a>,
    /// Posição da primeira propriedade do nó.
    propriedades: usize,
    /// Células de endereço e de tamanho do `reg` deste nó (definidas pelo pai).
    celulas_endereco: u32,
    celulas_tamanho: u32,
}

impl<'a> Arvore<'a> {
    /// Lê o cabeçalho da árvore que está em `ponteiro`.
    ///
    /// # Segurança
    /// `ponteiro` aponta para uma árvore na memória, que continua lá
    /// enquanto a `Arvore` for usada.
    pub unsafe fn de_ponteiro(ponteiro: *const u8) -> Result<Self, &'static str> {
        // SEGURANÇA: o cabeçalho tem 40 bytes; quem chama garante a árvore.
        let cabecalho = unsafe { core::slice::from_raw_parts(ponteiro, 40) };
        if be32(cabecalho, 0) != Some(MAGICO) {
            return Err("a árvore de dispositivos não tem o número mágico do FDT");
        }
        let total = be32(cabecalho, 4).ok_or("cabeçalho curto")? as usize;
        // SEGURANÇA: o cabeçalho diz o tamanho total da árvore.
        let tudo = unsafe { core::slice::from_raw_parts(ponteiro, total) };
        let campo = |i| be32(tudo, i).map(|v| v as usize).ok_or("cabeçalho curto");
        let (estrutura, textos) = (campo(8)?, campo(12)?);
        let (tamanho_textos, tamanho_estrutura) = (campo(32)?, campo(36)?);
        if campo(20)? < 17 {
            return Err("versão da árvore de dispositivos antiga demais");
        }
        Ok(Self {
            estrutura: tudo
                .get(estrutura..estrutura + tamanho_estrutura)
                .ok_or("estrutura fora da árvore")?,
            textos: tudo
                .get(textos..textos + tamanho_textos)
                .ok_or("textos fora da árvore")?,
        })
    }

    /// Percorre os nós em ordem e devolve o primeiro aceito por `aceita`,
    /// que recebe o nó e os nomes do caminho até ele (a raiz se chama "").
    pub fn achar(&self, mut aceita: impl FnMut(&No<'a>, &[&'a str]) -> bool) -> Option<No<'a>> {
        let mut posicao = 0;
        let mut nomes = [""; PROFUNDIDADE];
        let mut celulas = [(2u32, 1u32); PROFUNDIDADE + 1];
        let mut profundidade = 0;
        loop {
            let token = be32(self.estrutura, posicao)?;
            posicao += 4;
            match token {
                INICIO_NO => {
                    let nome = texto_c(self.estrutura.get(posicao..)?)?;
                    posicao = alinhar4(posicao + nome.len() + 1);
                    if profundidade >= PROFUNDIDADE {
                        return None;
                    }
                    let (celulas_endereco, celulas_tamanho) = celulas[profundidade];
                    let no = No {
                        arvore: *self,
                        propriedades: posicao,
                        celulas_endereco,
                        celulas_tamanho,
                    };
                    nomes[profundidade] = nome;
                    profundidade += 1;
                    celulas[profundidade] = (
                        no.u32("#address-cells").unwrap_or(2),
                        no.u32("#size-cells").unwrap_or(1),
                    );
                    if aceita(&no, &nomes[..profundidade]) {
                        return Some(no);
                    }
                }
                FIM_NO => profundidade = profundidade.checked_sub(1)?,
                PROPRIEDADE => {
                    let tamanho = be32(self.estrutura, posicao)? as usize;
                    posicao = alinhar4(posicao + 8 + tamanho);
                }
                NADA => {}
                FIM => return None,
                _ => return None,
            }
        }
    }

    /// Conta os nós aceitos por `aceita`.
    pub fn contar(&self, mut aceita: impl FnMut(&No<'a>, &[&'a str]) -> bool) -> usize {
        let mut n = 0;
        self.achar(|no, caminho| {
            if aceita(no, caminho) {
                n += 1;
            }
            false
        });
        n
    }

    pub fn raiz(&self) -> Option<No<'a>> {
        self.achar(|_, caminho| caminho.len() == 1)
    }

    /// Primeiro nó compatível com `compativel` (por exemplo "arm,pl011").
    pub fn compativel(&self, compativel: &str) -> Option<No<'a>> {
        self.achar(|no, _| no.compativel_com(compativel))
    }

    /// Nó pelo caminho, como "/chosen" ou "/pl011@9000000". Um pedaço sem
    /// "@" casa com o nome antes do "@".
    pub fn caminho(&self, caminho: &str) -> Option<No<'a>> {
        let mut pedacos = [""; PROFUNDIDADE];
        let mut n = 0;
        for pedaco in caminho.split('/').filter(|p| !p.is_empty()) {
            *pedacos.get_mut(n)? = pedaco;
            n += 1;
        }
        self.achar(|_, nomes| {
            nomes.len() == n + 1
                && nomes[1..].iter().zip(&pedacos[..n]).all(|(nome, pedaco)| {
                    *nome == *pedaco || nome.split('@').next() == Some(*pedaco)
                })
        })
    }

    /// Nó da saída de texto padrão (`/chosen`, propriedade `stdout-path`),
    /// que pode ser um caminho ou um apelido de `/aliases`.
    pub fn saida_padrao(&self) -> Option<No<'a>> {
        let valor = self.caminho("/chosen")?.texto("stdout-path")?;
        let caminho = valor.split(':').next()?;
        if caminho.starts_with('/') {
            self.caminho(caminho)
        } else {
            self.caminho(self.caminho("/aliases")?.texto(caminho)?)
        }
    }

    fn nome_propriedade(&self, deslocamento: usize) -> Option<&'a str> {
        texto_c(self.textos.get(deslocamento..)?)
    }
}

impl<'a> No<'a> {
    /// Valor bruto de uma propriedade.
    pub fn propriedade(&self, nome: &str) -> Option<&'a [u8]> {
        let estrutura = self.arvore.estrutura;
        let mut posicao = self.propriedades;
        loop {
            match be32(estrutura, posicao)? {
                PROPRIEDADE => {
                    let tamanho = be32(estrutura, posicao + 4)? as usize;
                    let deslocamento_nome = be32(estrutura, posicao + 8)? as usize;
                    let valor = estrutura.get(posicao + 12..posicao + 12 + tamanho)?;
                    if self.arvore.nome_propriedade(deslocamento_nome)? == nome {
                        return Some(valor);
                    }
                    posicao = alinhar4(posicao + 12 + tamanho);
                }
                NADA => posicao += 4,
                _ => return None,
            }
        }
    }

    pub fn u32(&self, nome: &str) -> Option<u32> {
        be32(self.propriedade(nome)?, 0)
    }

    /// Primeiro texto de uma propriedade.
    pub fn texto(&self, nome: &str) -> Option<&'a str> {
        texto_c(self.propriedade(nome)?)
    }

    /// Diz se o nó aparece como compatível com `compativel`.
    pub fn compativel_com(&self, compativel: &str) -> bool {
        self.propriedade("compatible").is_some_and(|lista| {
            lista
                .split(|&b| b == 0)
                .any(|item| item == compativel.as_bytes())
        })
    }

    /// Células de 32 bits de uma propriedade (por exemplo `interrupts`).
    pub fn celulas(&self, nome: &str) -> impl Iterator<Item = u32> + 'a {
        self.propriedade(nome)
            .unwrap_or(&[])
            .chunks_exact(4)
            .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
    }

    /// Item `i` do `reg`: (endereço, tamanho).
    pub fn reg(&self, i: usize) -> Option<(u64, u64)> {
        let (ce, ct) = (
            self.celulas_endereco as usize,
            self.celulas_tamanho as usize,
        );
        if ce == 0 || ce > 2 || ct > 2 {
            return None;
        }
        let mut celulas = self.celulas("reg").skip(i * (ce + ct));
        let mut ler =
            |n: usize| (0..n).try_fold(0u64, |valor, _| Some(valor << 32 | celulas.next()? as u64));
        Some((ler(ce)?, ler(ct)?))
    }
}
