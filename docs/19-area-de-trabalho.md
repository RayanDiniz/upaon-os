# 19. Área de trabalho

A Etapa 12 transforma o `vitral` numa área de trabalho de computador. Esta é a parte 1:

- janelas que se movem, mudam de tamanho, maximizam, minimizam e fecham;
- a barra de tarefas com o menu Início, um botão por janela e o relógio;
- atalhos de teclado;
- o app `terminal`, com o shell `mare` numa janela.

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

No shell, `elevar vitral` abre a área de trabalho vazia, e `elevar vitral calculadora` já abre a calculadora. Com o `vitral` aberto:

| Para | Mouse ou toque | Teclado |
|---|---|---|
| Abrir um app | Botão "Upaon." da barra, depois o app no menu | Super (a tecla do Windows) ou Ctrl+Esc, as setas e Enter |
| Trazer uma janela para a frente | Tocar nela ou no botão dela na barra | Alt+Tab |
| Mover | Arrastar a barra de título | |
| Mudar o tamanho | Arrastar o canto de baixo à direita | |
| Maximizar e voltar | Botão □ ou dois toques na barra de título | |
| Minimizar | Botão _ ou tocar no botão dela na barra, com ela na frente | |
| Fechar | Botão × | Alt+F4 |
| Sair da área de trabalho | Menu Início, "Sair" | Ctrl+Esc, seta para cima, Enter |

Esc com o menu aberto fecha o menu. Fora dele, Esc vai para o app em foco, como as outras teclas.

Ao sair, o `vitral` pede para cada app fechar, espera meio segundo, encerra os que ainda não saíram e devolve a tela ao console.

## 19.2 O gerenciador de janelas

O `vitral` agora desenha numa cópia da tela (o quadro de trás) e só manda para a tela o retângulo que mudou. Para cada retângulo, ele desenha de baixo para cima:

1. o fundo;
2. as janelas, da que está mais atrás para a da frente (moldura, barra de título com o nome e os três botões, e o conteúdo que o app desenhou na memória compartilhada);
3. a barra de tarefas;
4. o menu Início, quando aberto;
5. a seta do mouse.

A janela da frente é a que tem o foco: as teclas vão para ela, e a barra de título fica mais clara.

**Mover.** Enquanto o dedo arrasta a barra de título, a janela vai junto. Ela não sai inteira da tela: a barra de título fica sempre ao alcance.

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

## 19.3 Para os apps

**Mudança de tamanho.** Na `libtela`, `proximo_evento` agora devolve `Evento::Redimensionar { largura, altura }`. Antes de devolver, a `Janela` já trocou para a memória nova e soltou a antiga (com a chamada nova `desmapear`, número 46). O app só redesenha tudo no tamanho novo. A calculadora refaz o lugar das teclas e mantém a conta que estava na tela.

**Teclas.** `Evento::Tecla` ganhou `modificadores`, com os bits de `libtela::modificador` (`CTRL`, `ALT`, `SHIFT` e `SISTEMA`). Há teclas novas: `Tab`, `Sistema` (Super) e `F(1)` a `F(12)`. O serviço `entrada` acompanha Shift, Ctrl, Alt e Super apertados no teclado PS/2, USB e virtio.

**Texto.** A mensagem nova `Texto` (código 20) leva até 28 bytes de texto de uma vez. Ela chega ao app como `Evento::Texto(bytes)`. Por enquanto só o terminal usa, para a saída do shell.

## 19.4 O terminal

O `terminal` roda o `mare` com a entrada e a saída em canais e mostra a saída numa grade de letras de 8 x 12 pontos. Ele entende as sequências de terminal mais comuns: cores (`m`), limpar a tela (`J`), mover o cursor (`H`) e limpar a linha (`K`).

A linha que se digita fica no próprio terminal: Backspace apaga, as setas para cima e para baixo voltam às linhas anteriores e Tab põe quatro espaços. No Enter, a linha vai para o shell. Ctrl+D numa linha vazia fecha a entrada do shell. Quando o shell termina (`exit`), a janela fecha.

Como o `vitral` roda com a raiz, o terminal volta para a conta de quem abriu a sessão antes de rodar o shell. Assim `quem` no terminal mostra `upaon`, e não a raiz.

O Upaon ainda não tem uma chamada para esperar dois canais ao mesmo tempo. Por isso o terminal roda dois ajudantes, ele mesmo com outro argumento, que escrevem num canal só:

- `terminal --repassar` copia as mensagens do `vitral`;
- `terminal --texto` embrulha a saída do shell em mensagens `Texto`.

## 19.5 Testes

A partida 2b do `cargo xtask testar` agora faz, no QEMU com virtio-gpu e tablet:

1. abre a calculadora na área de trabalho e confere na tela a barra de tarefas, a barra de título da janela em foco e a tecla = vermelha;
2. faz 7+8 = 15 pelo toque e 8×7 = 56 pelas setas;
3. arrasta a barra de título, confere o lugar novo e faz 2+2 = 4 no lugar novo;
4. arrasta o canto, confere o tamanho novo e faz 3×3 = 9 com as teclas no lugar novo;
5. abre o Terminal pelo menu Início, digita `diz ola-do-terminal`, confere a resposta e fecha com `exit`;
6. fecha a calculadora com Alt+F4 e sai pelo menu, com Ctrl+Esc, seta para cima e Enter;
7. confere que o console voltou para a tela.

As partidas 2c (PC com PS/2) e 2d e 2e (USB) também usam a posição da janela e saem com Alt+F4 e o menu.

## 19.6 Ficou para as próximas partes

- O login gráfico, e a área de trabalho abrindo sozinha no boot, com cada app rodando com o usuário da sessão. Hoje ela abre pelo `elevar vitral`, e a calculadora roda com a raiz.
- Pinçar com dois dedos para mudar o tamanho, e mais de um monitor.
- Áudio HDA e USB.
- O notebook: touchpad, bateria e tampa pelo ACPI, brilho da tela.
- Copiar e colar entre apps, e arrastar uma janela até a borda para ocupar metade da tela.
