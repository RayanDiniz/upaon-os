//! O combinado entre o núcleo do Upaon e os programas: números das
//! chamadas de sistema, códigos de erro e o mapa da memória de um processo.
//!
//! O núcleo e a `libupaon` usam este mesmo pacote, então os dois lados
//! nunca discordam de um número. A descrição de cada chamada está em
//! `docs/09-processos.md` e `docs/10-arquivos-e-shell.md`.

#![no_std]

/// Números das chamadas de sistema.
///
/// Como chamar: no ARM, `svc #0` com o número em `x8` e os argumentos em
/// `x0` a `x5`; no x86_64, `syscall` com o número em `rax` e os argumentos
/// em `rdi`, `rsi`, `rdx`, `r10`, `r8` e `r9`. A resposta volta em `x0` ou
/// `rax`: zero ou mais é sucesso, negativo é um dos códigos de `erro`.
pub mod chamada {
    /// `sair(codigo)`: termina o processo. Não volta.
    pub const SAIR: usize = 0;
    /// `escrever(descritor, endereco, tamanho)`: escreve bytes. Devolve
    /// quantos escreveu.
    pub const ESCREVER: usize = 1;
    /// `meu_pid()`: número do processo.
    pub const MEU_PID: usize = 2;
    /// `dormir(milissegundos)`: para o processo por pelo menos esse tempo.
    pub const DORMIR: usize = 3;
    /// `tempo()`: milissegundos desde que o aparelho ligou.
    pub const TEMPO: usize = 4;
    /// `info_sistema(endereco, tamanho)`: escreve "Upaon <versão>
    /// (<arquitetura>)" no espaço indicado. Devolve quantos bytes escreveu.
    pub const INFO_SISTEMA: usize = 5;
    /// `ceder()`: passa a vez para o próximo processo.
    pub const CEDER: usize = 6;
    /// `abrir(caminho, tamanho_caminho, modo)`: abre um arquivo, uma pasta
    /// ou um dispositivo. `modo` junta os bits de `crate::modo`. Devolve o
    /// descritor.
    pub const ABRIR: usize = 7;
    /// `ler(descritor, endereco, tamanho)`: lê até `tamanho` bytes. Devolve
    /// quantos leu; 0 é o fim. Do console e de um canal, espera chegar algo.
    pub const LER: usize = 8;
    /// `fechar(descritor)`.
    pub const FECHAR: usize = 9;
    /// `posicionar(descritor, deslocamento, de_onde)`: muda onde a próxima
    /// leitura ou escrita acontece. `de_onde`: 0 = início, 1 = posição
    /// atual, 2 = fim. Devolve a posição nova.
    pub const POSICIONAR: usize = 10;
    /// `info_arquivo(caminho, tamanho_caminho, info)`: preenche um
    /// `InfoArquivo` no endereço `info` (tipo, tamanho, permissões, dono e
    /// grupo).
    pub const INFO_ARQUIVO: usize = 11;
    /// `listar_pasta(caminho, tamanho_caminho, endereco, tamanho)`: escreve
    /// as entradas da pasta, cada uma como um byte de tipo (`crate::tipo`)
    /// seguido do nome e de um byte zero. Devolve quantos bytes escreveu,
    /// ou, se não couber, `erro::ESPACO_PEQUENO`.
    pub const LISTAR_PASTA: usize = 12;
    /// `criar_pasta(caminho, tamanho_caminho)`.
    pub const CRIAR_PASTA: usize = 13;
    /// `remover(caminho, tamanho_caminho)`: remove um arquivo ou uma pasta
    /// vazia.
    pub const REMOVER: usize = 14;
    /// `renomear(de, tamanho_de, para, tamanho_para)`: dentro do mesmo
    /// sistema de arquivos.
    pub const RENOMEAR: usize = 15;
    /// `criar_processo(caminho, tamanho_caminho, argumentos, tamanho,
    /// descritores)`: roda um programa num processo novo. Os argumentos vão
    /// separados por bytes zero (o primeiro é o nome do programa).
    /// `descritores` aponta para três `i64` com os descritores deste
    /// processo que viram a entrada, a saída e os erros do novo (-1 = o
    /// mesmo número deste). Devolve o pid.
    pub const CRIAR_PROCESSO: usize = 16;
    /// `esperar(pid, resultado, sem_bloquear)`: espera um processo filho
    /// terminar (pid 0 = qualquer filho) e escreve o código de saída no
    /// `i64` em `resultado`. Devolve o pid; com `sem_bloquear` e nenhum
    /// filho terminado, devolve 0.
    pub const ESPERAR: usize = 17;
    /// `matar(pid)`: encerra um processo.
    pub const MATAR: usize = 18;
    /// `criar_canal(descritores)`: cria um canal (pipe) e escreve dois
    /// `i64` em `descritores`: a ponta de leitura e a de escrita.
    pub const CRIAR_CANAL: usize = 19;
    /// `duplicar(de, para)`: faz o descritor `para` apontar para o mesmo que
    /// `de` (fechando o que `para` tinha). Devolve `para`.
    pub const DUPLICAR: usize = 20;
    /// `mudar_pasta(caminho, tamanho_caminho)`: muda a pasta atual.
    pub const MUDAR_PASTA: usize = 21;
    /// `pasta_atual(endereco, tamanho)`: escreve o caminho da pasta atual.
    pub const PASTA_ATUAL: usize = 22;
    /// `mapear(tamanho)`: reserva memória nova e zerada para o processo.
    /// Devolve o endereço.
    pub const MAPEAR: usize = 23;
    /// `desligar()`: desliga o aparelho.
    pub const DESLIGAR: usize = 24;
    /// `reiniciar()`: reinicia o aparelho.
    pub const REINICIAR: usize = 25;
    /// `montar(origem, tamanho_origem, pasta, tamanho_pasta)`: monta o
    /// `ext2` de um disco numa pasta. `origem` é o nome do disco
    /// (`disco1`), `rotulo=<nome do volume>` ou, desde a Etapa 8, uma pasta
    /// (caminho absoluto) de um disco já montado, que passa a aparecer
    /// também em `pasta` (como o `mount --bind`). Só a raiz.
    pub const MONTAR: usize = 26;
    /// `desmontar(pasta, tamanho_pasta)`.
    pub const DESMONTAR: usize = 27;
    /// `modo_console(modo, descritor)`: muda o console. `modo` 1 = cru: o
    /// console entrega cada tecla na hora, sem mostrar e sem esperar o
    /// Enter (para editores); 2 = sem eco: por linha, mas sem mostrar o que
    /// se digita (para senhas); 0 volta ao normal. Volta sozinho ao normal
    /// quando o processo termina. Se o `descritor` não for o console (por
    /// exemplo, uma conexão do `ponte shell`), dá `NAO_SUPORTADO` e não
    /// muda nada.
    pub const MODO_CONSOLE: usize = 28;
    /// `configurar_rede(interface, tamanho_interface, modo, endereco,
    /// rota_e_dns)`: muda como a interface (`rede0`) pega o endereço.
    /// `modo`: 0 = desligada, 1 = DHCP, 2 = fixo. No modo fixo, `endereco`
    /// é o IPv4 nos 32 bits de baixo e o tamanho da máscara (0 a 32) nos 8
    /// bits seguintes; `rota_e_dns` tem a rota nos 32 bits de baixo e o
    /// servidor de DNS nos 32 de cima (0 = nenhum). Os endereços
    /// IPv4 vão como número, com o primeiro byte no mais alto: 10.0.2.15 é
    /// 0x0a00020f.
    pub const CONFIGURAR_REDE: usize = 29;
    /// `conectar(ip, porta)`: abre uma conexão TCP e espera ela ficar
    /// pronta (até 10 segundos). Devolve um descritor: `ler` e `escrever`
    /// conversam com o outro lado, e `fechar` encerra a conexão.
    pub const CONECTAR: usize = 30;
    /// `escutar(porta)`: espera conexões TCP na porta. Devolve um
    /// descritor para `aceitar`.
    pub const ESCUTAR: usize = 31;
    /// `aceitar(descritor, origem)`: espera chegar uma conexão na porta de
    /// `escutar` e devolve o descritor dela. Se `origem` não for zero,
    /// escreve ali o IPv4 (`u32`) e a porta (`u32`) de quem conectou.
    pub const ACEITAR: usize = 32;
    /// `ping(ip, espera_ms)`: manda um eco ICMP e espera a resposta.
    /// Devolve quantos milissegundos ela levou (com a precisão do tique,
    /// 10 ms).
    pub const PING: usize = 33;
    /// `resolver(nome, tamanho_nome)`: procura o IPv4 de um nome no DNS
    /// (até 5 segundos). Um nome que já é um IPv4 escrito (`10.0.2.2`) volta
    /// direto.
    pub const RESOLVER: usize = 34;
    /// `quem_sou(destino)`: escreve uma `Identidade` (o usuário, o usuário
    /// efetivo, o grupo e os grupos do processo).
    pub const QUEM_SOU: usize = 35;
    /// `trocar_usuario(uid, gid, grupos, quantos)`: o processo passa a ser
    /// do usuário `uid`, com o grupo `gid` e os grupos extras (uma lista de
    /// `u32`). Só para quem é raiz (usuário efetivo 0); quem troca para
    /// outro usuário não volta a ser raiz.
    pub const TROCAR_USUARIO: usize = 36;
    /// `mudar_permissoes(caminho, tamanho, modo)`: muda as permissões
    /// (`chmod`). Só o dono ou a raiz.
    pub const MUDAR_PERMISSOES: usize = 37;
    /// `mudar_dono(caminho, tamanho, uid, gid)`: muda o dono e o grupo
    /// (`chown`). Só a raiz. `u32::MAX` deixa como está.
    pub const MUDAR_DONO: usize = 38;
    /// `aleatorio(endereco, tamanho)`: enche o espaço (até 256 bytes) com
    /// bytes sorteados. Desde a Etapa 9, vêm de um ChaCha20 semeado pela
    /// fonte de entropia do aparelho (virtio-rng) e servem para chaves.
    pub const ALEATORIO: usize = 39;
    /// `ligar(de, tamanho_de, para, tamanho_para)`: cria `para` como outro
    /// nome do arquivo `de` (o `ln` sem `-s`). Os dois no mesmo disco; quem
    /// pede precisa ser o dono de `de` (ou a raiz) e poder criar na pasta
    /// de `para`. É assim que o `upa` monta as gerações sem copiar.
    pub const LIGAR: usize = 40;
    /// `relogio()`: os segundos desde 1/1/1970 (UTC), do relógio do
    /// aparelho; 0 se ele não tem relógio.
    pub const RELOGIO: usize = 41;
    /// `abrir_tela(destino)`: dá a tela inteira ao processo, que passa a
    /// desenhar nela direto (o compositor `vitral`). Mapeia a memória da
    /// tela no processo e escreve um `InfoTela` em `destino`. Só a raiz, e
    /// um processo por vez; o console do núcleo para de desenhar até o
    /// processo terminar.
    pub const ABRIR_TELA: usize = 42;
    /// `trocar_quadro(x, y, largura, altura)`: manda para a tela o que o
    /// dono dela desenhou nesse retângulo. Com o virtio-gpu, é o que faz o
    /// desenho aparecer; com a tela simples do firmware, não faz nada.
    pub const TROCAR_QUADRO: usize = 43;
    /// `ler_eventos(destino, quantos, espera_ms)`: tira até `quantos`
    /// `EventoBruto` do toque, do mouse e do teclado. Espera até
    /// `espera_ms` se não houver nenhum; devolve quantos vieram (0 se o
    /// tempo acabou). O primeiro processo que chama passa a ser o dono dos
    /// eventos (o serviço `entrada`), e o teclado deixa de ir para o
    /// console até ele terminar. Só a raiz.
    pub const LER_EVENTOS: usize = 44;
    /// `compartilhar(nome, tamanho_nome, tamanho, convidado)`: memória
    /// compartilhada com nome. Se o nome não existe, cria `tamanho` bytes
    /// zerados, de quem pediu e do usuário `convidado` (`u64::MAX`:
    /// ninguém mais). Se existe, mapeia a mesma memória (quem pede precisa
    /// ser o dono, o convidado ou a raiz). Devolve o endereço. É como o
    /// `vitral` e os apps dividem a imagem de cada janela.
    pub const COMPARTILHAR: usize = 45;
    /// `desmapear(endereco)`: tira do processo um mapa de `compartilhar`
    /// (ou da tela) que começa em `endereco`. A memória compartilhada volta
    /// para a memória livre quando ninguém mais a usa. Etapa 12: as janelas
    /// que mudam de tamanho trocam de memória.
    pub const DESMAPEAR: usize = 46;
    /// `criar_como(caminho, tamanho_caminho, argumentos, tamanho, pedido)`:
    /// como `criar_processo`, mas o processo novo roda com o usuário de
    /// `pedido` (um `PedidoCriar`). Só a raiz. Etapa 12: a área de trabalho
    /// roda os apps com a conta de quem entrou.
    pub const CRIAR_COMO: usize = 47;
    /// `modos_tela(destino, quantos)`: escreve em `destino` até `quantos`
    /// resoluções que a tela aceita, cada uma dois `u32` (largura e
    /// altura), e devolve quantas são. O bit 31 da resposta diz que a troca
    /// vale na hora (`mudar_tela`); sem ele, vale no próximo boot, pelo
    /// gerenciador de boot. Etapa 12e.
    pub const MODOS_TELA: usize = 48;
    /// `mudar_tela(largura, altura)`: troca a resolução na hora (só o dono
    /// da tela). Depois, o dono pega a tela de novo com `abrir_tela`, que
    /// diz o tamanho novo. `NAO_SUPORTADO` quando a placa só troca no boot.
    pub const MUDAR_TELA: usize = 49;
    /// `saidas_tela(destino, quantas)`: escreve em `destino` até `quantas`
    /// saídas de vídeo (monitores), cada uma um [`SaidaTela`], e devolve
    /// quantas são. Etapa 12e.
    pub const SAIDAS_TELA: usize = 50;
    /// `arrumar_tela(origem, quantas)`: liga, desliga e muda o tamanho das
    /// saídas de vídeo (só o dono da tela): `origem` tem um par de `u32`
    /// (largura e altura, 0 e 0 para desligar) por saída, na ordem. Os
    /// monitores ficam lado a lado, numa tela só; pegue a tela de novo com
    /// `abrir_tela`. Etapa 12e.
    pub const ARRUMAR_TELA: usize = 51;
    /// `energia(pedido, valor)`: o botão de energia, a tela e a bateria
    /// (Etapa 13). Os pedidos estão em [`crate::energia`].
    pub const ENERGIA: usize = 52;
    /// `dar_acessos(pid, acessos)`: troca os acessos (os bits de
    /// [`crate::acesso`]) de um filho deste processo e dos processos que ele
    /// criou. Só a raiz, só para os próprios filhos, e nunca mais do que
    /// este processo tem. O `vitral` dá e tira a internet de um app quando
    /// a pessoa responde ao pedido ou muda nas Configurações (Etapa 15).
    pub const DAR_ACESSOS: usize = 53;
}

