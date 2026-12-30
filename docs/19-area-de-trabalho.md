# 19. Área de trabalho

A Etapa 12 transforma o `vitral` numa área de trabalho de computador.

A parte 1 traz:

- janelas que se movem, mudam de tamanho, maximizam, minimizam e fecham;
- a barra de tarefas com o menu Início, um botão por janela e o relógio;
- atalhos de teclado;
- o app `terminal`, com o shell `mare` numa janela.

A parte 2 traz:

- a área de trabalho abrindo sozinha no boot, na tela de entrada (usuário e senha);
- os apps rodando com a conta de quem entrou;
- "Sair" voltando à tela de entrada, e "Desligar" no menu e na tela de entrada.

A parte 3 traz a tela de toque de vários dedos: a pinça muda o tamanho das janelas.

Tudo funciona com o mouse, com o teclado e com o toque (a tela de toque ou o tablet), porque o `vitral` recebe os três do mesmo jeito.

```
┌──────────────────────────────────────────────────────────────┐
│  ┌ Terminal ──────────── _ □ × ┐                            │
│  │ upaon:/usuarios/upaon$ ...  │   ┌ Calculadora ── _ □ × ┐  │
│  │                             │   │                      │  │
│  └─────────────────────────────┘   │      (o app)         │  │
│                                    └──────────────────────┘◢ │
├──────────────────────────────────────────────────────────────┤
│ Upaon.  │ Terminal │ Calculadora │                 16:21 UTC │
└──────────────────────────────────────────────────────────────┘
```

## 19.1 Como usar

Ao ligar, o Upaon mostra a tela de entrada. Entre com o usuário e a senha (na imagem de teste, `upaon` e `upaon`): Tab ou um toque troca de campo, e Enter ou o botão Entrar entra. Com a área de trabalho aberta:

| Para | Mouse ou toque | Teclado |
|---|---|---|
| Abrir um app | Botão "Upaon." da barra, depois o app no menu | Ctrl+Esc, as setas e Enter; ou a busca |
| Buscar apps, janelas e ações | | Super (a tecla do Windows) sozinha ou Super+Espaço, digitar, as setas e Enter |
| Soltar a janela do trilho e prender de volta | Botão □ numa janela flutuante a devolve ao trilho | Super+F |
| Ir para uma janela | Tocar nela ou no botão dela na barra | Alt+Tab, ou Super+← e Super+→ |
| Mover | Arrastar a barra de título até onde ela deve cair | Super+Shift+← e Super+Shift+→ |
| Mudar o tamanho (1/3, 1/2, 2/3, a tela inteira) | Arrastar o canto de baixo à direita, ou pinçar a janela com dois dedos | Super+R (Super+Shift+R volta) |
| Dividir a tela entre as últimas colunas | | Super+2 e Super+3 |
| Trocar de ilha | Os números das ilhas na barra; o "+" abre uma nova | Super+PgUp e Super+PgDn |
| Levar a janela para outra ilha | Arrastar a barra de título até o número da ilha, ou até o alto da tela (uma ilha nova) | Super+Shift+PgUp e Super+Shift+PgDn |
| Tela inteira e voltar | Botão □ ou dois toques na barra de título | |
| Minimizar | Botão _ ou tocar no botão dela na barra, com ela na frente | |
| Fechar | Botão × | Alt+F4 |
| Sair (voltar à tela de entrada) | Menu Início, "Sair" | Ctrl+Esc, seta para cima, Enter |
| Desligar | Menu Início, "Desligar", ou o botão Desligar da tela de entrada | |

Esc com o menu aberto fecha o menu. Fora dele, Esc vai para o app em foco, como as outras teclas.

Ao sair ou desligar, o `vitral` pede para cada app fechar, espera meio segundo e encerra os que ainda não saíram.

O login do console continua na serial e no `ponte shell`. Pelo shell, `elevar vitral calculadora` ainda abre uma área de trabalho sem a tela de entrada, mas só quando a do boot não está na tela (num aparelho em que ela não abriu).

## 19.2 O gerenciador de janelas

O `vitral` agora desenha numa cópia da tela (o quadro de trás) e só manda para a tela o retângulo que mudou. Para cada retângulo, ele desenha de baixo para cima:

1. o fundo;
2. as janelas, da que está mais atrás para a da frente (moldura, barra de título com o nome e os três botões, e o conteúdo que o app desenhou na memória compartilhada);
3. a barra de tarefas;
4. o menu Início, quando aberto;
5. a seta do mouse.

