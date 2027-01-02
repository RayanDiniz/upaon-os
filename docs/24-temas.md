# 24. Temas, escala, resolução, monitores e o app Configurações

O Upaon tem dois temas, o claro (o padrão, decisão do Rayan em 30/12/2026) e o escuro, com as cores do documento do Ilhas e Trilho ([documento 21](21-ilhas-e-trilho.md)). Eles vieram na Etapa 12e, o visual do Upaon, em 30/12/2026 ([documento 6](06-etapas.md)).

## As cores

O azul-maré é a cor de destaque padrão: o foco, o campo em uso, a seleção, o botão principal e a listra da janela em foco. A pessoa pode trocar por outra em Configurações, Aparência (veja abaixo). O vermelho da ZinidTech fica na marca (o ponto do "Upaon.") e nos apps que têm o vermelho como cor própria, como as teclas de operação e o "=" da calculadora. No escuro, a elevação aparece pelo fundo mais claro, sem preto nem branco puros.

| Papel | Claro | Escuro |
|---|---|---|
| Fundo da tela (degradê) | `#F3F5F7` a `#E6E9ED` | `#191C21` a `#101216` |
| Superfície das janelas | `#FAFBFC` | `#1E2126` |
| Elevada (menus, painéis, notificações) | `#FFFFFF` | `#262A30` |
| Texto | `#1A1D22` | `#E4E7EB` |
| Texto secundário | `#5B626C` | `#9AA2AD` |
| Borda | `#D8DCE1` | `#2E333A` |
| Destaque (azul-maré) | `#2566C8` | `#5A9BF0` |
| Barra de baixo | `#F5F6F8`, 84% opaca | `#111317`, 87% opaca |

A lista inteira, com os controles, os campos, o título das janelas e as cores de erro, fica em `libs/libtela/src/tema.rs`.

## Como funciona

- **Na `libtela`:** o módulo `tema` tem as duas paletas e o tema em uso no programa (`tema::atual()`). Os apps pegam as cores de lá em vez de escrever as cores no código.
- **A troca:** o `vitral` manda `Mensagem::Tema` para cada app antes da primeira janela, para o primeiro desenho já sair certo, e de novo para todos os apps a cada troca. A `Janela` troca o tema do app e entrega `Evento::Tema`, e o app desenha tudo de novo. Ninguém precisa reabrir nada.
- **Onde trocar:** no app Configurações, em Aparência, que mostra uma prévia de cada tema; ou na busca (a tecla do sistema), "Tema claro" ou "Tema escuro" ("modo escuro", "aparência" e "dark mode" também acham). O app não muda nada sozinho: pede ao `vitral` (`Mensagem::Preferencia`), que guarda e avisa todos os apps.
- **Onde fica guardado:** em `/config/vitral/aparencia.toml`, com `tema = "claro"` ou `tema = "escuro"`. Sem o arquivo, o tema é o claro.
- **O Terminal:** as letras guardam qual cor são (as 16 cores dos programas de linha de comando e a cor padrão), e o tom vem do tema na hora de desenhar. No claro, as cores ficam mais escuras para ler bem no fundo branco.

## A transparência simples

A barra de baixo, o menu Início, a busca, as notificações e o ícone "Instalar o Upaon" deixam ver um pouco o fundo e as janelas atrás deles. É uma mistura de cada ponto com o que está embaixo, sem desfoque: o desfoque atrás das janelas, como no Mac, fica na Etapa 19, porque precisa da GPU. As camadas translúcidas ficam com pelo menos 84% de opacidade na barra e 91% nos painéis, acima do mínimo do documento do Ilhas e Trilho (72% no claro e 78% no escuro), para o texto continuar fácil de ler.

## O teste

O `vitral` escreve no registro o tema e as cores principais (`vitral: tema escuro; fundo=… superficie=… destaque=… titulo=… barra=…`, com a barra já misturada com o fundo). O teste no QEMU confere o botão Entrar, a barra e o título da janela em foco contra essas cores, troca para o escuro pela busca com a calculadora e o Terminal abertos, espera os dois apps avisarem que trocaram, confere a barra de novo e volta para o claro. Depois abre as Configurações, troca o tema pela Aparência e desliga o "Reduzir movimento" pela Acessibilidade.

## O app Configurações