/// Os acessos de um processo (Etapa 15): o que um app de fora (um programa
/// com a marca [`permissao::APP`]) só usa com o sim da pessoa. Os outros
/// programas herdam os acessos de quem os criou, e o sistema começa com
/// todos.
pub mod acesso {
    /// A internet: `conectar`, `escutar`, `ping` e `resolver`.
    pub const REDE: u32 = 1;
    pub const TODOS: u32 = u32::MAX;
}

/// Os pedidos da chamada `energia`.
pub mod energia {
    /// O dono da tela pega o botão de energia: cada aperto vira a tecla 116
    /// (`KEY_POWER`) na fila dos eventos, em vez de desligar.
    pub const PEGAR_BOTAO: usize = 1;
    /// Apaga (`valor` 0) ou acende (1) a tela; só o dono dela.
    pub const TELA: usize = 2;
    /// A bateria: a carga de 0 a 100 nos bits 0 a 7 e o bit 8 ligado se
    /// está carregando. `NAO_SUPORTADO` sem bateria.
    pub const BATERIA: usize = 3;
    /// O bit de "carregando" na resposta de `BATERIA`.
    pub const CARREGANDO: usize = 1 << 8;
}

/// Uma saída de vídeo, como `saidas_tela` escreve: onde ela fica na tela
/// (`x`, `y`), o tamanho em uso (0 quando desligada), o tamanho que o
/// monitor prefere (0 quando não diz) e se há monitor nela (`detectada`,
/// 1 ou 0).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SaidaTela {
    pub x: u32,
    pub y: u32,
    pub largura: u32,
    pub altura: u32,
    pub preferida_largura: u32,
    pub preferida_altura: u32,
    pub detectada: u32,
    pub reservado: u32,
}

