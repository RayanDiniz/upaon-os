//! As Ilhas e o Trilho (Etapa 12b, [documento 21](../../../docs/21-ilhas-e-trilho.md)):
//! onde cada janela fica. Só a conta dos lugares, sem desenho.
//!
//! Uma **ilha** é uma área de trabalho com nome e cor; as ilhas ficam
//! empilhadas, e a tela mostra uma de cada vez. Dentro dela, o **trilho**
//! é uma faixa mais larga que a tela, com as janelas em colunas lado a
//! lado. Cada coluna tem um de quatro tamanhos fixos (1/3, 1/2, 2/3 ou a
//! tela inteira) e guarda uma janela ou duas, uma em cima da outra. O
//! trilho rola na horizontal para mostrar a coluna em foco. As janelas não
//! se sobrepõem e só mudam de lugar quando alguém as move.
//!
//! A **camada flutuante** fica por cima do trilho: janelas pequenas ou
//! passageiras, que se movem e mudam de tamanho livremente. Cada uma é de
//! uma ilha e pode estar presa à janela que estava em foco quando ela abriu
//! (a mãe): quando a mãe vai para outra ilha, ela vai junto.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libtela::Retangulo;

/// As cores das ilhas, na ordem em que são criadas.
pub const CORES: [u32; 5] = [0x3d7eff, 0x2fb37a, 0xe0a030, 0xc0508a, 0x8a6ee0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tamanho {
    Terco,
    Metade,
    DoisTercos,
    Inteira,
}

impl Tamanho {
    const TODOS: [Tamanho; 4] = [
        Tamanho::Terco,
        Tamanho::Metade,
        Tamanho::DoisTercos,
        Tamanho::Inteira,
    ];

    /// A largura da coluna numa tela de `tela` pontos.
    pub fn largura(self, tela: i32) -> i32 {
        match self {
            Tamanho::Terco => tela / 3,
            Tamanho::Metade => tela / 2,
            Tamanho::DoisTercos => tela * 2 / 3,
            Tamanho::Inteira => tela,
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Tamanho::Terco => "1/3",
            Tamanho::Metade => "1/2",
            Tamanho::DoisTercos => "2/3",
            Tamanho::Inteira => "inteira",
        }
    }

    fn indice(self) -> usize {
        Self::TODOS.iter().position(|&t| t == self).unwrap_or(0)
    }

    /// O próximo tamanho (Super+R), ou o anterior (Super+Shift+R), em volta.
    pub fn seguinte(self, para_frente: bool) -> Tamanho {
        let i = self.indice();
        let n = Self::TODOS.len();
        Self::TODOS[if para_frente {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        }]
    }

    /// O tamanho maior ou menor, sem dar a volta (a pinça).
    pub fn passo(self, maior: bool) -> Tamanho {
        let i = self.indice();
        if maior {
            Self::TODOS[(i + 1).min(Self::TODOS.len() - 1)]
        } else {
            Self::TODOS[i.saturating_sub(1)]
        }
    }

    /// O tamanho mais perto de `largura` (o canto e a pinça).
    pub fn mais_perto(largura: i32, tela: i32) -> Tamanho {
        Self::TODOS
            .into_iter()
            .min_by_key(|t| (t.largura(tela) - largura).abs())
            .unwrap_or(Tamanho::Metade)
    }
}

pub struct Coluna {
    pub tamanho: Tamanho,
    /// O tamanho de antes de "maximizar" (o botão do meio da barra de
    /// título e o toque duplo), para voltar.
    pub antes: Option<Tamanho>,
    /// Uma janela, ou duas, uma em cima da outra.
    pub janelas: Vec<u32>,
}

pub struct Ilha {
    pub nome: String,
    pub cor: u32,
    pub colunas: Vec<Coluna>,
    /// Quanto o trilho rolou para a direita, em pontos.
    pub rolagem: i32,
    /// A janela em foco quando a ilha foi deixada.
    pub foco: Option<u32>,
    /// A camada flutuante: cada janela e a mãe dela.
    pub flutuantes: Vec<(u32, Option<u32>)>,
}

impl Ilha {
    fn nova(numero: usize) -> Ilha {
        Ilha {
            nome: format!("Ilha {numero}"),
            cor: CORES[(numero - 1) % CORES.len()],
            colunas: Vec::new(),
            rolagem: 0,
            foco: None,
            flutuantes: Vec::new(),
        }
    }

    /// As janelas da ilha: as do trilho, na ordem das colunas, e depois as
    /// flutuantes.
    pub fn janelas(&self) -> impl Iterator<Item = u32> + '_ {
        self.colunas
            .iter()
            .flat_map(|c| c.janelas.iter().copied())
            .chain(self.flutuantes.iter().map(|&(j, _)| j))
    }

    pub fn vazia(&self) -> bool {
        self.colunas.is_empty() && self.flutuantes.is_empty()
    }
}

