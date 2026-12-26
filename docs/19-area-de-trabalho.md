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
| Abrir um app | Botão "Upaon." da barra, depois o app no menu | Super (a tecla do Windows) ou Ctrl+Esc, as setas e Enter |
| Trazer uma janela para a frente | Tocar nela ou no botão dela na barra | Alt+Tab |
| Mover | Arrastar a barra de título | |
| Mudar o tamanho | Arrastar o canto de baixo à direita, ou pinçar a janela com dois dedos | |
| Maximizar e voltar | Botão □ ou dois toques na barra de título | |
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

**Mover.** Enquanto o dedo arrasta a barra de título, a janela vai junto. Ela não sai inteira da tela: a barra de título fica sempre ao alcance.

**Pinçar.** Numa tela de toque de vários dedos, dois dedos na janela mudam o tamanho dela a partir do meio: afastar aumenta, aproximar diminui, na mesma proporção da distância entre os dedos. Como no canto, aparece só o contorno até os dedos saírem. Se um dedo já estava tocando o app quando o segundo chegou, o toque do primeiro é cancelado: o app recebe o fim fora da janela, onde nada acontece. Depois da pinça, o dedo que fica é ignorado até todos saírem.

**Mudar o tamanho.** Enquanto o dedo arrasta o canto, aparece só o contorno do tamanho novo, sem redesenhar o app a cada passo. Ao soltar, o `vitral` cria uma memória compartilhada nova e manda ao app uma mensagem `Janela` com o nome dela e o tamanho. A janela tem no mínimo 220 x 140 pontos.

**Maximizar** guarda o lugar e o tamanho de antes e faz a janela ocupar toda a área acima da barra. O mesmo botão, ou dois toques no título em menos de 400 ms, volta ao que era.

**O menu Início** lê os apps de `/config/vitral/apps.toml`, na ordem do arquivo, e põe "Sair" no fim:

```toml
[[app]]
nome = "Terminal"
programa = "terminal"   # o programa em /sistema/atual/bin
largura = 720           # o tamanho da janela ao abrir, sem a barra de título
altura = 440
```

Sem esse arquivo, o menu mostra a Calculadora e o Terminal. Cada janela nova abre um pouco abaixo e à direita da anterior.

Pela serial, o `vitral` conta o que acontece. Os testes leem essas linhas:

```
vitral: calculadora em 40,54 440x640
vitral: calculadora movida para 190,84 440x640
vitral: calculadora redimensionada para 190,84 340x560
vitral: terminal saiu
vitral: saindo da área de trabalho
```

Os números são a posição e o tamanho da área do app, sem a barra de título.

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
4. arrasta a barra de título, confere o lugar novo e faz 2+2 = 4 no lugar novo;
5. arrasta o canto, confere o tamanho novo e faz 3×3 = 9 com as teclas no lugar novo;
6. abre o Terminal pelo menu Início, digita `diz ola-do-terminal` e `quem` (que mostra `upaon`), confere que a senha pedida pelo `senha` não aparece e fecha com `exit`;
7. fecha a calculadora com Alt+F4 e sai pelo menu, com Ctrl+Esc, seta para cima e Enter;
8. confere que a tela de entrada voltou e que o login do console segue funcionando pela serial.

A partida 2i liga o QEMU com uma tela de toque de vários dedos (`virtio-multitouch-pci`) no lugar do tablet, nas duas arquiteturas. Ela faz 4+5 = 9 na calculadora com um dedo, pinça a janela de 300 para 180 pontos entre os dedos e confere que a janela ficou com 60% do tamanho, e desliga com um toque no botão Desligar da tela de entrada.

As partidas 2c (PC com PS/2) e 2d e 2e (USB) entram pela tela de entrada com o teclado da máquina, usam a posição da janela e saem com Alt+F4 e o menu. A 2c desliga pelo botão Desligar da tela de entrada, com o mouse.

## 19.7 Ficou para as próximas partes

- Um teclado na tela, para entrar só com o toque (vem com a Edição Móvel, na Etapa 13).
- Trocar de usuário sem sair, e bloquear a tela.
- Telas de toque USB com vários dedos (hoje, o USB lê um dedo só), e mais de um monitor.
- Áudio HDA e USB.
- O notebook: touchpad, bateria e tampa pelo ACPI, brilho da tela.
- Copiar e colar entre apps, e o encaixe das janelas: entram com o modelo Ilhas e Trilho, na Etapa 12b ([documento 21](21-ilhas-e-trilho.md)).