/// O bit da resposta de `modos_tela` que diz que a troca vale na hora.
pub const MODOS_NA_HORA: usize = 1 << 31;

/// O que `criar_como` lê: os descritores (como em `criar_processo`), o
/// usuário do processo novo e, num app de fora ([`permissao::APP`]), os
/// acessos que ele recebe ([`acesso`], sem passar dos de quem cria).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct PedidoCriar {
    pub descritores: [i64; 3],
    pub uid: u32,
    pub gid: u32,
    pub quantos_grupos: u32,
    pub grupos: [u32; usuario::MAXIMO_GRUPOS],
    pub acessos: u32,
}

/// O que `abrir_tela` escreve.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct InfoTela {
    /// Onde a memória da tela ficou no processo.
    pub endereco: u64,
    pub largura: u32,
    pub altura: u32,
    /// Bytes de uma linha de pontos para a próxima.
    pub passo: u32,
    /// Onde cada cor fica no ponto de 32 bits (em bits).
    pub deslocamento_r: u8,
    pub deslocamento_g: u8,
    pub deslocamento_b: u8,
    pub _reservado: u8,
}

/// Um evento cru do toque, do mouse ou do teclado, como o dispositivo
/// mandou (os códigos do `evdev` do Linux, que o virtio-input usa). O
/// serviço `entrada` traduz para os eventos comuns dos apps.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct EventoBruto {
    /// `evento::SINCRONIA`, `TECLA`, `RELATIVO` ou `ABSOLUTO`.
    pub tipo: u16,
    pub codigo: u16,
    /// Tecla: 1 apertada, 0 solta, 2 repetindo. Relativo: quanto o mouse
    /// andou, em pontos (y cresce para baixo). Absoluto: de 0 a
    /// `evento::MAXIMO_ABSOLUTO`, qualquer que seja o aparelho.
    pub valor: i32,
}