A janela da frente é a que tem o foco: as teclas vão para ela, e a barra de título fica mais clara.

**As Ilhas e o Trilho** (Etapa 12b, [documento 21](21-ilhas-e-trilho.md)). As janelas não se sobrepõem. Cada **ilha** é uma área de trabalho para um assunto, com um número e uma cor; a barra mostra um botão para cada uma, e o da ilha de agora fica na cor dela. Dentro da ilha, as janelas ficam lado a lado no **trilho**, em colunas de 1/3, 1/2, 2/3 ou a tela inteira. O trilho pode ser mais largo que a tela: ele rola sozinho para mostrar a coluna em foco. Uma coluna pode ter duas janelas, uma em cima da outra.

- **Abrir.** A janela nova entra como coluna logo à direita da janela em foco, no tamanho fixo mais perto do que o app pede no catálogo (a calculadora pede 440 pontos e fica com 1/3; o terminal pede 720 e fica com 1/2). O trilho rola até ela e mostra junto as colunas de antes que couberem: com duas ou três janelas, elas ficam lado a lado sem ninguém mexer no tamanho.
- **Mover.** Arrastar a barra de título (depois de 8 pontos, para um toque tremido não mover nada) mostra um contorno onde a janela vai cair: na metade de cima ou de baixo de uma coluna, ela fica em cima ou embaixo da janela de lá; perto da borda esquerda ou direita, vira uma coluna antes ou depois; no número de uma ilha na barra, vai para lá; no alto da tela, vai para uma ilha nova. A tela vai junto com a janela.
- **Mudar o tamanho.** O canto de baixo à direita e a pinça mostram o contorno do tamanho fixo escolhido, e, ao soltar, a coluna fica com ele. Na pinça, afastar os dedos passa para o tamanho maior, e aproximar, para o menor. Ao mudar de tamanho, o `vitral` cria uma memória compartilhada nova e manda ao app uma mensagem `Janela` com o nome dela e o tamanho.
- **Tela inteira.** O botão □, ou dois toques no título em menos de 400 ms, põe a coluna na tela inteira, e o mesmo volta ao tamanho de antes.
- **Minimizar** tira a coluna do trilho até a janela voltar pelo botão dela na barra; as outras colunas fecham o espaço.
- **O foco** tem um traço na cor da ilha em cima da barra de título, além da barra mais clara, para não depender só de uma cor.
- Uma ilha que fica vazia some quando a pessoa vai para outra, e as que sobram são numeradas de novo.

**A camada flutuante.** Por cima do trilho ficam as janelas pequenas ou passageiras. Super+F leva a janela em foco do trilho para a camada flutuante (no meio da tela) e de volta, à direita das colunas da ilha. Uma janela flutuante se move arrastando a barra de título e muda de tamanho pelo canto, livremente, com no mínimo 220 x 140 pontos; o botão □ a devolve ao trilho. Ela é da ilha em que abriu e fica presa à janela que estava em foco quando ela abriu: quando essa janela vai para outra ilha, a flutuante vai junto. Um app abre direto na camada flutuante com `flutuante = true` no catálogo; por enquanto, nenhum app de fábrica faz isso, e a calculadora continua no trilho.

**As animações** ficam no nível leve, o do desenho pelo processador: quando as janelas mudam de lugar sozinhas (uma coluna fecha, outra muda de tamanho, a ilha muda), elas deslizam do lugar velho para o novo em 200 ms, rápidas no começo e devagar no fim, sem escala nem desfoque; ao trocar de ilha, as janelas da ilha nova entram de baixo ou de cima. O toque e as teclas vão para o lugar novo desde o primeiro quadro. O relógio de quadros é o próprio `vitral`, rodando como `vitral --relogio`: ele manda uma batida a cada 16 ms só enquanto há animação, e dorme no resto do tempo. Se um quadro leva mais que 40 ms para montar, o `vitral` passa para o nível mínimo, com cortes diretos, até o fim da sessão. **Reduzir movimento** troca as animações por cortes diretos: liga pela busca ("Reduzir movimento: ligar") ou com `reduzir_movimento = true` em `/config/vitral/acessibilidade.toml`. O nível cheio, com escala e desfoque, vem com a GPU na Etapa 19.

