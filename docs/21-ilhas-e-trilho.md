# 21. Ilhas e Trilho: o modelo da área de trabalho

Este documento resume o modelo de área de trabalho que a Etapa 12b leva ao `vitral`. Ele parte do que a Etapa 12 já faz ([documento 19](19-area-de-trabalho.md)): janelas, barra de tarefas, menu Início, pinça e tela de entrada.

## A ideia

Janelas não se sobrepõem por padrão, e cada uma tem um lugar fixo que a pessoa consegue lembrar. Uma janela só muda de lugar quando alguém a move.

| Camada | O que é | Como se navega |
|---|---|---|
| Ilha | Uma área de trabalho com nome e cor, para um assunto (um projeto, uma tarefa). As ilhas ficam empilhadas na vertical. | Botões na barra, três dedos na vertical, Super+PgUp/PgDn, visão geral |
| Trilho | A faixa horizontal dentro da ilha, mais larga que a tela, onde as janelas ficam em colunas lado a lado. | Shift+roda, dois dedos, Super+←/→, miniaturas na barra |
| Camada flutuante | Janelas pequenas ou passageiras (calculadora, diálogos), presas à janela que as abriu. | Arrastar livre; Super+F devolve ao trilho |

## Tamanhos

- A janela nova entra como coluna à direita da janela em foco, e o trilho rola até ela.
- A largura é um de quatro tamanhos fixos: 1/3, 1/2, 2/3 ou a tela inteira. O app sugere um, e o sistema arredonda. A altura é a da área útil, e uma coluna pode guardar duas janelas empilhadas.
- Com duas ou três janelas abertas, o sistema tenta mostrar as mais recentes lado a lado, sem a pessoa redimensionar nada.
- A pinça troca entre os quatro tamanhos. O redimensionamento livre fica só nas janelas flutuantes e na opção "Janelas livres" de cada ilha.
- Arrastar a barra de título mostra zonas de encaixe: à esquerda ou à direita de cada coluna, em cima ou embaixo dentro dela, e "Nova ilha".

## Atalhos

Todos usam Super, para não tomar as teclas dos apps. Alt+Tab e Alt+F4 continuam como hoje, e Super+Esc sempre volta ao sistema.

| Ação | Atalho |
|---|---|
| Coluna à esquerda / direita | Super+← / → |
| Mover a janela no trilho | Super+Shift+← / → |
| Trocar o tamanho fixo | Super+R (Shift volta) |
| Ilha de cima / de baixo | Super+PgUp / PgDn |
| Levar a janela para outra ilha | Super+Shift+PgUp / PgDn |
| Busca | Super sozinha ou Super+Espaço |
| Visão geral | Super+Tab |
| Comparar 2 ou 3 lado a lado | Super+2 / Super+3 |
| Soltar do trilho / voltar | Super+F |

## Movimento

- Mola no que a pessoa arrasta (encaixe, rolar o trilho, trocar de ilha), herdando a velocidade do gesto, sem quicar. Curva de duração fixa no que o sistema faz sozinho (abrir, fechar, notificação).
- Nenhuma animação passa de 350 ms, toda animação pode ser interrompida, e o app recebe teclas e cliques desde o primeiro quadro.
- O tempo é medido em milissegundos, nunca em quadros, e a mola é calculada em passos fixos de 1/240 s, igual em 60 Hz ou 144 Hz.
- **Reduzir movimento** troca tudo por esmaecimentos curtos e cortes diretos, com no máximo 150 ms e 8 px. Liga também no modo de economia de bateria.

Três níveis de qualidade, que o compositor escolhe sozinho quando quadros atrasam:

| Nível | Quando | O que mostra |
|---|---|---|
| Mínimo | Sempre disponível | Cortes e contornos, como o redimensionamento de hoje |
| Leve | Desenho pelo processador | Translação e opacidade, até 60 Hz, sem escala nem desfoque |
| Cheio | Com a GPU (Etapa 19) | Tudo, com escala suave, desfoque e 120 Hz |

## Busca e diálogos

- Uma busca só, no centro da tela, com grupos fixos: janelas abertas, apps, ações, arquivos, configurações e comandos. Entende português sem acento, erros pequenos e os nomes de comando do Linux, como o shell. O índice de arquivos fica no aparelho.
- Um diálogo nasce preso à janela que o abriu e bloqueia só ela. Se a janela vai para outra ilha, o diálogo vai junto. Só os diálogos do sistema (a senha do `elevar`, desligar) cobrem a tela, com o nome do programa que pediu.

## Acessibilidade

- O foco nunca depende só da cor: a janela em foco tem um traço colorido, sombra maior e título mais forte, e o foco do teclado é um contorno de 3 px.
- Alvos de 32 x 32 px no mouse e 44 x 44 px no toque, encaixe tolerante e arraste que só começa depois de 8 px.
- Tudo que um gesto faz tem um botão, e toda a interface funciona só com Tab, setas, Enter e Esc.
- "Modo simples": uma ilha só, janelas em 1/2 ou na tela inteira, barra com texto.
- O leitor de tela precisa de uma árvore de acessibilidade na `libtela` (nome, papel e estado de cada controle).

## O modo clássico

Quem prefere o jeito tradicional vai poder trocar, em Configurações, Aparência, para um modo clássico, com janelas soltas, ícones na área de trabalho e uma barra ou uma dock. Entra na [Etapa 15b](06-etapas.md#etapa-15b--modo-clássico-da-área-de-trabalho), depois da loja (pedido do Rayan em 01/01/2027).

## O que depende de quê

| Peça | Depende de |
|---|---|
| Trilho, tamanhos fixos, ilhas e encaixe | Nada novo: cabe no `vitral` de hoje |
| Camada flutuante e diálogos presos à janela | Tipo de janela e janela-mãe nas mensagens da `libtela` |
| Animações no nível leve | Um relógio de quadros no `vitral` (60 Hz pelo tique no virtio-gpu) |
| Busca | Listar pastas rápido e um serviço de índice no `farol` |
| Notificações | Um canal novo entre os apps e o `vitral` |
| Arrastar entre ilhas, copiar e colar | Área de transferência e protocolo de arrastar nas mensagens |
| Texto TrueType, cantos e sombras suavizados | A `zinidtech-desenho` 0.2 e o pacote `fontes` ([documento 22](22-fontes.md)) |
| Temas claro e escuro, transparência simples, escala de 100% a 200% | O módulo `tema` da `libtela` e a mensagem `Tema` ([documento 24](24-temas.md)) |
| Escala suave, desfoque e 120 Hz | A GPU, na Etapa 19 |