/// Tipos e códigos de `EventoBruto`.
pub mod evento {
    /// Fim de um grupo de eventos que acontecem juntos.
    pub const SINCRONIA: u16 = 0;
    pub const TECLA: u16 = 1;
    /// O mouse andou (os eixos são os mesmos de `ABSOLUTO`).
    pub const RELATIVO: u16 = 2;
    pub const ABSOLUTO: u16 = 3;
    /// Eixos de `RELATIVO` e `ABSOLUTO`.
    pub const EIXO_X: u16 = 0;
    pub const EIXO_Y: u16 = 1;
    /// O botão do toque ou do mouse (`BTN_LEFT` e `BTN_TOUCH`).
    pub const BOTAO_ESQUERDO: u16 = 0x110;
    pub const BOTAO_TOQUE: u16 = 0x14a;
    /// O toque com vários dedos (Etapa 12): qual dedo os próximos eventos
    /// descrevem, o número do dedo (-1 = saiu) e a posição dele.
    pub const DEDO: u16 = 0x2f;
    pub const DEDO_X: u16 = 0x35;
    pub const DEDO_Y: u16 = 0x36;
    pub const DEDO_NUMERO: u16 = 0x39;
    /// A caneta (Etapa 14): a pressão da ponta, de 0 a `MAXIMO_PRESSAO`
    /// (`ABS_PRESSURE`), a caneta perto da tela (`BTN_TOOL_PEN`) e o botão
    /// do lado dela (`BTN_STYLUS`). A ponta na tela vem como `BOTAO_TOQUE`.
    pub const PRESSAO: u16 = 0x18;
    pub const FERRAMENTA_CANETA: u16 = 0x140;
    pub const BOTAO_CANETA: u16 = 0x14b;
    pub const MAXIMO_PRESSAO: i32 = 255;
    /// O núcleo leva toda posição para de 0 a este valor.
    pub const MAXIMO_ABSOLUTO: i32 = 32767;
}