**Os avisos** ficam presos à janela que os pediu: uma caixa no meio dela, na cor da ilha, com o texto e um botão OK. Enquanto o aviso está aberto, só aquela janela fica bloqueada: ela não recebe toques nem teclas, mas pode ser movida, trocada de ilha ou fechada, e o aviso vai junto; o resto da área de trabalho segue normal. Enter, Esc ou o OK fecham o aviso. Na calculadora, F1 mostra o aviso "Sobre". Os diálogos do sistema que cobrem a tela inteira (a senha do `elevar`, o desligar) e os diálogos com conteúdo próprio do app ficam para depois.

**As notificações** aparecem no canto de cima à direita, com o nome do app e o texto, por 5 segundos; as três mais novas ficam umas embaixo das outras. Um toque numa notificação leva ao app e a tira da tela. Na calculadora, Ctrl+C mostra "10 copiado" (com o número da tela).

**Copiar e colar.** A área de transferência fica no `vitral` e guarda um texto. Na calculadora, Ctrl+C copia o número da tela, e Ctrl+V cola o que estiver na área de transferência, como se fosse digitado (só os números e a vírgula). O texto copiado numa janela pode ser colado em qualquer outra, de qualquer ilha.

**Arrastar entre ilhas.** Um app pode começar a arrastar um texto no toque que está acontecendo na janela dele. O `vitral` mostra o texto numa caixa junto do dedo; passar com o dedo por um botão de ilha na barra mostra aquela ilha, e soltar numa janela entrega o texto a ela. Soltar no fundo, na barra ou na própria janela cancela. Na calculadora, arrastar o visor leva o número, e um número solto numa calculadora entra como se fosse digitado.

**A busca.** A tecla do sistema sozinha, ou Super+Espaço, abre uma caixa no meio da tela. O que se digita filtra os resultados em grupos fixos: as janelas abertas (com a ilha de cada uma), os apps do catálogo e as ações (Nova ilha, Reduzir movimento, Tema claro ou escuro, Sair e Desligar). A busca não liga para acentos nem maiúsculas, aceita uma letra errada, a mais ou a menos (`termnal` acha o Terminal) e entende os nomes do Linux, como o shell (`bash` e `shell` acham o Terminal, `shutdown` acha Desligar). As setas escolhem, Enter abre, Esc fecha, e um toque num resultado também abre. Os arquivos, as configurações e os comandos entram na busca com o serviço de índice do `farol`.

Se um dedo já estava tocando o app quando o segundo chegou, o toque do primeiro é cancelado: o app recebe o fim fora da janela, onde nada acontece. Depois da pinça, o dedo que fica é ignorado até todos saírem.

**O menu Início** lê os apps de `/config/vitral/apps.toml`, na ordem do arquivo, e põe "Sair" no fim:

```toml
[[app]]
nome = "Terminal"
programa = "terminal"   # o programa em /sistema/atual/bin
largura = 720           # o tamanho da janela ao abrir, sem a barra de título
altura = 440
```

Sem esse arquivo, o menu mostra a Calculadora, o Terminal e as Configurações. A largura do catálogo escolhe o tamanho fixo da coluna; a altura é sempre a da área de trabalho.

Pela serial, o `vitral` conta o que acontece. Os testes leem essas linhas:

```
vitral: calculadora em 1,31 424x728
vitral: trilho da Ilha 1: calculadora 0+426, terminal 426+640
vitral: calculadora na coluna de 1/2
vitral: terminal levada para a Ilha 2
vitral: animação de 1 janela(s), 200 ms
vitral: terminal flutuante
vitral: busca: Terminal (Ilha 1)
vitral: terminal saiu
vitral: saindo da área de trabalho
```

Em "em", os números são a posição e o tamanho da área do app, sem a barra de título; o `vitral` escreve a linha sempre que a janela muda de lugar. Na linha do trilho, cada janela da ilha com o x da coluna na tela e a largura dela.

## 19.3 A tela de entrada e a sessão

O `farol` roda a área de trabalho como um serviço, `/config/farol/area-de-trabalho.toml`, com `vitral --sessao`. Num aparelho sem tela, o `vitral` avisa nos erros e termina sem erro, e o `farol` não tenta de novo.

A tela de entrada confere a senha como o `login`: em `/config/senhas`, que só a raiz lê. Cada senha errada faz esperar o dobro da anterior (1, 2, 4... até 30 segundos), e as entradas e as falhas vão para `/estado/diario/login.log`. Na primeira entrada, a pasta pessoal é criada.