/// Onde uma janela arrastada vai cair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encaixe {
    /// Uma coluna nova antes (à esquerda) da coluna `n`.
    Antes(usize),
    /// Uma coluna nova depois (à direita) da coluna `n`.
    Depois(usize),
    /// Na coluna `n`, em cima ou embaixo da janela que já está lá.
    Cima(usize),
    Baixo(usize),
    /// Numa ilha nova, abaixo das outras.
    NovaIlha,
    /// Na ilha `n` (os botões das ilhas na barra).
    Ilha(usize),
    /// Na ilha do monitor `n` (0 é o principal), arrastando de um monitor
    /// para outro.
    Monitor(usize),
}

pub struct Trilho {
    pub ilhas: Vec<Ilha>,
    /// A ilha do monitor principal.
    pub atual: usize,
    /// A ilha de cada um dos outros monitores (Etapa 12e), na ordem.
    pub nos_outros: Vec<usize>,
}

impl Trilho {
    pub fn novo() -> Trilho {
        Trilho {
            ilhas: alloc::vec![Ilha::nova(1)],
            atual: 0,
            nos_outros: Vec::new(),
        }
    }

    pub fn ilha(&self) -> &Ilha {
        &self.ilhas[self.atual]
    }

    fn ilha_mut(&mut self) -> &mut Ilha {
        &mut self.ilhas[self.atual]
    }

    /// A ilha, a coluna e a linha (0 em cima, 1 embaixo) da janela.
    pub fn achar(&self, id: u32) -> Option<(usize, usize, usize)> {
        for (i, ilha) in self.ilhas.iter().enumerate() {
            for (c, coluna) in ilha.colunas.iter().enumerate() {
                if let Some(l) = coluna.janelas.iter().position(|&j| j == id) {
                    return Some((i, c, l));
                }
            }
        }
        None
    }

    /// A ilha da janela, no trilho ou na camada flutuante.
    pub fn ilha_de(&self, id: u32) -> Option<usize> {
        self.achar(id).map(|(i, _, _)| i).or_else(|| {
            self.ilhas
                .iter()
                .position(|ilha| ilha.flutuantes.iter().any(|&(j, _)| j == id))
        })
    }

    pub fn flutuante(&self, id: u32) -> bool {
        self.ilhas
            .iter()
            .any(|ilha| ilha.flutuantes.iter().any(|&(j, _)| j == id))
    }

    /// Uma janela nova na camada flutuante da ilha de agora, presa a `mae`.
    pub fn flutuar(&mut self, id: u32, mae: Option<u32>) {
        self.ilha_mut().flutuantes.push((id, mae));
    }

    /// Tira a janela do trilho e a põe na camada flutuante da mesma ilha
    /// (Super+F). Devolve se tirou.
    pub fn soltar(&mut self, id: u32) -> bool {
        let Some((i, _, _)) = self.achar(id) else {
            return false;
        };
        self.tirar_da_coluna(id);
        self.ilhas[i].flutuantes.push((id, None));
        true
    }

    /// Devolve a janela flutuante ao trilho, à direita da coluna de
    /// `depois_de`.
    pub fn prender(&mut self, id: u32, tamanho: Tamanho, depois_de: Option<u32>) -> bool {
        let Some(i) = self.ilha_de(id).filter(|_| self.flutuante(id)) else {
            return false;
        };
        self.ilhas[i].flutuantes.retain(|&(j, _)| j != id);
        let atual = self.atual;
        self.atual = i;
        self.inserir(id, tamanho, depois_de);
        self.atual = atual;
        true
    }