/// Bits das permissões de um arquivo (`InfoArquivo::modo`), como no Unix:
/// ler, escrever e executar para o dono, o grupo e os outros.
pub mod permissao {
    pub const DONO_LER: u32 = 0o400;
    pub const DONO_ESCREVER: u32 = 0o200;
    pub const DONO_EXECUTAR: u32 = 0o100;
    pub const GRUPO_LER: u32 = 0o040;
    pub const GRUPO_ESCREVER: u32 = 0o020;
    pub const GRUPO_EXECUTAR: u32 = 0o010;
    pub const OUTROS_LER: u32 = 0o004;
    pub const OUTROS_ESCREVER: u32 = 0o002;
    pub const OUTROS_EXECUTAR: u32 = 0o001;
    /// Num programa da raiz, roda com o usuário efetivo raiz (o `elevar`).
    pub const COMO_DONO: u32 = 0o4000;
    /// Um app de fora (Etapa 15): roda só com os acessos que a pessoa deu
    /// (os bits de [`crate::acesso`] que `criar_como` pede; nenhum pelo
    /// `criar_processo`). Os apps de desenvolvedor sempre têm esta marca.
    pub const APP: u32 = 0o2000;
    /// Os bits que `mudar_permissoes` aceita.
    pub const TODAS: u32 = 0o6777;
}