Os apps da sessão rodam com a conta de quem entrou, começando na pasta pessoal. Para isso, o núcleo ganhou a chamada `criar_como` (número 47): como `criar_processo`, mas com o usuário, o grupo e os grupos extras do processo novo. Só a raiz pode usar. O `vitral` continua com a raiz, porque é dele a tela.

Pelo `elevar vitral`, os apps rodam com a conta de quem chamou o `elevar`.

Pela serial:

```
vitral: tela de entrada pronta; usuario=640,369 senha=640,447 entrar=640,519 desligar=1202,764
vitral: usuário ou senha errados
vitral: upaon entrou
vitral: sessão de upaon encerrada
vitral: desligando
```

## 19.4 Para os apps

**Avisos (Etapa 12b).** `janela.avisar("texto")` manda o texto ao `vitral` em pedaços de 20 bytes (a mensagem `Aviso`, código 22, com o último pedaço marcado), e o `vitral` mostra a caixa presa à janela. Quando a pessoa fecha, o app recebe `Evento::AvisoFechado` (a mensagem `AvisoFechado`, código 23). Enquanto o aviso está aberto, o app não recebe toques nem teclas.

**Notificações, copiar, colar e arrastar (Etapa 12b).** Os textos vão em pedaços de 20 bytes, como o do aviso (até 4 KiB), com `libtela::protocolo::pedacos_de_texto`:

| Na `Janela` | Mensagem | O que faz |
|---|---|---|
| `notificar(texto)` | `Notificar` (24) | Mostra uma notificação |
| `copiar(texto)` | `Copiar` (25) | Põe o texto na área de transferência |
| `pedir_colar()` | `PedirColar` (26), e a resposta `Colado` (27) | O texto chega como `Evento::Colado(texto)` (vazio se não havia nada) |
| `arrastar(texto)` | `Arrastar` (28) | Começa a arrastar o texto; o app não recebe mais esse toque |
| | `SoltoEm` (29) e `Soltar` (30) | O app onde o texto caiu recebe `Evento::Solto { texto, x, y }`, com o ponto na área dele |

**Mudança de tamanho.** Na `libtela`, `proximo_evento` agora devolve `Evento::Redimensionar { largura, altura }`. Antes de devolver, a `Janela` já trocou para a memória nova e soltou a antiga (com a chamada nova `desmapear`, número 46). O app só redesenha tudo no tamanho novo. A calculadora refaz o lugar das teclas e mantém a conta que estava na tela.

**Teclas.** `Evento::Tecla` ganhou `modificadores`, com os bits de `libtela::modificador` (`CTRL`, `ALT`, `SHIFT` e `SISTEMA`). Há teclas novas: `Tab`, `Sistema` (Super) e `F(1)` a `F(12)`. O serviço `entrada` acompanha Shift, Ctrl, Alt e Super apertados no teclado PS/2, USB e virtio.

**Dois dedos.** O núcleo passa os eventos de vários dedos do `virtio-multitouch` (os códigos `ABS_MT_SLOT`, `ABS_MT_TRACKING_ID` e `ABS_MT_POSITION_X/Y` do Linux, em `libs/abi` como `DEDO`, `DEDO_NUMERO`, `DEDO_X` e `DEDO_Y`), com as posições levadas para de 0 a 32767 como as outras. O serviço `entrada` acompanha dois dedos: um dedo vira `Toque`, como antes, e dois viram a mensagem nova `Pinca` (código 5), com o ponto entre eles e a distância. Os apps não recebem a pinça: ela é do `vitral`.

**Texto.** A mensagem nova `Texto` (código 20) leva até 28 bytes de texto de uma vez. Ela chega ao app como `Evento::Texto(bytes)`. Por enquanto só o terminal usa, para a saída do shell.

## 19.5 O terminal

O `terminal` roda o `mare` com a entrada e a saída em canais e mostra a saída numa grade de letras de 8 x 12 pontos. Ele entende as sequências de terminal mais comuns: cores (`m`), limpar a tela (`J`), mover o cursor (`H`) e limpar a linha (`K`).

A linha que se digita fica no próprio terminal: Backspace apaga, as setas para cima e para baixo voltam às linhas anteriores e Tab põe quatro espaços. No Enter, a linha vai para o shell. Ctrl+D numa linha vazia fecha a entrada do shell. Quando o shell termina (`exit`), a janela fecha.

O terminal roda com a conta de quem entrou, e `quem` mostra `upaon`, não a raiz. O `elevar` e o `senha` funcionam nele: quando um programa pede uma senha (com a sequência `ESC ] upaon;eco=0 BEL`, a mesma que o `ponte shell` entende), o terminal para de mostrar o que se digita, e a linha não vai para o histórico.

