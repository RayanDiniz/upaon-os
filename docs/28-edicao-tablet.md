# 28. A Edição Tablet

A Edição Tablet é o Upaon do tablet (Etapa 14). O primeiro aparelho é o **PineTab 2** (o processador Rockchip RK3566 e a tela de 10,1" com 1280x800 pontos), da mesma família do PinePhone. Ela é a Edição Móvel ([documento 25](25-edicao-movel.md)) numa tela grande: a mesma barra de status, a tela inicial, a barra de gestos e o teclado na tela, com dois apps lado a lado. O Rayan escolheu começar a Etapa 14 em 02/01/2027, sem o aparelho: tudo o que dá para testar no QEMU vem primeiro.

## As partes

1. **A interface do tablet no QEMU** (feita em 02/01/2027): a tela grande, dois apps lado a lado e a tela girando.
2. **A caneta e o teclado acoplável.**
3. **O emulador do tablet no SDK e a imagem `upaon-tablet-pinetab2.img.xz`**: os drivers do PineTab 2 (a tela, o toque, a bateria, o cartão microSD e o USB) esperam o aparelho.

## A interface (parte 1)

- **A tela grande**: a escala do tablet é a `escala_tablet` de `/config/vitral/aparencia.toml`; sem escolha, a tela de 800 pontos de altura do PineTab 2 fica a 125%. A grade da tela inicial tem de 4 colunas (no celular) a 8 (no tablet deitado), as linhas dos apps abertos têm no máximo 560 pontos de largura e as teclas do teclado na tela, no máximo 64.
- **Dois apps lado a lado**: o botão de dividir, à esquerda na barra de gestos (dois retângulos), volta para a tela inicial com o aviso "Escolha o app do outro lado"; o app escolhido (aberto ou novo) fica à direita, e o que estava na tela, à esquerda. Um toque num lado deixa aquele app em foco (o teclado vai para ele). O botão de dividir, com dois apps, deixa só o que está em foco na tela toda; a pílula volta para a tela inicial.
- **O divisor**: a faixa entre os dois apps, com uma alça. Arrastado, ele encaixa em 1/3, 1/2 ou 2/3 quando a pessoa solta; levado até perto de uma ponta (menos de 20% ou mais de 80%), fica só o app do outro lado. Os apps só mudam de tamanho quando ele é solto.
- **A tela girada**: em Configurações, Tela, "Girada 90°" deixa o tablet em pé (800x1280), e os dois apps ficam um em cima do outro, com o divisor deitado. O toque gira junto, como no celular.
- **Fechar**: fechar um dos dois apps deixa o outro na tela toda.

### Como ligar

O `vitral` abre como tablet com `edicao=tablet` na linha de comando do núcleo ou com `edicao = "tablet"` em `/config/edicao.toml`. A imagem do PineTab 2 (parte 3) vai trazer as duas coisas.

### O teste

A partida 2t liga o QEMU com a tela deitada do PineTab 2 (1280x800) e a tela de toque de vários dedos; o fim da partida 2p escreve `/config/edicao.toml` com a Edição Tablet. O teste abre a calculadora pela tela inicial (0,35 1280x730 a 125%), toca em dividir e abre as Configurações do outro lado; os dois ficam com 632 e 633 pontos de largura, e a conta 4 + 5 sai na calculadora. Depois as Configurações giram a tela (um app em cima do outro), voltam a tela a ficar deitada, o divisor vai para 2/3 e o botão de dividir deixa só as Configurações. No fim, o shell do console apaga `/config/edicao.toml`.