O app Configurações (`configuracoes`) fica no menu Início e na busca ("configurações", "ajustes", "settings"). Por enquanto tem três seções:

- **Aparência:** o tema claro ou o escuro, com uma miniatura da área de trabalho em cada um, a cor de destaque, o tamanho da interface (a escala, de 100% a 200%), e a área de trabalho: Ilhas e Trilho ou o modo clássico, e no clássico a barra ou a dock ([documento 21](21-ilhas-e-trilho.md#o-modo-clássico)).
- **Acessibilidade:** o "Reduzir movimento", que troca as animações das janelas por cortes diretos, guardado em `/config/vitral/acessibilidade.toml`.
- **Sobre:** as fontes do sistema e as licenças delas.

A resolução e os monitores entram nas próximas partes da Etapa 12e.

## A escala da interface

A escala deixa o texto, os botões, a barra, as barras de título e os menus maiores, para telas grandes ou para quem enxerga melhor assim. Vai de 100% a 200%, em passos de 25%.

- **Como funciona:** o `vitral` manda a escala junto com o tema (`Mensagem::Tema`), e a `libtela` guarda a de agora (`tema::escala()`). O texto já sai no tamanho certo, e cada app passa as próprias medidas por `tema::px` (`px(40)` dá 60 a 150%). Os apps desenham no tamanho de verdade da tela, sem ampliar uma imagem pequena, então nada fica borrado, e o toque e o mouse continuam nos pontos de verdade.
- **A troca:** em Configurações, Aparência, Tamanho. O `vitral` arruma as janelas de novo (a barra e os títulos crescem), e cada app refaz as medidas na hora. A seta do mouse dobra de tamanho a partir de 175%.
- **Onde fica guardada:** em `/config/vitral/aparencia.toml`, com `escala = 150`. Sem escolha, o `vitral` escolhe pelo tamanho da tela: 100% até 1900 pontos de largura, 125% até 2400, 150% até 3000 e 200% acima disso. O tamanho do monitor em centímetros (o EDID), que diria a escala certa de verdade, fica para os vários monitores.
- **O teste:** com a calculadora e as Configurações abertas, o teste troca para 150% pelas Configurações, espera os dois apps refazerem as medidas, confere que a janela desceu com a barra de título maior e que a barra de baixo tem 60 pontos, e volta para 100%.

## A resolução da tela

A resolução troca em Configurações, Tela, que lista as resoluções que a placa de vídeo aceita. A de agora aparece em azul-maré.

- **No virtio-gpu (QEMU), na hora:** o núcleo guarda memória para a maior resolução (2560x1600) e, na troca, cria a imagem nova da tela na mesma memória e a põe no monitor. O `vitral` pega a tela de novo, arruma as janelas no tamanho novo e pergunta "Manter esta resolução?". Com **Manter** (ou Enter), a escolha fica; com **Voltar** (ou Esc), ou se ninguém responder em 15 segundos, a tela volta para a de antes. Assim uma resolução que o monitor não mostra não deixa a pessoa sem tela.
- **Na tela do UEFI (VirtualBox e PCs), no próximo boot:** o UEFI só troca o modo antes de sair dos serviços de boot. O gerenciador de boot lê as resoluções do GOP e passa a lista ao núcleo (`modos=` na linha de comando); a escolha fica guardada e o gerenciador põe o modo escolhido no próximo boot. As Configurações avisam que a resolução nova vale depois de reiniciar. No boot seguinte, com a resolução nova na tela, aparece a mesma pergunta "Manter esta resolução?", antes mesmo de entrar na conta: com **Manter** (ou Enter), a escolha fica; com **Voltar** (ou Esc), ou se ninguém responder em 15 segundos, o Upaon guarda a resolução de antes e reinicia nela. Assim um monitor que não mostra a resolução nova volta sozinho, sem ninguém tocar em nada (pedido do Rayan em 01/01/2027). O VMSVGA do VirtualBox, que troca na hora, fica para um driver próprio dele.
- **Onde fica guardada:** em `/config/tela.toml`, com `resolucao = "1920x1080"`; enquanto a resolução do próximo boot espera a confirmação, também `confirmar_antes = "1280x800"`, a de antes. O `vitral` e o gerenciador de boot leem o mesmo arquivo (no disco de dados, `config/tela.toml`).
- **As chamadas novas:** `modos_tela` (48) devolve as resoluções e se a troca vale na hora, e `mudar_tela` (49), só do dono da tela e da conta root, troca a resolução.
- **O toque e o mouse:** o serviço `entrada` conta os pontos no tamanho da tela de quando começou, e o `vitral` converte para o tamanho novo.
- **O teste:** com a calculadora e as Configurações abertas no QEMU, o teste troca para 1024x768 e confirma com Enter, troca para 1280x800 e não responde (a tela volta sozinha para 1024x768 em 15 segundos) e troca para 1280x800 de novo, confirmando. A cada troca confere o registro do `vitral` e o tamanho da captura. Na partida 2q, o disco liga com uma resolução do boot ainda sem confirmação (1024x768, antes 1280x800): a pergunta aparece, ninguém responde, e o `vitral` guarda 1280x800 e reinicia.

## Vários monitores

Em Configurações, Monitores, cada saída de vídeo depois da primeira tem os botões para ligar o monitor num tamanho e para desligar. O monitor 1 é o principal: tem a barra, o menu, a busca e as notificações. Os outros ficam à direita dele, alinhados por cima.

- **Cada monitor mostra uma ilha:** o principal mostra a ilha de agora, e cada um dos outros mostra uma ilha que não aparece em outro monitor (uma nova, vazia, se faltar). As janelas dos outros monitores usam a altura toda, sem a barra. Trocar a ilha do principal para uma que está noutro monitor troca as duas de lugar.
- **Levar uma janela:** arrastando pela barra de título até o outro monitor, ou com Super+Shift+Direita e Super+Shift+Esquerda. Na ponta do trilho, o atalho leva a janela para o monitor do lado; no meio, continua trocando a coluna de lugar.
- **Como funciona:** no virtio-gpu, o núcleo monta uma imagem só, com todos os monitores lado a lado, e mostra em cada saída o pedaço dela. O `vitral` desenha nessa imagem e sabe onde cada monitor fica pela chamada `saidas_tela` (50); `arrumar_tela` (51) liga, desliga e muda o tamanho de cada saída. A memória da tela, com mais de uma saída, cabe dois monitores de 2560x1600.
- **Onde fica guardado:** em `/config/tela.toml`, com `outros_monitores = "1280x800"` (um tamanho ou `desligado` para cada saída depois da primeira). Sem escolha, ficam ligados os monitores que a placa diz que existem.
- **O que fica para depois:** a escala vale para todos os monitores juntos, porque os apps ainda não mudam de escala ao trocar de monitor; os monitores ficam sempre lado a lado, na ordem das saídas; e o VirtualBox (o VMSVGA) e a Intel integrada precisam de drivers próprios para mais de um monitor.
- **O teste:** o QEMU liga com duas saídas no virtio-gpu (só a primeira com monitor). O teste liga o segundo monitor pelas Configurações, leva a janela das Configurações para lá com Super+Shift+Direita, confere a barra de título dela na captura do segundo monitor, traz de volta com Super+Shift+Esquerda, arrasta a calculadora pela barra de título até o segundo monitor (o marco da Etapa 12e), traz de volta com o atalho e desliga o segundo monitor.

## A cor de destaque

Pedido do Rayan em 02/01/2027 (Etapa 15b): a pessoa escolhe a cor de destaque em Configurações, Aparência, entre seis: Maré (o azul, padrão), ZinidTech (o vermelho da marca), Roxo, Laranja, Verde e Rosa. A cor vale para o `vitral` (a listra da janela em foco, o Início, a busca, os botões) e para todos os apps, que recebem a cor junto com o tema (`Mensagem::Tema`) e desenham de novo na hora. A Ilha 1 usa a cor escolhida; as outras ilhas continuam com as cores delas. Cada cor tem um tom para o tema claro, com contraste de pelo menos 4,5:1 com o texto branco, e um mais claro para o escuro. Fica guardada em `/config/vitral/aparencia.toml` (`destaque = "roxo"`), e as cores estão em `libtela::tema::DESTAQUES`. O vermelho dos erros e do botão de fechar continua o mesmo, e as cores próprias dos apps (o "=" da calculadora) também.

O teste no QEMU troca para o roxo nas Configurações, confere a listra da janela em foco na tela e volta para o azul-maré.
