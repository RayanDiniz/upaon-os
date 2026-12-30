# 24. Temas claro e escuro

O Upaon tem dois temas, o claro (o padrão, decisão do Rayan em 30/12/2026) e o escuro, com as cores do documento do Ilhas e Trilho ([documento 21](21-ilhas-e-trilho.md)). Eles vieram na Etapa 12e, o visual do Upaon, em 30/12/2026 ([documento 6](06-etapas.md)).

## As cores

O azul-maré é a única cor de destaque: o foco, o campo em uso, a seleção e o botão principal. O vermelho da ZinidTech fica na marca (o ponto do "Upaon.") e nos apps que têm o vermelho como cor própria, como as teclas de operação e o "=" da calculadora. No escuro, a elevação aparece pelo fundo mais claro, sem preto nem branco puros.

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

- **Aparência:** o tema claro ou o escuro, com uma miniatura da área de trabalho em cada um.
- **Acessibilidade:** o "Reduzir movimento", que troca as animações das janelas por cortes diretos, guardado em `/config/vitral/acessibilidade.toml`.
- **Sobre:** as fontes do sistema e as licenças delas.

A escala, a resolução e os monitores entram nas próximas partes da Etapa 12e.