/// Usuários e grupos que o núcleo conhece pelo número.
pub mod usuario {
    /// A raiz, o administrador.
    pub const RAIZ: u32 = 0;
    /// O grupo `admin`: pode desligar e reiniciar o aparelho e, pelo
    /// `/config/elevar.toml` padrão, usar o `elevar`.
    pub const GRUPO_ADMIN: u32 = 10;
    /// Quantos grupos extras um processo pode ter.
    pub const MAXIMO_GRUPOS: usize = 16;
}

/// O que `quem_sou` escreve.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Identidade {
    /// Quem abriu a sessão.
    pub uid: u32,
    /// Com quem as permissões são conferidas (raiz num programa com
    /// `COMO_DONO`, como o `elevar`).
    pub uid_efetivo: u32,
    pub gid: u32,
    pub quantos_grupos: u32,
    pub grupos: [u32; usuario::MAXIMO_GRUPOS],
}

/// Bits do `modo` de `abrir`.
pub mod modo {
    pub const LER: usize = 1;
    pub const ESCREVER: usize = 2;
    /// Cria o arquivo se não existir.
    pub const CRIAR: usize = 4;
    /// Apaga o conteúdo ao abrir.
    pub const TRUNCAR: usize = 8;
    /// Toda escrita vai para o fim.
    pub const ACRESCENTAR: usize = 16;
}

/// Tipos de entrada de pasta e de `InfoArquivo`.
pub mod tipo {
    pub const ARQUIVO: u8 = b'a';
    pub const PASTA: u8 = b'p';
    pub const DISPOSITIVO: u8 = b'd';
}

/// O que `info_arquivo` escreve.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct InfoArquivo {
    /// Um dos valores de `tipo`.
    pub tipo: u64,
    pub tamanho: u64,
    /// Os bits de `permissao`.
    pub modo: u32,
    pub dono: u32,
    pub grupo: u32,
    pub _reservado: u32,
}