    /// Uma janela nova, numa coluna logo à direita da coluna de `depois_de`
    /// (a janela em foco), ou no fim do trilho.
    pub fn inserir(&mut self, id: u32, tamanho: Tamanho, depois_de: Option<u32>) {
        let lugar = depois_de
            .and_then(|f| self.achar(f))
            .filter(|&(i, _, _)| i == self.atual)
            .map(|(_, c, _)| c + 1)
            .unwrap_or(self.ilha().colunas.len());
        self.ilha_mut().colunas.insert(
            lugar,
            Coluna {
                tamanho,
                antes: None,
                janelas: alloc::vec![id],
            },
        );
    }

    /// Tira a janela do trilho (ela fechou ou vai para outro lugar). Uma
    /// coluna vazia some; uma ilha vazia some, se não for a de agora.
    pub fn tirar(&mut self, id: u32) {
        // As flutuantes presas a ela ficam soltas.
        for ilha in &mut self.ilhas {
            ilha.flutuantes.retain(|&(j, _)| j != id);
            for (_, mae) in &mut ilha.flutuantes {
                if *mae == Some(id) {
                    *mae = None;
                }
            }
            if ilha.foco == Some(id) {
                ilha.foco = None;
            }
        }
        let Some((i, c, l)) = self.achar(id) else {
            self.limpar_ilhas();
            return;
        };
        let ilha = &mut self.ilhas[i];
        ilha.colunas[c].janelas.remove(l);
        if ilha.colunas[c].janelas.is_empty() {
            ilha.colunas.remove(c);
        }
        if ilha.foco == Some(id) {
            ilha.foco = None;
        }
        self.limpar_ilhas();
    }

    /// A ilha aparece num monitor (o principal ou outro).
    pub fn na_tela(&self, i: usize) -> bool {
        i == self.atual || self.nos_outros.contains(&i)
    }

    /// Em que monitor a ilha `i` aparece: 0 é o principal.
    pub fn monitor_da_ilha(&self, i: usize) -> Option<usize> {
        if i == self.atual {
            Some(0)
        } else {
            self.nos_outros.iter().position(|&j| j == i).map(|k| k + 1)
        }
    }

    /// Quantos monitores há além do principal: cada um ganha uma ilha que
    /// não aparece em outro (uma nova, vazia, se faltar).
    pub fn usar_monitores(&mut self, outros: usize) {
        self.nos_outros.truncate(outros);
        while self.nos_outros.len() < outros {
            let livre = (0..self.ilhas.len()).find(|&i| !self.na_tela(i));
            let i = match livre {
                Some(i) => i,
                None => {
                    let n = self.ilhas.len() + 1;
                    self.ilhas.push(Ilha::nova(n));
                    self.ilhas.len() - 1
                }
            };
            self.nos_outros.push(i);
        }
        self.limpar_ilhas();
    }

    /// Depois que a ilha do principal mudou: se ela estava em outro
    /// monitor, aquele monitor fica com a ilha de antes (as duas trocam).
    fn trocar_com_outro(&mut self, antes: usize) {
        if let Some(k) = self.nos_outros.iter().position(|&j| j == self.atual) {
            self.nos_outros[k] = antes;
        }
    }

    /// Leva a janela para a ilha do monitor `monitor` (0 é o principal),
    /// sem mudar a ilha de cada monitor.
    pub fn levar_para_monitor(&mut self, id: u32, monitor: usize) -> bool {
        let destino = if monitor == 0 {
            self.atual
        } else {
            match self.nos_outros.get(monitor - 1) {
                Some(&d) => d,
                None => return false,
            }
        };
        let atual = self.atual;
        let nos_outros = self.nos_outros.clone();
        let levou = self.levar_para(id, destino);
        self.atual = atual;
        self.nos_outros = nos_outros;
        levou
    }