O Upaon ainda não tem uma chamada para esperar dois canais ao mesmo tempo. Por isso o terminal roda dois ajudantes, ele mesmo com outro argumento, que escrevem num canal só:

- `terminal --repassar` copia as mensagens do `vitral`;
- `terminal --texto` embrulha a saída do shell em mensagens `Texto`.

## 19.6 Testes

A partida 2b do `cargo xtask testar` agora faz, no QEMU com virtio-gpu e tablet:

1. confere a tela de entrada na tela, entra pelo toque com uma senha errada (recusada) e depois com a certa;
2. abre a calculadora pelo menu, com o teclado, e confere na tela a barra de tarefas, a barra de título da janela em foco e a tecla = vermelha;
3. faz 7+8 = 15 pelo toque e 8×7 = 56 pelas setas;
4. confere que a calculadora abriu numa coluna de 1/3 à esquerda, passa para 1/2 com Super+R e faz 2+2 = 4 no tamanho novo;
5. arrasta o canto de volta para perto de 1/3, confere o tamanho e faz 3×3 = 9 com as teclas no lugar novo;
6. abre o Terminal pelo menu Início, confere que ele entrou lado a lado com a calculadora, leva o terminal para a Ilha 2 com Super+Shift+PgDn e traz de volta pelo toque, arrastando a barra de título até o botão da Ilha 1; solta o terminal do trilho com Super+F, arrasta a janela flutuante, prende de volta, confere a animação do terminal entrando na Ilha 2, e acha a calculadora e o terminal pela busca ("calc" e "termnal"), onde também liga "Reduzir movimento"; depois digita `diz ola-do-terminal` e `quem` (que mostra `upaon`), confere que a senha pedida pelo `senha` não aparece e fecha com `exit`;
7. fecha a calculadora com Alt+F4 e sai pelo menu, com Ctrl+Esc, seta para cima e Enter;
8. confere que a tela de entrada voltou e que o login do console segue funcionando pela serial.

A partida 2i liga o QEMU com uma tela de toque de vários dedos (`virtio-multitouch-pci`) no lugar do tablet, nas duas arquiteturas. Ela faz 4+5 = 9 na calculadora com um dedo, pinça a janela afastando os dedos (a coluna passa para 1/2) e aproximando (volta a 1/3), abre o aviso da calculadora com F1, confere que o toque no 7 não chega à calculadora enquanto ele está aberto e que, fechado com Enter, a conta segue (9+1 = 10), copia o 10 com Ctrl+C (com a notificação "10 copiado", que some com um toque) e o cola com Ctrl+V (10+10 = 20), abre mais duas calculadoras e confere que as três ficam lado a lado no trilho (o marco da Etapa 12b), cola o 10 na calculadora nova (10+1 = 11), leva essa calculadora para a Ilha 2 e, da Ilha 1, arrasta o 20 do visor da primeira até o botão da Ilha 2 e o solta na calculadora de lá (20+1 = 21), e desliga com um toque no botão Desligar da tela de entrada.

As partidas 2c (PC com PS/2) e 2d e 2e (USB) entram pela tela de entrada com o teclado da máquina, usam a posição da janela e saem com Alt+F4 e o menu. A 2c desliga pelo botão Desligar da tela de entrada, com o mouse.

## 19.7 Ficou para as próximas partes

- Um teclado na tela, para entrar só com o toque (vem com a Edição Móvel, na Etapa 13).
- Trocar de usuário sem sair, e bloquear a tela.
- Telas de toque USB com vários dedos (hoje, o USB lê um dedo só).
- As fontes de verdade, os temas claro e escuro, a escala da interface, a troca de resolução e vários monitores: Etapa 12e ([documento 6](06-etapas.md)).
- Áudio HDA e USB.
- O notebook: touchpad, bateria e tampa pelo ACPI, brilho da tela.
- As outras partes da Etapa 12b ([documento 21](21-ilhas-e-trilho.md)): os diálogos com conteúdo próprio do app, presos à janela dele (o tipo de janela nas mensagens da `libtela`), os diálogos do sistema que cobrem a tela, a visão geral (Super+Tab), a mola das animações no que a pessoa arrasta, os arquivos e as configurações na busca, e rolar o trilho com Shift+roda e com dois dedos. Imagens e arquivos na área de transferência e no arrastar, e o histórico das notificações, também ficam para depois.
