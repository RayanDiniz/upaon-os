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
//! | `Notificar` | app para o `vitral`: uma notificação (o texto em pedaços) |
//! | `Copiar` | app para o `vitral`: um texto para a área de transferência (em pedaços) |
//! | `PedirColar` | app para o `vitral`: mande o texto da área de transferência |
//! | `Colado` | `vitral` para o app: o texto da área de transferência (em pedaços) |
//! | `Arrastar` | app para o `vitral`: começa a arrastar um texto (em pedaços) |
//! | `SoltoEm` | `vitral` para o app: um texto vai ser solto aqui (x, y) |
//! | `Soltar` | `vitral` para o app: o texto solto (em pedaços) |
//! | `PedirPermissao` | app para o `vitral`: o app precisa de uma permissão (a pessoa responde, Etapa 15) |
//! | `Permissao` | `vitral` para o app: a resposta |
//! | `MudarPermissao` | as Configurações para o `vitral`: a pessoa deu ou tirou uma permissão de um app (em pedaços) |
//! | `PedirLoja` | o app Loja para o `vitral`: instale ou remova um app da loja (em pedaços) |
//! | `LojaFeito` | `vitral` para o app Loja: o pedido terminou |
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
    /// O botão de energia, quando a interface pegou o botão (o celular,
    /// Etapa 13).
    Energia,
    /// Os botões de volume do celular (e as teclas de volume dos teclados).
    VolumeMais,
    VolumeMenos,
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
    /// Um toque da caneta (Etapa 14), do `entrada` para o `vitral`: como o
    /// `Toque`, com a pressão da ponta (0 a 255) e o botão do lado. Os apps
    /// recebem um `Toque`.
    Caneta {
        fase: Fase,
        x: i32,
        y: i32,
        pressao: u8,
        lateral: bool,
    },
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
    /// Um pedaço do texto de uma notificação, no formato do `Aviso`.
    Notificar {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
    /// Um pedaço do texto que vai para a área de transferência.
    Copiar {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
    PedirColar {
        id: u32,
    },
    /// Um pedaço do texto que o app começa a arrastar, no toque que está
    /// acontecendo na janela dele.
    Arrastar {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
    /// O lugar, na área da janela, onde um texto arrastado foi solto; o
    /// texto vem logo depois, em `Soltar`.
    SoltoEm {
        id: u32,
        x: i32,
        y: i32,
    },
    Soltar {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
    /// O tema e a escala da tela (Etapa 12e): o `vitral` manda antes da
    /// janela e a cada troca, para todos os apps.
    Tema {
        escuro: bool,
        /// A escala da interface, em porcento (100 a 200).
        escala: u16,
        /// A resolução da tela, para as Configurações.
        tela: (u16, u16),
        /// A cor de destaque (o número em [`crate::tema::DESTAQUES`]).
        destaque: u8,
    },
    /// Um app (as Configurações) pede para mudar uma preferência do
    /// `vitral`: `chave` é [`preferencia::TEMA`] (valor 1 = escuro),
    /// [`preferencia::REDUZIR_MOVIMENTO`] (valor 1 = ligado) ou
    /// [`preferencia::ESCALA`] (em quartos: 6 = 150%).
    Preferencia {
        id: u32,
        chave: u8,
        valor: u8,
    },
    /// As Configurações pedem outra resolução para a saída de vídeo
    /// `saida` (0 é o monitor principal); 0x0 desliga o monitor (Etapa
    /// 12e).
    PedirResolucao {
        id: u32,
        saida: u8,
        largura: u32,
        altura: u32,
    },
    /// O app precisa de uma permissão (o código de
    /// [`crate::Permissao::codigo`]); a resposta volta em `Permissao`.
    PedirPermissao {
        id: u32,
        permissao: u8,
    },
    /// A resposta a `PedirPermissao`: com `dada`, o núcleo já deixa o app
    /// usar.
    Permissao {
        id: u32,
        permissao: u8,
        dada: bool,
    },
    /// Um pedaço do texto `<app> <permissão> <sim|nao>`: as Configurações
    /// dão ou tiram uma permissão (só elas podem).
    MudarPermissao {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
    /// Um pedaço do texto `instalar <app>` ou `remover <app>`: o app Loja
    /// pede ao `vitral`, que roda o `upa` como a raiz (só o app Loja pode).
    PedirLoja {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
    /// O pedido da loja terminou.
    LojaFeito {
        id: u32,
        sucesso: bool,
    },
    /// Um pedaço do texto da área de transferência, para o app que pediu.
    Colado {
        id: u32,
        fim: bool,
        tamanho: u8,
        bytes: [u8; AVISO_MAXIMO],
    },
}

/// As chaves de `Mensagem::Preferencia`.
pub mod preferencia {
    pub const TEMA: u8 = 1;
    pub const REDUZIR_MOVIMENTO: u8 = 2;
    /// A escala em quartos: 4 = 100%, 6 = 150%, 8 = 200%.
    pub const ESCALA: u8 = 3;
    /// A tela girada: 0 = normal, 1 = girada 90° (o celular deitado, ou um
    /// monitor em pé). Etapa 13.
    pub const GIRAR: u8 = 4;
    /// O modo desenvolvedor: 0 = desligado, 1 = ligado. Só o app
    /// Configurações pode pedir. Etapa 15.
    pub const DESENVOLVEDOR: u8 = 5;
    /// A área de trabalho: 0 = Ilhas e Trilho, 1 = o modo clássico (janelas
    /// soltas, ícones e uma barra ou uma dock). Etapa 15b.
    pub const AREA_DE_TRABALHO: u8 = 6;
    /// No modo clássico, os apps abertos: 0 = na barra, 1 = na dock.
    pub const DOCK: u8 = 7;
    /// A cor de destaque: o número em [`crate::tema::DESTAQUES`] (0 é o
    /// azul-maré). Etapa 15b.
    pub const DESTAQUE: u8 = 8;
}

/// Quantos bytes do texto de um aviso cabem numa mensagem.
pub const AVISO_MAXIMO: usize = 20;

/// Parte um texto nos pedaços das mensagens com texto (`Aviso`,
/// `Notificar`, `Copiar`, `Colado`): cada um com o tamanho, se é o último
/// e os bytes. Um texto vazio vira um pedaço vazio; o máximo é 4 KiB.
pub fn pedacos_de_texto(texto: &str) -> alloc::vec::Vec<(bool, u8, [u8; AVISO_MAXIMO])> {
    let bytes = texto.as_bytes();
    let pedacos: alloc::vec::Vec<&[u8]> = if bytes.is_empty() {
        alloc::vec![&[][..]]
    } else {
        bytes
            .chunks(AVISO_MAXIMO)
            .take(4096 / AVISO_MAXIMO)
            .collect()
    };
    let n = pedacos.len();
    pedacos
        .into_iter()
        .enumerate()
        .map(|(i, pedaco)| {
            let mut campo = [0u8; AVISO_MAXIMO];
            campo[..pedaco.len()].copy_from_slice(pedaco);
            (i + 1 == n, pedaco.len() as u8, campo)
        })
        .collect()
}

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
            Tecla::Energia => (16, 0),
            Tecla::VolumeMais => (17, 0),
            Tecla::VolumeMenos => (18, 0),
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
            16 => Tecla::Energia,
            17 => Tecla::VolumeMais,
            18 => Tecla::VolumeMenos,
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
            Mensagem::Caneta {
                fase,
                x,
                y,
                pressao,
                lateral,
            } => {
                por(4, x as u32);
                por(8, y as u32);
                b[0] = 39;
                b[1] = fase as u8;
                b[2] = pressao;
                b[3] = lateral as u8;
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
            Mensagem::Notificar {
                id,
                fim,
                tamanho,
                bytes,
            }
            | Mensagem::Copiar {
                id,
                fim,
                tamanho,
                bytes,
            }
            | Mensagem::Colado {
                id,
                fim,
                tamanho,
                bytes,
            }
            | Mensagem::Arrastar {
                id,
                fim,
                tamanho,
                bytes,
            }
            | Mensagem::Soltar {
                id,
                fim,
                tamanho,
                bytes,
            }
            | Mensagem::MudarPermissao {
                id,
                fim,
                tamanho,
                bytes,
            }
            | Mensagem::PedirLoja {
                id,
                fim,
                tamanho,
                bytes,
            } => {
                b[0] = match self {
                    Mensagem::Notificar { .. } => 24,
                    Mensagem::Copiar { .. } => 25,
                    Mensagem::Colado { .. } => 27,
                    Mensagem::Arrastar { .. } => 28,
                    Mensagem::MudarPermissao { .. } => 36,
                    Mensagem::PedirLoja { .. } => 37,
                    _ => 30,
                };
                b[8] = fim as u8;
                b[9] = tamanho;
                b[4..8].copy_from_slice(&id.to_le_bytes());
                b[12..12 + AVISO_MAXIMO].copy_from_slice(&bytes);
            }
            Mensagem::Tema {
                escuro,
                escala,
                tela,
                destaque,
            } => {
                b[0] = 31;
                b[1] = escuro as u8;
                b[2..4].copy_from_slice(&escala.to_le_bytes());
                b[4..6].copy_from_slice(&tela.0.to_le_bytes());
                b[6..8].copy_from_slice(&tela.1.to_le_bytes());
                b[8] = destaque;
            }
            Mensagem::PedirResolucao {
                id,
                saida,
                largura,
                altura,
            } => {
                b[0] = 33;
                b[1] = saida;
                b[4..8].copy_from_slice(&id.to_le_bytes());
                b[8..12].copy_from_slice(&largura.to_le_bytes());
                b[12..16].copy_from_slice(&altura.to_le_bytes());
            }
            Mensagem::Preferencia { id, chave, valor } => {
                b[0] = 32;
                b[1] = chave;
                b[2] = valor;
                b[4..8].copy_from_slice(&id.to_le_bytes());
            }
            Mensagem::PedirPermissao { id, permissao } => {
                b[0] = 34;
                b[1] = permissao;
                b[4..8].copy_from_slice(&id.to_le_bytes());
            }
            Mensagem::Permissao {
                id,
                permissao,
                dada,
            } => {
                b[0] = 35;
                b[1] = permissao;
                b[2] = dada as u8;
                b[4..8].copy_from_slice(&id.to_le_bytes());
            }
            Mensagem::LojaFeito { id, sucesso } => {
                b[0] = 38;
                b[1] = sucesso as u8;
                b[4..8].copy_from_slice(&id.to_le_bytes());
            }
            Mensagem::PedirColar { id } => {
                b[0] = 26;
                b[4..8].copy_from_slice(&id.to_le_bytes());
            }
            Mensagem::SoltoEm { id, x, y } => {
                b[0] = 29;
                b[4..8].copy_from_slice(&id.to_le_bytes());
                b[8..12].copy_from_slice(&x.to_le_bytes());
                b[12..16].copy_from_slice(&y.to_le_bytes());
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
            24 | 25 | 27 | 28 | 30 | 36 | 37 => {
                let (id, fim, tamanho) = (palavra(b, 4), b[8] != 0, b[9].min(AVISO_MAXIMO as u8));
                let bytes: [u8; AVISO_MAXIMO] = b[12..12 + AVISO_MAXIMO].try_into().ok()?;
                match b[0] {
                    24 => Mensagem::Notificar {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    },
                    25 => Mensagem::Copiar {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    },
                    27 => Mensagem::Colado {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    },
                    28 => Mensagem::Arrastar {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    },
                    36 => Mensagem::MudarPermissao {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    },
                    37 => Mensagem::PedirLoja {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    },
                    _ => Mensagem::Soltar {
                        id,
                        fim,
                        tamanho,
                        bytes,
                    },
                }
            }
            29 => Mensagem::SoltoEm {
                id: palavra(b, 4),
                x: palavra(b, 8) as i32,
                y: palavra(b, 12) as i32,
            },
            26 => Mensagem::PedirColar { id: palavra(b, 4) },
            39 => Mensagem::Caneta {
                fase: match b[1] {
                    0 => Fase::Comeco,
                    1 => Fase::Movendo,
                    _ => Fase::Fim,
                },
                x: palavra(b, 4) as i32,
                y: palavra(b, 8) as i32,
                pressao: b[2],
                lateral: b[3] != 0,
            },
            38 => Mensagem::LojaFeito {
                id: palavra(b, 4),
                sucesso: b[1] != 0,
            },
            34 => Mensagem::PedirPermissao {
                id: palavra(b, 4),
                permissao: b[1],
            },
            35 => Mensagem::Permissao {
                id: palavra(b, 4),
                permissao: b[1],
                dada: b[2] != 0,
            },
            31 => Mensagem::Tema {
                escuro: b[1] != 0,
                escala: match u16::from_le_bytes([b[2], b[3]]) {
                    0 => 100,
                    e => e,
                },
                tela: (
                    u16::from_le_bytes([b[4], b[5]]),
                    u16::from_le_bytes([b[6], b[7]]),
                ),
                destaque: b[8],
            },
            33 => Mensagem::PedirResolucao {
                id: palavra(b, 4),
                saida: b[1],
                largura: palavra(b, 8),
                altura: palavra(b, 12),
            },
            32 => Mensagem::Preferencia {
                id: palavra(b, 4),
                chave: b[1],
                valor: b[2],
            },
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
