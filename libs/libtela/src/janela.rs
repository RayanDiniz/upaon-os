//! A janela de um app. O `vitral` roda o app com a entrada (descritor 0)
//! ligada a um canal por onde manda as mensagens para ele, e a saída
//! (descritor 1) ligada ao canal que ele lê. A primeira mensagem diz o
//! nome da memória compartilhada da janela e o tamanho dela; o app desenha
//! numa cópia só sua e, em `mostrar`, passa o retângulo que mudou para
//! essa memória e avisa o `vitral`. Assim o `vitral` nunca copia para a
//! tela um desenho pela metade. As mensagens
//! do app para quem o acompanha vão pelos erros (descritor 2).
//!
//! Na área de trabalho (Etapa 12), a janela muda de tamanho: o `vitral`
//! manda outra mensagem `Janela`, com outra memória, e o app recebe
//! [`Evento::Redimensionar`] para desenhar tudo de novo no tamanho novo.

use libupaon::abi::descritor;

use alloc::vec::Vec;

use crate::desenho::{Retangulo, Superficie};
use crate::protocolo::{Fase, Leitor, Mensagem, Tecla};

/// O que chega para o app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evento {
    /// Um toque (ou clique), nas coordenadas da janela.
    Toque { fase: Fase, x: i32, y: i32 },
    Tecla {
        tecla: Tecla,
        apertada: bool,
        /// Os bits de [`crate::modificador`].
        modificadores: u8,
    },
    /// A janela mudou de tamanho: a superfície já é a nova, e o app desenha
    /// tudo de novo e chama `mostrar_tudo`.
    Redimensionar { largura: i32, altura: i32 },
    /// Bytes de um ajudante do app (`Mensagem::Texto`); vazio quando a
    /// fonte acabou.
    Texto(Vec<u8>),
    /// A pessoa pediu para fechar o app.
    Fechar,
    /// A pessoa fechou o aviso que o app pediu ([`Janela::avisar`]).
    AvisoFechado,
    /// O texto da área de transferência que o app pediu
    /// ([`Janela::pedir_colar`]); vazio se não havia nada.
    Colado(alloc::string::String),
    /// O tema ou a escala mudou: [`crate::tema::atual`] e
    /// [`crate::tema::escala`] já são os novos, e o app desenha tudo de
    /// novo.
    Tema,
    /// Um texto arrastado de outro app (ou de outra ilha) foi solto nesta
    /// janela, em (x, y) da área.
    Solto {
        texto: alloc::string::String,
        x: i32,
        y: i32,
    },
    /// A resposta a [`Janela::pedir_permissao`] (Etapa 15): com `dada`, o
    /// app já pode usar.
    Permissao {
        permissao: crate::Permissao,
        dada: bool,
    },
    /// O pedido do app Loja terminou ([`Janela::pedir_loja`]).
    LojaFeito { sucesso: bool },
}

pub struct Janela {
    id: u32,
    /// Onde o app desenha.
    superficie: Superficie,
    _pontos: Vec<u32>,
    /// A memória que o `vitral` lê.
    compartilhada: *mut u32,
    leitor: Leitor,
    /// O texto colado que ainda está chegando.
    colando: Vec<u8>,
    /// O texto solto que ainda está chegando, e onde.
    soltando: Vec<u8>,
    solto_em: (i32, i32),
}

/// Mapeia a memória `nome` da janela e cria a cópia onde o app desenha.
fn mapear(
    largura: u32,
    altura: u32,
    nome: &[u8; 16],
) -> Result<(Superficie, Vec<u32>, *mut u32), &'static str> {
    let fim = nome.iter().position(|&b| b == 0).unwrap_or(nome.len());
    let nome = core::str::from_utf8(&nome[..fim]).map_err(|_| "nome de janela inválido")?;
    let bytes = largura as usize * altura as usize * 4;
    let pontos = libupaon::tela::compartilhar(nome, bytes, None)
        .map_err(|_| "não consegui mapear a memória da janela")?;
    let mut copia = alloc::vec![0u32; largura as usize * altura as usize];
    // SEGURANÇA: a cópia tem largura x altura pontos e fica com a janela.
    let superficie = unsafe {
        Superficie::nova(
            copia.as_mut_ptr(),
            largura as i32,
            altura as i32,
            largura as i32,
        )
    };
    Ok((superficie, copia, pontos as *mut u32))
}

