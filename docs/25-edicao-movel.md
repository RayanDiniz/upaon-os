# 25. A Edição Móvel

A Edição Móvel é o Upaon do celular (Etapa 13). O primeiro aparelho é o **PinePhone** (o primeiro modelo, com o processador Allwinner A64), que o plano escolheu porque tem esquemas e documentação públicos e bootloader liberado. Em 31/12/2026 o Rayan ainda não tinha o aparelho: tudo o que dá para testar no QEMU vem primeiro, e os drivers do PinePhone só poderão ser testados quando houver um.

## As partes

1. **A interface do celular no QEMU** (feita em 31/12/2026): a barra de status, a tela inicial, um app por vez na tela toda e o teclado na tela.
2. **O serviço `energia`**: a bateria, suspender e acordar, e a rotação pelo acelerômetro, primeiro no que o QEMU imita.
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