    /// Tira as ilhas vazias que não aparecem em nenhum monitor (sempre fica
    /// uma).
    fn limpar_ilhas(&mut self) {
        let mut i = 0;
        while i < self.ilhas.len() {
            if self.ilhas.len() > 1 && !self.na_tela(i) && self.ilhas[i].vazia() {
                self.ilhas.remove(i);
                if self.atual > i {
                    self.atual -= 1;
                }
                for j in &mut self.nos_outros {
                    if *j > i {
                        *j -= 1;
                    }
                }
            } else {
                i += 1;
            }
        }
        self.renomear();
    }

    fn renomear(&mut self) {
        for (i, ilha) in self.ilhas.iter_mut().enumerate() {
            ilha.nome = format!("Ilha {}", i + 1);
        }
    }

    /// As colunas da ilha de agora que aparecem (com pelo menos uma janela
    /// que não está minimizada): o índice, o x no trilho e a largura.
    pub fn colunas_visiveis(
        &self,
        tela: i32,
        minimizada: impl Fn(u32) -> bool,
    ) -> Vec<(usize, i32, i32)> {
        self.colunas_visiveis_da(self.atual, tela, minimizada)
    }

    fn colunas_visiveis_da(
        &self,
        ilha: usize,
        tela: i32,
        minimizada: impl Fn(u32) -> bool,
    ) -> Vec<(usize, i32, i32)> {
        let mut x = 0;
        let mut lista = Vec::new();
        for (c, coluna) in self.ilhas[ilha].colunas.iter().enumerate() {
            if coluna.janelas.iter().all(|&j| minimizada(j)) {
                continue;
            }
            let largura = coluna.tamanho.largura(tela);
            lista.push((c, x, largura));
            x += largura;
        }
        lista
    }

    /// O lugar (a janela inteira, com a moldura) de cada janela da ilha de
    /// agora que aparece, na área `area` (a tela sem a barra).
    pub fn lugares(
        &self,
        area: Retangulo,
        minimizada: impl Fn(u32) -> bool,
    ) -> Vec<(u32, Retangulo)> {
        self.lugares_da(self.atual, area, minimizada)
    }

    /// Os lugares das janelas da ilha `ilha`, na área `area` (o monitor
    /// onde ela aparece).
    pub fn lugares_da(
        &self,
        ilha: usize,
        area: Retangulo,
        minimizada: impl Fn(u32) -> bool,
    ) -> Vec<(u32, Retangulo)> {
        let rolagem = self.ilhas[ilha].rolagem;
        let mut lugares = Vec::new();
        for (c, x, largura) in self.colunas_visiveis_da(ilha, area.largura, &minimizada) {
            let janelas: Vec<u32> = self.ilhas[ilha].colunas[c]
                .janelas
                .iter()
                .copied()
                .filter(|&j| !minimizada(j))
                .collect();
            let n = janelas.len().max(1) as i32;
            for (l, id) in janelas.into_iter().enumerate() {
                let l = l as i32;
                let y0 = area.y + area.altura * l / n;
                let y1 = area.y + area.altura * (l + 1) / n;
                lugares.push((
                    id,
                    Retangulo::novo(area.x + x - rolagem, y0, largura, y1 - y0),
                ));
            }
        }
        lugares
    }

    fn largura_total(&self, tela: i32, minimizada: &impl Fn(u32) -> bool) -> i32 {
        self.colunas_visiveis(tela, minimizada)
            .last()
            .map_or(0, |&(_, x, l)| x + l)
    }

    /// Rola o trilho o mínimo para a coluna de `id` aparecer inteira.
    pub fn mostrar(&mut self, id: u32, tela: i32, minimizada: impl Fn(u32) -> bool) {
        let Some((i, c, _)) = self.achar(id) else {
            return;
        };
        if i != self.atual {
            return;
        }
        let Some(&(_, x, largura)) = self
            .colunas_visiveis(tela, &minimizada)
            .iter()
            .find(|&&(k, _, _)| k == c)
        else {
            return;
        };
        let total = self.largura_total(tela, &minimizada);
        let ilha = self.ilha_mut();
        if x < ilha.rolagem {
            ilha.rolagem = x;
        } else if x + largura > ilha.rolagem + tela {
            ilha.rolagem = x + largura - tela;
        }
        ilha.rolagem = ilha.rolagem.clamp(0, (total - tela).max(0));
    }