impl Janela {
    /// Espera o `vitral` mandar a janela e mapeia a memória dela.
    pub fn abrir() -> Result<Janela, &'static str> {
        let mut leitor = Leitor::novo(descritor::ENTRADA);
        // O tema vem antes da janela, para o primeiro desenho já sair certo.
        let mut primeira = leitor.proxima();
        while let Some(Mensagem::Tema {
            escuro,
            escala,
            tela,
            destaque,
        }) = primeira
        {
            crate::tema::mudar(escuro);
            crate::tema::mudar_destaque(destaque as u32);
            crate::tema::mudar_escala(escala as u32);
            crate::tema::mudar_tela(tela.0 as u32, tela.1 as u32);
            primeira = leitor.proxima();
        }
        let Some(Mensagem::Janela {
            id,
            largura,
            altura,
            nome,
        }) = primeira
        else {
            return Err(
                "este app precisa ser aberto pelo vitral (por exemplo: elevar vitral calculadora)",
            );
        };
        let (superficie, copia, compartilhada) = mapear(largura, altura, &nome)?;
        Ok(Janela {
            id,
            superficie,
            _pontos: copia,
            compartilhada,
            leitor,
            colando: Vec::new(),
            soltando: Vec::new(),
            solto_em: (0, 0),
        })
    }

    pub fn largura(&self) -> i32 {
        self.superficie.largura
    }

    pub fn altura(&self) -> i32 {
        self.superficie.altura
    }

    pub fn superficie(&mut self) -> &mut Superficie {
        &mut self.superficie
    }

    /// Pede ao `vitral` para mostrar o que mudou no retângulo.
    pub fn mostrar(&self, r: Retangulo) {
        let x = r.x.clamp(0, self.largura());
        let y = r.y.clamp(0, self.altura());
        let largura = (r.x + r.largura).clamp(0, self.largura()) - x;
        let altura = (r.y + r.altura).clamp(0, self.altura()) - y;
        if largura <= 0 || altura <= 0 {
            return;
        }
        let passo = self.largura() as usize;
        for linha in y..y + altura {
            let inicio = linha as usize * passo + x as usize;
            // SEGURANÇA: o retângulo está dentro da janela, e a cópia e a
            // memória compartilhada têm o mesmo tamanho.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self._pontos.as_ptr().add(inicio),
                    self.compartilhada.add(inicio),
                    largura as usize,
                )
            };
        }
        let _ = Mensagem::Quadro {
            id: self.id,
            x: x as u32,
            y: y as u32,
            largura: largura as u32,
            altura: altura as u32,
        }
        .enviar(descritor::SAIDA);
    }

    /// Mostra a janela inteira.
    pub fn mostrar_tudo(&self) {
        self.mostrar(Retangulo::novo(0, 0, self.largura(), self.altura()));
    }

    /// Mostra um aviso preso à janela, com o texto e um botão OK (Etapa
    /// 12b). Enquanto ele está aberto, o `vitral` não passa toques nem
    /// teclas para a janela; quando a pessoa fecha, chega
    /// [`Evento::AvisoFechado`].
    pub fn avisar(&self, texto: &str) {
        for (fim, tamanho, bytes) in crate::protocolo::pedacos_de_texto(texto) {
            let _ = Mensagem::Aviso {
                id: self.id,
                fim,
                tamanho,
                bytes,
            }
            .enviar(descritor::SAIDA);
        }
    }

    /// Mostra uma notificação com o texto, no canto da tela (Etapa 12b).
    pub fn notificar(&self, texto: &str) {
        for (fim, tamanho, bytes) in crate::protocolo::pedacos_de_texto(texto) {
            let _ = Mensagem::Notificar {
                id: self.id,
                fim,
                tamanho,
                bytes,
            }
            .enviar(descritor::SAIDA);
        }
    }

    /// Põe o texto na área de transferência, para colar em outro app.
    pub fn copiar(&self, texto: &str) {
        for (fim, tamanho, bytes) in crate::protocolo::pedacos_de_texto(texto) {
            let _ = Mensagem::Copiar {
                id: self.id,
                fim,
                tamanho,
                bytes,
            }
            .enviar(descritor::SAIDA);
        }
    }

    /// Pede o texto da área de transferência: ele chega como
    /// [`Evento::Colado`].
    /// Começa a arrastar o texto, no toque que está acontecendo na janela:
    /// o `vitral` segue o dedo e entrega o texto ao app onde ele for solto,
    /// em qualquer ilha. Este app não recebe mais esse toque.
    pub fn arrastar(&self, texto: &str) {
        for (fim, tamanho, bytes) in crate::protocolo::pedacos_de_texto(texto) {
            let _ = Mensagem::Arrastar {
                id: self.id,
                fim,
                tamanho,
                bytes,
            }
            .enviar(descritor::SAIDA);
        }
    }

    pub fn pedir_colar(&self) {
        let _ = Mensagem::PedirColar { id: self.id }.enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` para trocar o tema de todo o sistema (as
    /// Configurações usam). A troca chega a este app como `Evento::Tema`.
    pub fn pedir_tema(&self, escuro: bool) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::TEMA,
            valor: escuro as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` para trocar a escala da interface (100 a 200%).
    pub fn pedir_escala(&self, porcento: u32) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::ESCALA,
            valor: (porcento.clamp(100, 200) / 25) as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` outra resolução da tela (as Configurações usam).
    pub fn pedir_resolucao(&self, largura: u32, altura: u32) {
        self.pedir_monitor(0, Some((largura, altura)));
    }

    /// Pede ao `vitral` para ligar (no tamanho dado) ou desligar (`None`) o
    /// monitor da saída de vídeo `saida`; 0 é o principal. Etapa 12e.
    pub fn pedir_monitor(&self, saida: u8, tamanho: Option<(u32, u32)>) {
        let (largura, altura) = tamanho.unwrap_or((0, 0));
        let _ = Mensagem::PedirResolucao {
            id: self.id,
            saida,
            largura,
            altura,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` para girar a tela 90° (`true`) ou deixá-la normal.
    pub fn pedir_girar(&self, girada: bool) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::GIRAR,
            valor: girada as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` para ligar ou desligar o modo desenvolvedor (só o
    /// app Configurações pode).
    pub fn pedir_desenvolvedor(&self, ligado: bool) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::DESENVOLVEDOR,
            valor: ligado as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` a área de trabalho: o modo clássico (`true`) ou Ilhas
    /// e Trilho (Etapa 15b). As Configurações usam.
    pub fn pedir_area_de_trabalho(&self, classico: bool) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::AREA_DE_TRABALHO,
            valor: classico as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral`, no modo clássico, os apps abertos na dock (`true`)
    /// ou na barra.
    pub fn pedir_dock(&self, dock: bool) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::DOCK,
            valor: dock as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` a cor de destaque `n` (o número em
    /// [`crate::tema::DESTAQUES`]).
    pub fn pedir_destaque(&self, n: u32) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::DESTAQUE,
            valor: n as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Pede ao `vitral` para ligar ou desligar o "Reduzir movimento".
    pub fn pedir_reduzir_movimento(&self, ligado: bool) {
        let _ = Mensagem::Preferencia {
            id: self.id,
            chave: crate::protocolo::preferencia::REDUZIR_MOVIMENTO,
            valor: ligado as u8,
        }
        .enviar(descritor::SAIDA);
    }

    /// Avisa que o primeiro desenho está pronto.
    /// Pede uma permissão (Etapa 15), como a internet. O app precisa tê-la
    /// no manifesto (`permissoes` no `upaon.toml`). Na primeira vez, o
    /// `vitral` pergunta à pessoa; depois, responde com o que ela decidiu
    /// (ela muda nas Configurações). A resposta chega como
    /// [`Evento::Permissao`].
    pub fn pedir_permissao(&self, permissao: crate::Permissao) {
        let _ = Mensagem::PedirPermissao {
            id: self.id,
            permissao: permissao.codigo(),
        }
        .enviar(descritor::SAIDA);
    }

    /// Dá ou tira uma permissão de um app (só as Configurações podem).
    pub fn mudar_permissao(&self, app: &str, permissao: crate::Permissao, sim: bool) {
        let texto = alloc::format!(
            "{app} {} {}",
            permissao.nome(),
            if sim { "sim" } else { "nao" }
        );
        for (fim, tamanho, bytes) in crate::protocolo::pedacos_de_texto(&texto) {
            let _ = Mensagem::MudarPermissao {
                id: self.id,
                fim,
                tamanho,
                bytes,
            }
            .enviar(descritor::SAIDA);
        }
    }

    /// Pede ao `vitral` para instalar (`instalar`) ou remover (`remover`)
    /// um app da loja (só o app Loja pode). A resposta chega como
    /// [`Evento::LojaFeito`].
    pub fn pedir_loja(&self, acao: &str, app: &str) {
        let texto = alloc::format!("{acao} {app}");
        for (fim, tamanho, bytes) in crate::protocolo::pedacos_de_texto(&texto) {
            let _ = Mensagem::PedirLoja {
                id: self.id,
                fim,
                tamanho,
                bytes,
            }
            .enviar(descritor::SAIDA);
        }
    }

    pub fn pronto(&self) {
        let _ = Mensagem::Pronto { id: self.id }.enviar(descritor::SAIDA);
    }

    /// Espera o próximo evento. `None` se o `vitral` terminou.
    pub fn proximo_evento(&mut self) -> Option<Evento> {
        loop {
            match self.leitor.proxima()? {
                Mensagem::Toque { fase, x, y } => return Some(Evento::Toque { fase, x, y }),
                Mensagem::Tecla {
                    tecla,
                    apertada,
                    modificadores,
                } => {
                    return Some(Evento::Tecla {
                        tecla,
                        apertada,
                        modificadores,
                    });
                }
                Mensagem::Fechar => return Some(Evento::Fechar),
                Mensagem::Tema {
                    escuro,
                    escala,
                    tela,
                    destaque,
                } => {
                    let mudou = crate::tema::mudar(escuro)
                        | crate::tema::mudar_destaque(destaque as u32)
                        | crate::tema::mudar_tela(tela.0 as u32, tela.1 as u32);
                    if crate::tema::mudar_escala(escala as u32) | mudou {
                        return Some(Evento::Tema);
                    }
                }
                Mensagem::AvisoFechado { id } if id == self.id => {
                    return Some(Evento::AvisoFechado);
                }
                Mensagem::LojaFeito { id, sucesso } if id == self.id => {
                    return Some(Evento::LojaFeito { sucesso });
                }
                Mensagem::Permissao {
                    id,
                    permissao,
                    dada,
                } if id == self.id => {
                    if let Some(permissao) = crate::Permissao::de_codigo(permissao) {
                        return Some(Evento::Permissao { permissao, dada });
                    }
                }
                Mensagem::SoltoEm { id, x, y } if id == self.id => {
                    self.soltando.clear();
                    self.solto_em = (x, y);
                }
                Mensagem::Soltar {
                    id,
                    fim,
                    tamanho,
                    bytes,
                } if id == self.id => {
                    self.soltando
                        .extend_from_slice(&bytes[..(tamanho as usize).min(bytes.len())]);
                    if fim {
                        let texto = alloc::string::String::from_utf8_lossy(&core::mem::take(
                            &mut self.soltando,
                        ))
                        .into_owned();
                        let (x, y) = self.solto_em;
                        return Some(Evento::Solto { texto, x, y });
                    }
                }
                Mensagem::Colado {
                    id,
                    fim,
                    tamanho,
                    bytes,
                } if id == self.id => {
                    self.colando
                        .extend_from_slice(&bytes[..(tamanho as usize).min(bytes.len())]);
                    if fim {
                        let texto = alloc::string::String::from_utf8_lossy(&core::mem::take(
                            &mut self.colando,
                        ))
                        .into_owned();
                        return Some(Evento::Colado(texto));
                    }
                }
                Mensagem::Texto { tamanho, bytes } => {
                    let n = if tamanho == crate::protocolo::TEXTO_FIM {
                        0
                    } else {
                        (tamanho as usize).min(bytes.len())
                    };
                    return Some(Evento::Texto(bytes[..n].to_vec()));
                }
                Mensagem::Janela {
                    id,
                    largura,
                    altura,
                    nome,
                } if id == self.id => {
                    let Ok((superficie, copia, compartilhada)) = mapear(largura, altura, &nome)
                    else {
                        continue;
                    };
                    let antiga = core::mem::replace(&mut self.compartilhada, compartilhada);
                    let _ = libupaon::tela::desmapear(antiga as *mut u8);
                    self.superficie = superficie;
                    self._pontos = copia;
                    return Some(Evento::Redimensionar {
                        largura: largura as i32,
                        altura: altura as i32,
                    });
                }
                _ => {}
            }
        }
    }
}

impl Drop for Janela {
    fn drop(&mut self) {
        let _ = Mensagem::Saiu { id: self.id }.enviar(descritor::SAIDA);
    }
}
