# 25. A Edição Móvel

A Edição Móvel é o Upaon do celular (Etapa 13). O primeiro aparelho é o **PinePhone** (o primeiro modelo, com o processador Allwinner A64), que o plano escolheu porque tem esquemas e documentação públicos e bootloader liberado. Em 31/12/2026 o Rayan ainda não tinha o aparelho: tudo o que dá para testar no QEMU vem primeiro, e os drivers do PinePhone só poderão ser testados quando houver um.

## As partes

1. **A interface do celular no QEMU** (feita em 31/12/2026): a barra de status, a tela inicial, um app por vez na tela toda e o teclado na tela.
2. **A energia e a rotação no QEMU** (feita em 31/12/2026): o botão de energia suspende e acorda, a barra de status mostra a bateria quando há, e a tela gira 90°.
3. **Os drivers do PinePhone**: o boot pelo U-Boot com UEFI, a tela (o painel MIPI DSI), o toque (Goodix), os botões, a bateria (o PMIC AXP803), o cartão microSD e o USB. Sem o aparelho, ficam escritos pela documentação e sem teste de verdade.
4. **A imagem `upaon-movel-pinephone.img.xz`** e o marco: o PinePhone liga no Upaon, abre apps pelo toque, mostra a bateria e acorda pelo botão depois de suspender.

## A interface (parte 1)

O celular usa o mesmo `vitral` da área de trabalho, com o jeito de celular:

- **A barra de status**, em cima: a hora e a bateria (no QEMU, sem bateria, aparece "—").
- **A tela inicial**: os apps do catálogo em grade, com um ícone colorido e o nome. Em cima deles ficam os apps abertos, cada um com um "×" para fechar.
- **Um app por vez**, na tela toda, sem borda nem barra de título, entre a barra de status e a barra de gestos. Tocar num app aberto ou no ícone de um app que já está aberto volta para ele, de onde estava.
- **A barra de gestos**, embaixo: a pílula do meio volta para a tela inicial, e o botão à direita abre e fecha o teclado na tela. A tecla do sistema de um teclado de verdade também volta para a tela inicial.
- **O teclado na tela**: números, letras (com o ç), maiúsculas, apagar, espaço, vírgula, ponto, Enter e a seta que esconde o teclado. Com ele aberto, o app fica menor, acima dele. Cada tecla chega ao app como a de um teclado de verdade, e também funciona na tela de entrada.
- **A escala**: o celular tem a dele (`escala_movel` em `/config/vitral/aparencia.toml`); sem escolha, a tela de 720 pontos de largura do PinePhone fica a 200%, com 360 pontos "de verdade", como os outros celulares. O celular não usa a resolução guardada da área de trabalho nem os outros monitores.

### Como ligar

O `vitral` abre como celular com `edicao=movel` na linha de comando do núcleo ou com `edicao = "movel"` em `/config/edicao.toml`. A imagem do PinePhone (parte 4) vai trazer as duas coisas.

### O teste

A partida 2p liga o QEMU com a tela em pé do PinePhone (720x1440) e a tela de toque de vários dedos. O fim da partida 2b escreve `/config/edicao.toml` pelo shell do console. Na 2p, depois de entrar, o teste abre a calculadora pela tela inicial e confere que ela ocupa a tela toda (0,56 720x1328 a 200%), faz 4 + 5 pelo toque, abre o teclado na tela (a calculadora fica menor) e faz "x", "3" e Enter (9 × 3 = 27). Depois volta para a tela inicial pela pílula, fecha a calculadora pelo "×" e apaga `/config/edicao.toml` pelo shell do console, para as outras partidas.

## A energia e a rotação (parte 2)

- **O botão de energia**: no computador ele desliga (Etapa 12). No celular, o `vitral` pega o botão (a chamada `energia`, pedido `PEGAR_BOTAO`), e cada aperto chega como a tecla nova `Tecla::Energia` (o código 116, o `KEY_POWER` do Linux). Um aperto suspende: a tela apaga (no virtio-gpu, as saídas ficam sem imagem; na tela do firmware, preta), o toque para e as animações param. Outro aperto, ou qualquer outro botão, acorda, com a tela como estava. No x86_64 o botão vem do ACPI; no ARM, de um pino do controlador PL061 que a árvore de dispositivos liga ao código 116 (o QEMU `virt` é assim, e o núcleo agora lê o pino). A suspensão de verdade do PinePhone, com o processador dormindo, vem com os drivers dele (parte 3).
- **Os botões de volume**: as teclas novas `Tecla::VolumeMais` e `Tecla::VolumeMenos` (códigos 115 e 114), para os botões do celular.
- **A bateria**: a chamada `energia` (pedido `BATERIA`) diz a carga e se está carregando, e a barra de status mostra a porcentagem. O QEMU não imita bateria, então por enquanto ela diz que não há; o PMIC do PinePhone (AXP803) entra na parte 3.
- **Girar a tela**: em Configurações, Tela, Orientação, "Girada 90°" monta a imagem deitada (no celular, 1440x720) e a passa para a tela em pé; o toque gira junto. Vale também para um monitor em pé na área de trabalho, com um monitor só. A escolha fica em `/config/vitral/tela-girada.toml`. Girar sozinho pelo acelerômetro vem com o sensor do PinePhone (parte 3), porque o QEMU não imita acelerômetro.
- **A resolução**: o celular fica na resolução da tela dele; a troca de resolução das Configurações só vale na área de trabalho.
- **O teste** (na partida 2p): o botão de energia do QEMU (`system_powerdown`) suspende e acorda; depois as Configurações giram a tela, o teste confere que a janela fica com 1440x608 e que a barra de status aparece na borda direita da captura em pé, e volta a tela para em pé tocando no lugar girado.