    /// Rola o trilho para mostrar a coluna de `id` junto com as de antes
    /// que couberem na tela: com duas ou três janelas abertas, as mais
    /// recentes ficam lado a lado.
    pub fn mostrar_com_vizinhas(&mut self, id: u32, tela: i32, minimizada: impl Fn(u32) -> bool) {
        let Some((i, c, _)) = self.achar(id) else {
            return;
        };
        if i != self.atual {
            return;
        }
        let colunas = self.colunas_visiveis(tela, &minimizada);
        let Some(k) = colunas.iter().position(|&(n, _, _)| n == c) else {
            return;
        };
        let (_, xk, lk) = colunas[k];
        let mut inicio = k;
        while inicio > 0 && xk + lk - colunas[inicio - 1].1 <= tela {
            inicio -= 1;
        }
        let total = self.largura_total(tela, &minimizada);
        let ilha = self.ilha_mut();
        ilha.rolagem = if xk + lk - colunas[inicio].1 <= tela {
            colunas[inicio].1
        } else {
            xk
        };
        ilha.rolagem = ilha.rolagem.clamp(0, (total - tela).max(0));
    }

    /// A coluna vizinha (à esquerda ou à direita) da de `id`: a primeira
    /// janela dela.
    pub fn vizinha(&self, id: u32, direita: bool, minimizada: impl Fn(u32) -> bool) -> Option<u32> {
        let (i, c, _) = self.achar(id)?;
        let colunas = &self.ilhas[i].colunas;
        let tem = |k: usize| colunas[k].janelas.iter().copied().find(|&j| !minimizada(j));
        if direita {
            (c + 1..colunas.len()).find_map(tem)
        } else {
            (0..c).rev().find_map(tem)
        }
    }

    /// Troca a coluna de `id` de lugar com a vizinha (Super+Shift+setas).
    pub fn mover_coluna(&mut self, id: u32, direita: bool) -> bool {
        let Some((i, c, _)) = self.achar(id) else {
            return false;
        };
        let colunas = &mut self.ilhas[i].colunas;
        let alvo = if direita {
            c + 1
        } else {
            match c.checked_sub(1) {
                Some(k) => k,
                None => return false,
            }
        };
        if alvo >= colunas.len() {
            return false;
        }
        colunas.swap(c, alvo);
        true
    }

    /// O tamanho da coluna de `id`.
    pub fn tamanho(&self, id: u32) -> Option<Tamanho> {
        let (i, c, _) = self.achar(id)?;
        Some(self.ilhas[i].colunas[c].tamanho)
    }

    pub fn mudar_tamanho(&mut self, id: u32, tamanho: Tamanho) {
        if let Some((i, c, _)) = self.achar(id) {
            let coluna = &mut self.ilhas[i].colunas[c];
            coluna.tamanho = tamanho;
            coluna.antes = None;
        }
    }

    /// Tela inteira, ou o tamanho de antes (maximizar).
    pub fn alternar_inteira(&mut self, id: u32) {
        if let Some((i, c, _)) = self.achar(id) {
            let coluna = &mut self.ilhas[i].colunas[c];
            match coluna.antes.take() {
                Some(antes) => coluna.tamanho = antes,
                None if coluna.tamanho != Tamanho::Inteira => {
                    coluna.antes = Some(coluna.tamanho);
                    coluna.tamanho = Tamanho::Inteira;
                }
                None => coluna.tamanho = Tamanho::Metade,
            }
        }
    }

    /// Vai para a ilha de cima ou de baixo. Embaixo da última há sempre uma
    /// ilha vazia para começar outro assunto. Devolve se mudou.
    pub fn trocar_ilha(&mut self, baixo: bool) -> bool {
        let antes = self.atual;
        if baixo {
            if self.atual + 1 >= self.ilhas.len() {
                if self.ilha().vazia() {
                    return false;
                }
                let n = self.ilhas.len() + 1;
                self.ilhas.push(Ilha::nova(n));
            }
            self.atual += 1;
        } else {
            if self.atual == 0 {
                return false;
            }
            self.atual -= 1;
        }
        self.trocar_com_outro(antes);
        self.limpar_ilhas();
        true
    }

