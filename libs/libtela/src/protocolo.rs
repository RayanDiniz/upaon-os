//! As mensagens entre o `vitral`, o serviço `entrada` e os apps.
//!
//! Toda mensagem tem 32 bytes, e cada uma vai numa escrita só. Como o
//! núcleo nunca parte uma escrita de até 512 bytes num canal, o serviço
//! `entrada` e todos os apps escrevem no mesmo canal do `vitral` sem
//! misturar as mensagens. O `vitral` responde a cada app pelo canal da
//! entrada dele.
//!
//! | Mensagem | De quem para quem |
//! |---|---|
//! | `Toque`, `Tecla`, `Tique` | `entrada` para o `vitral`, e o `vitral` repassa ao app da janela em foco |
//! | `Ponteiro` | `entrada` para o `vitral`: o mouse andou, desenhe a seta aqui |
//! | `Pinca` | `entrada` para o `vitral`: dois dedos na tela (o meio entre eles e a distância) |
//! | `Janela` | `vitral` para o app: a memória da janela e o tamanho (de novo a cada vez que a janela muda de tamanho) |
//! | `Quadro` | app para o `vitral`: mostre este retângulo da janela |
//! | `Pronto` | app para o `vitral`: a janela já tem o primeiro desenho |
//! | `Fechar` | `vitral` para o app: a pessoa pediu para fechar |
//! | `Saiu` | app para o `vitral`: o app terminou |
//! | `Texto` | de um ajudante do app para o próprio app: bytes de fora (a saída do shell, no `terminal`) |
//! | `Aviso` | app para o `vitral`: um diálogo de aviso preso à janela (o texto vai em pedaços) |
//! | `AvisoFechado` | `vitral` para o app: a pessoa fechou o aviso |
//! | `Batida` | do relógio de quadros do `vitral` para ele mesmo: hora de desenhar o próximo quadro de uma animação |

pub const TAMANHO: usize = 32;

/// Em que parte de um toque o dedo está.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fase {
    Comeco,
    Movendo,
    Fim,
}

/// Uma tecla, já traduzida do código do teclado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tecla {
    Caractere(char),
    Cima,
    Baixo,
    Esquerda,
    Direita,
    /// Enter, ou o OK de um controle remoto.
    Ok,
    /// Esc, ou o Voltar de um controle remoto.
    Voltar,
    /// Backspace.
    Apagar,
    /// Delete.
    Excluir,
    Inicio,
    Fim,
    Tab,
    /// A tecla do sistema (a do logotipo, entre o Ctrl e o Alt).
    Sistema,
    /// F1 a F12.
    F(u8),
    /// Page Up e Page Down.
    PaginaCima,
    PaginaBaixo,
}