/// Códigos de erro das chamadas (sempre negativos).
pub mod erro {
    /// O número da chamada não existe.
    pub const CHAMADA_DESCONHECIDA: isize = -1;
    /// O endereço passado não é do processo ou não permite o acesso pedido.
    pub const ENDERECO_INVALIDO: isize = -2;
    /// O descritor não existe ou não permite a operação.
    pub const DESCRITOR_INVALIDO: isize = -3;
    /// O arquivo ou a pasta não existe.
    pub const NAO_ENCONTRADO: isize = -4;
    /// Já existe algo com esse nome.
    pub const JA_EXISTE: isize = -5;
    /// Era para ser uma pasta e não é.
    pub const NAO_E_PASTA: isize = -6;
    /// É uma pasta, e a operação é de arquivo.
    pub const E_PASTA: isize = -7;
    /// A pasta não está vazia.
    pub const PASTA_NAO_VAZIA: isize = -8;
    /// Esse sistema de arquivos não deixa escrever.
    pub const SO_LEITURA: isize = -9;
    /// O espaço passado é pequeno demais para a resposta.
    pub const ESPACO_PEQUENO: isize = -10;
    /// Ninguém mais lê deste canal.
    pub const CANAL_FECHADO: isize = -11;
    /// Não existe processo com esse número, ou não é filho de quem pediu.
    pub const PROCESSO_INVALIDO: isize = -12;
    /// O arquivo não é um programa que o núcleo saiba rodar.
    pub const NAO_EXECUTAVEL: isize = -13;
    /// Faltou memória.
    pub const SEM_MEMORIA: isize = -14;
    /// Argumento fora do que a chamada aceita.
    pub const ARGUMENTO_INVALIDO: isize = -15;
    /// O núcleo não sabe fazer isso (por exemplo, um disco com um sistema
    /// de arquivos que ele não lê).
    pub const NAO_SUPORTADO: isize = -16;
    /// O disco está cheio (ou o arquivo passou do tamanho que o sistema de
    /// arquivos aceita).
    pub const SEM_ESPACO: isize = -17;
    /// Não há rede: sem placa, sem endereço ou sem servidor de DNS.
    pub const SEM_REDE: isize = -18;
    /// O outro lado recusou a conexão.
    pub const RECUSADO: isize = -19;
    /// Passou o tempo de espera sem resposta.
    pub const TEMPO_ESGOTADO: isize = -20;
    /// O usuário do processo não tem permissão para isso.
    pub const SEM_PERMISSAO: isize = -21;
    /// Está em uso (um disco com partições montadas, por exemplo).
    pub const OCUPADO: isize = -22;
}

/// Descritores que todo processo já tem ao nascer.
pub mod descritor {
    pub const ENTRADA: usize = 0;
    pub const SAIDA: usize = 1;
    pub const ERROS: usize = 2;
}

/// Ao entrar no programa, o primeiro argumento da função de entrada (`x0`
/// ou `rdi`) é o endereço dos argumentos, separados por bytes zero, e o
/// segundo (`x1` ou `rsi`) é o tamanho deles.
///
/// Mapa da metade baixa do espaço de endereços, que é de cada processo.
pub mod memoria {
    /// A primeira página fica sempre vazia, para pegar ponteiros nulos.
    pub const MENOR_ENDERECO: u64 = 0x1000;
    /// Onde os programas são carregados (o mesmo dos scripts do linker
    /// em `libs/libupaon`).
    pub const INICIO_PROGRAMA: u64 = 0x40_0000;
    /// Topo da pilha do processo; ela cresce para baixo.
    pub const TOPO_PILHA: u64 = 0x0000_7fff_ffff_0000;
    pub const TAMANHO_PILHA: u64 = 64 * 1024;
    /// Onde começa a memória pedida com `mapear` (o heap dos programas).
    pub const INICIO_MAPAS: u64 = 0x0000_1000_0000_0000;
    /// Até onde a memória de `mapear` pode crescer.
    pub const FIM_MAPAS: u64 = 0x0000_7000_0000_0000;
    /// Tamanho máximo dos argumentos de `criar_processo`.
    pub const MAXIMO_ARGUMENTOS: usize = 4096;
    /// Primeiro endereço que já não é do processo (início da metade alta).
    pub const FIM_USUARIO: u64 = 0x0000_8000_0000_0000;
}