    /// Vai para a ilha `n` (um botão da barra). `n` igual ao número de
    /// ilhas cria uma nova, vazia.
    pub fn ir_para(&mut self, n: usize) -> bool {
        if n == self.atual || n > self.ilhas.len() {
            return false;
        }
        if n == self.ilhas.len() {
            if self.ilha().vazia() {
                return false;
            }
            self.ilhas.push(Ilha::nova(n + 1));
        }
        let antes = self.atual;
        self.atual = n;
        self.trocar_com_outro(antes);
        self.limpar_ilhas();
        true
    }

    /// Leva a janela para a ilha de cima ou de baixo (uma nova, se não
    /// houver), e a ilha de agora passa a ser a dela.
    pub fn levar(&mut self, id: u32, baixo: bool) -> bool {
        let Some(i) = self.ilha_de(id) else {
            return false;
        };
        let destino = if baixo {
            i + 1
        } else {
            match i.checked_sub(1) {
                Some(d) => d,
                None => return false,
            }
        };
        self.levar_para(id, destino)
    }

    /// Leva a janela para a ilha `destino` (uma nova, se for logo depois da
    /// última), no fim do trilho de lá.
    pub fn levar_para(&mut self, id: u32, destino: usize) -> bool {
        let Some(i) = self.ilha_de(id) else {
            return false;
        };
        if destino == i || destino > self.ilhas.len() {
            return false;
        }
        if destino == self.ilhas.len() {
            let n = self.ilhas.len() + 1;
            self.ilhas.push(Ilha::nova(n));
        }
        // A ilha do principal passa a ser o destino; se o destino estava
        // em outro monitor, aquele monitor fica com a de antes.
        let antes = self.atual;
        if let Some(k) = self.nos_outros.iter().position(|&j| j == destino) {
            self.nos_outros[k] = antes;
        }
        // As flutuantes presas a ela vão junto.
        let filhas: Vec<(u32, Option<u32>)> = self.ilhas[i]
            .flutuantes
            .iter()
            .copied()
            .filter(|&(j, mae)| mae == Some(id) || j == id)
            .collect();
        self.ilhas[i]
            .flutuantes
            .retain(|&(j, mae)| mae != Some(id) && j != id);
        self.ilhas[destino]
            .flutuantes
            .extend(filhas.iter().copied());
        if filhas.iter().any(|&(j, _)| j == id) {
            // Ela mesma é flutuante: não tem coluna.
            self.atual = destino;
            return true;
        }
        let Some((_, c, _)) = self.achar(id) else {
            return false;
        };
        let tamanho = self.ilhas[i].colunas[c].tamanho;
        // A ilha de agora passa a ser o destino antes de tirar a janela: a
        // de origem, se ficar vazia, some.
        self.atual = destino;
        let ilha = &mut self.ilhas[i];
        ilha.colunas[c].janelas.retain(|&j| j != id);
        if ilha.colunas[c].janelas.is_empty() {
            ilha.colunas.remove(c);
        }
        if ilha.foco == Some(id) {
            ilha.foco = None;
        }
        self.ilha_mut().colunas.push(Coluna {
            tamanho,
            antes: None,
            janelas: alloc::vec![id],
        });
        // A ilha de onde a janela saiu fica, mesmo vazia, até a pessoa ir
        // para outra: ela pode querer voltar e abrir outra coisa lá.
        true
    }