/// As teclas que modificam outra, apertadas junto (`Tecla.modificadores`).
pub mod modificador {
    pub const CTRL: u8 = 1;
    pub const ALT: u8 = 2;
    pub const SHIFT: u8 = 4;
    pub const SISTEMA: u8 = 8;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mensagem {
    Toque {
        fase: Fase,
        x: i32,
        y: i32,
    },
    Tecla {
        tecla: Tecla,
        apertada: bool,
        /// Os bits de [`modificador`].
        modificadores: u8,
    },
    Tique,
    /// O mouse andou: a posição da seta na tela. O clique vem como `Toque`.
    Ponteiro {
        x: i32,
        y: i32,
    },
    /// Dois dedos na tela (Etapa 12): o ponto entre eles e a distância, em
    /// pontos. Se um toque de um dedo já tinha começado, o `vitral` o
    /// cancela.
    Pinca {
        fase: Fase,
        x: i32,
        y: i32,
        distancia: u32,
    },
    Janela {
        id: u32,
        largura: u32,
        altura: u32,
        nome: [u8; 16],
    },
    Quadro {
        id: u32,
        x: u32,
        y: u32,
        largura: u32,
        altura: u32,
    },
    Pronto {
        id: u32,
    },
    Fechar,
    Saiu {
        id: u32,
    },
    /// Até [`TEXTO_MAXIMO`] bytes; `tamanho` [`TEXTO_FIM`] diz que a fonte
    /// acabou.
    Texto {
        tamanho: u8,
        bytes: [u8; TEXTO_MAXIMO],
    },
    Batida,
    /// Um pedaço do texto de um aviso (até [`AVISO_MAXIMO`] bytes); `fim`
    /// diz que o texto acabou e o aviso pode aparecer.
    Aviso {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
    AvisoFechado {
        id: u32,
    },
}

/// Quantos bytes do texto de um aviso cabem numa mensagem.
pub const AVISO_MAXIMO: usize = 20;

/// Quantos bytes cabem numa mensagem `Texto`.
pub const TEXTO_MAXIMO: usize = 28;
/// O `tamanho` de uma mensagem `Texto` que avisa o fim.
pub const TEXTO_FIM: u8 = 0xFF;

fn palavra(b: &[u8; TAMANHO], em: usize) -> u32 {
    u32::from_le_bytes(b[em..em + 4].try_into().unwrap())
}

impl Tecla {
    fn codigo(self) -> (u8, u32) {
        match self {
            Tecla::Caractere(c) => (0, c as u32),
            Tecla::Cima => (1, 0),
            Tecla::Baixo => (2, 0),
            Tecla::Esquerda => (3, 0),
            Tecla::Direita => (4, 0),
            Tecla::Ok => (5, 0),
            Tecla::Voltar => (6, 0),
            Tecla::Apagar => (7, 0),
            Tecla::Excluir => (8, 0),
            Tecla::Inicio => (9, 0),
            Tecla::Fim => (10, 0),
            Tecla::Tab => (11, 0),
            Tecla::Sistema => (12, 0),
            Tecla::F(n) => (13, n as u32),
            Tecla::PaginaCima => (14, 0),
            Tecla::PaginaBaixo => (15, 0),
        }
    }

    fn de_codigo(codigo: u8, c: u32) -> Option<Tecla> {
        Some(match codigo {
            0 => Tecla::Caractere(char::from_u32(c)?),
            1 => Tecla::Cima,
            2 => Tecla::Baixo,
            3 => Tecla::Esquerda,
            4 => Tecla::Direita,
            5 => Tecla::Ok,
            6 => Tecla::Voltar,
            7 => Tecla::Apagar,
            8 => Tecla::Excluir,
            9 => Tecla::Inicio,
            10 => Tecla::Fim,
            11 => Tecla::Tab,
            12 => Tecla::Sistema,
            13 => Tecla::F(c as u8),
            14 => Tecla::PaginaCima,
            15 => Tecla::PaginaBaixo,
            _ => return None,
        })
    }
}

impl Mensagem {
    pub fn codificar(&self) -> [u8; TAMANHO] {
        let mut b = [0u8; TAMANHO];
        let mut por = |em: usize, v: u32| b[em..em + 4].copy_from_slice(&v.to_le_bytes());
        match *self {
            Mensagem::Toque { fase, x, y } => {
                por(4, x as u32);
                por(8, y as u32);
                b[0] = 1;
                b[1] = fase as u8;
            }
            Mensagem::Tecla {
                tecla,
                apertada,
                modificadores,
            } => {
                let (codigo, c) = tecla.codigo();
                por(4, c);
                b[0] = 2;
                b[1] = codigo;
                b[2] = apertada as u8;
                b[3] = modificadores;
            }
            Mensagem::Tique => b[0] = 3,
            Mensagem::Ponteiro { x, y } => {
                por(4, x as u32);
                por(8, y as u32);
                b[0] = 4;
            }
            Mensagem::Pinca {
                fase,
                x,
                y,
                distancia,
            } => {
                por(4, x as u32);
                por(8, y as u32);
                por(12, distancia);
                b[0] = 5;
                b[1] = fase as u8;
            }
            Mensagem::Janela {
                id,
                largura,
                altura,
                nome,
            } => {
                por(4, id);
                por(8, largura);
                por(12, altura);
                b[0] = 10;
                b[16..32].copy_from_slice(&nome);
            }
            Mensagem::Quadro {
                id,
                x,
                y,
                largura,
                altura,
            } => {
                por(4, id);
                por(8, x);
                por(12, y);
                por(16, largura);
                por(20, altura);
                b[0] = 11;
            }
            Mensagem::Pronto { id } => {
                por(4, id);
                b[0] = 13;
            }
            Mensagem::Fechar => b[0] = 12,
            Mensagem::Batida => b[0] = 21,
            Mensagem::Aviso {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                b[0] = 22;
                b[8] = fim as u8;
                b[9] = tamanho;
                b[4..8].copy_from_slice(&id.to_le_bytes());
                b[12..12 + AVISO_MAXIMO].copy_from_slice(&bytes);
            }
            Mensagem::AvisoFechado { id } => {
                b[0] = 23;
                b[4..8].copy_from_slice(&id.to_le_bytes());
            }
            Mensagem::Saiu { id } => {
                por(4, id);
                b[0] = 15;
            }
            Mensagem::Texto { tamanho, bytes } => {
                b[0] = 20;
                b[1] = tamanho;
                b[4..32].copy_from_slice(&bytes);
            }
        }
        b
    }

    pub fn decodificar(b: &[u8; TAMANHO]) -> Option<Mensagem> {
        Some(match b[0] {
            1 => Mensagem::Toque {
                fase: match b[1] {
                    0 => Fase::Comeco,
                    1 => Fase::Movendo,
                    _ => Fase::Fim,
                },
                x: palavra(b, 4) as i32,
                y: palavra(b, 8) as i32,
            },
            2 => Mensagem::Tecla {
                tecla: Tecla::de_codigo(b[1], palavra(b, 4))?,
                apertada: b[2] != 0,
                modificadores: b[3],
            },
            3 => Mensagem::Tique,
            4 => Mensagem::Ponteiro {
                x: palavra(b, 4) as i32,
                y: palavra(b, 8) as i32,
            },
            5 => Mensagem::Pinca {
                fase: match b[1] {
                    0 => Fase::Comeco,
                    1 => Fase::Movendo,
                    _ => Fase::Fim,
                },
                x: palavra(b, 4) as i32,
                y: palavra(b, 8) as i32,
                distancia: palavra(b, 12),
            },
            10 => Mensagem::Janela {
                id: palavra(b, 4),
                largura: palavra(b, 8),
                altura: palavra(b, 12),
                nome: b[16..32].try_into().unwrap(),
            },
            11 => Mensagem::Quadro {
                id: palavra(b, 4),
                x: palavra(b, 8),
                y: palavra(b, 12),
                largura: palavra(b, 16),
                altura: palavra(b, 20),
            },
            12 => Mensagem::Fechar,
            21 => Mensagem::Batida,
            22 => Mensagem::Aviso {
                id: palavra(b, 4),
                fim: b[8] != 0,
                tamanho: b[9].min(AVISO_MAXIMO as u8),
                bytes: b[12..12 + AVISO_MAXIMO].try_into().ok()?,
            },
            23 => Mensagem::AvisoFechado { id: palavra(b, 4) },
            13 => Mensagem::Pronto { id: palavra(b, 4) },
            15 => Mensagem::Saiu { id: palavra(b, 4) },
            20 => Mensagem::Texto {
                tamanho: b[1],
                bytes: b[4..32].try_into().unwrap(),
            },
            _ => return None,
        })
    }

    /// Escreve a mensagem no descritor, numa escrita só.
    pub fn enviar(&self, descritor: usize) -> Result<(), libupaon::Erro> {
        libupaon::escrever_tudo(descritor, &self.codificar())
    }
}

/// Lê mensagens de um descritor, juntando os pedaços que chegam.
pub struct Leitor {
    descritor: usize,
    pendente: alloc::vec::Vec<u8>,
}

impl Leitor {
    pub fn novo(descritor: usize) -> Self {
        Self {
            descritor,
            pendente: alloc::vec::Vec::new(),
        }
    }

    /// A próxima mensagem; `None` no fim do canal.
    pub fn proxima(&mut self) -> Option<Mensagem> {
        loop {
            while self.pendente.len() >= TAMANHO {
                let bytes: [u8; TAMANHO] = self.pendente[..TAMANHO].try_into().unwrap();
                self.pendente.drain(..TAMANHO);
                if let Some(m) = Mensagem::decodificar(&bytes) {
                    return Some(m);
                }
            }
            let mut espaco = [0u8; TAMANHO * 16];
            match libupaon::ler(self.descritor, &mut espaco) {
                Ok(0) | Err(_) => return None,
                Ok(n) => self.pendente.extend_from_slice(&espaco[..n]),
            }
        }
    }
}