    /// Põe a janela arrastada no encaixe.
    pub fn encaixar(&mut self, id: u32, encaixe: Encaixe) -> bool {
        match encaixe {
            Encaixe::NovaIlha => self.levar_para(id, self.ilhas.len()),
            Encaixe::Ilha(n) => self.levar_para(id, n),
            Encaixe::Monitor(n) => self.levar_para_monitor(id, n),
            Encaixe::Antes(c) | Encaixe::Depois(c) | Encaixe::Cima(c) | Encaixe::Baixo(c) => {
                let Some((i, origem, _)) = self.achar(id) else {
                    return false;
                };
                if i != self.atual || c >= self.ilha().colunas.len() {
                    return false;
                }
                let sozinha = self.ilha().colunas[origem].janelas.len() == 1;
                // Soltar na própria coluna, sozinha, não muda nada.
                if origem == c && sozinha {
                    return false;
                }
                // Uma janela da coluna de destino que não é a arrastada: o
                // índice da coluna muda quando a arrastada sai.
                let Some(alvo) = self.ilha().colunas[c]
                    .janelas
                    .iter()
                    .copied()
                    .find(|&j| j != id)
                else {
                    return false;
                };
                let tamanho = self.ilha().colunas[origem].tamanho;
                self.tirar_da_coluna(id);
                let Some((_, c, _)) = self.achar(alvo) else {
                    return false;
                };
                let colunas = &mut self.ilha_mut().colunas;
                match encaixe {
                    Encaixe::Antes(_) | Encaixe::Depois(_) => {
                        let lugar = if matches!(encaixe, Encaixe::Antes(_)) {
                            c
                        } else {
                            c + 1
                        };
                        colunas.insert(
                            lugar,
                            Coluna {
                                tamanho,
                                antes: None,
                                janelas: alloc::vec![id],
                            },
                        );
                    }
                    _ => {
                        let coluna = &mut colunas[c];
                        if coluna.janelas.len() >= 2 {
                            // Já tem duas: a de baixo (ou a de cima) vira
                            // uma coluna logo depois.
                            let sai = if matches!(encaixe, Encaixe::Cima(_)) {
                                coluna.janelas.pop()
                            } else {
                                Some(coluna.janelas.remove(0))
                            };
                            let tamanho = coluna.tamanho;
                            if let Some(sai) = sai {
                                colunas.insert(
                                    c + 1,
                                    Coluna {
                                        tamanho,
                                        antes: None,
                                        janelas: alloc::vec![sai],
                                    },
                                );
                            }
                        }
                        let coluna = &mut colunas[c];
                        if matches!(encaixe, Encaixe::Cima(_)) {
                            coluna.janelas.insert(0, id);
                        } else {
                            coluna.janelas.push(id);
                        }
                    }
                }
                true
            }
        }
    }

    /// Tira a janela da coluna dela, sem mexer nas ilhas.
    fn tirar_da_coluna(&mut self, id: u32) {
        if let Some((i, c, l)) = self.achar(id) {
            let ilha = &mut self.ilhas[i];
            ilha.colunas[c].janelas.remove(l);
            if ilha.colunas[c].janelas.is_empty() {
                ilha.colunas.remove(c);
            }
        }
    }

    /// Super+2 e Super+3: a coluna de `id` e as de antes dela (ou as de
    /// depois, no começo do trilho), `n` ao todo, dividem a tela por igual.
    /// Devolve a primeira janela da primeira coluna, para rolar até ela.
    pub fn comparar(&mut self, id: u32, n: usize, minimizada: impl Fn(u32) -> bool) -> Option<u32> {
        let (i, c, _) = self.achar(id)?;
        if i != self.atual {
            return None;
        }
        let visiveis: Vec<usize> = self
            .ilha()
            .colunas
            .iter()
            .enumerate()
            .filter(|(_, col)| col.janelas.iter().any(|&j| !minimizada(j)))
            .map(|(k, _)| k)
            .collect();
        let k = visiveis.iter().position(|&v| v == c)?;
        let n = n.min(visiveis.len());
        let inicio = (k + 1).saturating_sub(n).min(visiveis.len() - n);
        let tamanho = if n >= 3 {
            Tamanho::Terco
        } else if n == 2 {
            Tamanho::Metade
        } else {
            Tamanho::Inteira
        };
        let escolhidas: Vec<usize> = visiveis[inicio..inicio + n].to_vec();
        for &v in &escolhidas {
            let coluna = &mut self.ilha_mut().colunas[v];
            coluna.tamanho = tamanho;
            coluna.antes = None;
        }
        self.ilha().colunas[escolhidas[0]].janelas.first().copied()
    }
}
