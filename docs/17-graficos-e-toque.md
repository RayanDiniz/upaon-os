# 17. Gráficos e toque

A Etapa 10 traz a parte gráfica:

- a placa de vídeo, o teclado e o toque virtio no núcleo;
- o compositor `vitral` e o serviço `entrada`;
- a biblioteca `libtela`;
- o primeiro app gráfico, a calculadora da ZinidTech.

No QEMU, a calculadora abre na tela e responde ao toque (o clique do mouse), às setas e ao teclado.

```
 apps (calculadora)      ──desenham numa memória compartilhada──┐
     ▲ toque, teclas              ▲ "mostre este retângulo"     │
     │                            │                             ▼
   vitral  ◄── toque e teclas ── entrada                memória da tela
     │                              ▲                           │
     │ abrir_tela, trocar_quadro    │ ler_eventos               │
 ────┼──────────────────────────────┼───────── núcleo ──────────┼──────
     ▼                              │                           ▼
 virtio-gpu (tela)          virtio-input (teclado, toque)   o que aparece
```

## 17.1 No núcleo

**Tela.** O QEMU agora tem um `virtio-gpu-pci` no lugar da placa VGA (x86_64) e do `ramfb` (ARM).

1. O firmware UEFI desenha nessa placa enquanto o gerenciador de boot roda. Ele não dá acesso direto aos pontos, então o `arranque` desenha numa cópia e passa a cópia para a tela pelo `Blt` do UEFI.
2. Ao sair do UEFI, a placa se apaga. O driver `drivers/virtio_gpu.rs` então:
   - pergunta o tamanho da tela;
   - cria uma imagem (um recurso 2D) desse tamanho, com a memória por trás dela na RAM;
   - põe essa imagem na saída de vídeo;
   - passa a memória para o console do núcleo (`tela::trocar_memoria`).
3. A cada tique do relógio, o que o console mudou vai para a tela: o driver copia para o recurso (`TRANSFER_TO_HOST_2D`) e manda mostrar (`RESOURCE_FLUSH`).

Sem virtio-gpu, na tela simples de um firmware, nada disso é preciso, e o resto funciona igual.

**Teclado e toque.** O `virtio-keyboard-pci` e o `virtio-tablet-pci` (o ponteiro em posição absoluta, como uma tela de toque) são lidos por `drivers/virtio_input.rs`. A cada tique, os eventos que chegaram vão para `eventos.rs`, nos códigos do `evdev` do Linux, que o virtio-input usa. As posições são levadas para de 0 a 32767, com a faixa que cada aparelho informa.

Enquanto ninguém pediu os eventos, as teclas viram caracteres para o console, como o teclado PS/2. Assim o ARM, que não tem PS/2, também ganha teclado na janela do QEMU.

**Chamadas novas** (números em `libs/abi`):

| Número | Chamada | O que faz |
|---|---|---|
| 42 | `abrir_tela(destino)` | Dá a tela inteira ao processo. Só a raiz, e um processo por vez. Mapeia a memória da tela no processo e escreve um `InfoTela` (endereço, tamanho, passo e onde fica cada cor). O console para de desenhar até o processo terminar; aí ele recomeça com a abertura. |
| 43 | `trocar_quadro(x, y, largura, altura)` | Manda para a tela o retângulo que o dono desenhou. |
| 44 | `ler_eventos(destino, quantos, espera_ms)` | Tira até 64 `EventoBruto` (tipo, código, valor), esperando até `espera_ms`. Só a raiz; o primeiro que chama passa a ser o dono dos eventos (o serviço `entrada`). |
| 45 | `compartilhar(nome, tamanho_nome, tamanho, convidado)` | Memória compartilhada com nome: cria, ou mapeia a que já existe. Pode usar quem a criou, o usuário convidado ou a raiz. As páginas voltam para a memória livre quando o último processo que a mapeou termina. |

A memória que não é só do processo (a tela, a memória compartilhada) fica numa faixa separada da de `mapear`, a partir de `0x6000_0000_0000`. Assim o heap continua crescendo sem buracos, e essas páginas saem das tabelas antes de o processo ser liberado, sem voltar para a memória livre.

**Canais.** Uma escrita de até 512 bytes num canal entra inteira ou espera, nunca fica pela metade. É o que deixa o `entrada` e todos os apps escreverem no mesmo canal do `vitral` sem misturar as mensagens.

## 17.2 O `vitral` e o serviço `entrada`

`vitral [app...]` (sem apps, abre a `calculadora`). Por enquanto ele precisa da raiz: `elevar vitral calculadora`.

1. Pega a tela e desenha a barra de status: a marca "Upaon." à esquerda e o relógio (UTC) à direita.
2. Roda o `entrada` com a saída ligada a um canal do `vitral`.
3. Para cada app, cria uma memória compartilhada do tamanho da área abaixo da barra e roda o app:
   - a entrada do app é um canal por onde o `vitral` fala com ele;
   - a saída do app é o mesmo canal do `vitral`;
   - a primeira mensagem diz ao app o nome da memória e o tamanho da janela.
4. Lê as mensagens de um canal só:
   - repassa o toque e as teclas ao app da frente;
   - copia para a tela o retângulo que o app avisa que mudou;
   - com Esc (Voltar), pede para o app da frente fechar.
5. Quando o último app termina, o `vitral` encerra o `entrada` e termina, e o núcleo devolve a tela ao console.

Cada app ocupa a área toda, um na frente do outro, como num celular. Na Etapa 12, o `vitral` passou a ter janelas que se movem, com barra de tarefas: ver o [documento da área de trabalho](19-area-de-trabalho.md).

O `entrada` lê os eventos crus e escreve eventos comuns:
- o toque, ou o botão esquerdo do mouse, vira começo, movimento e fim, já nas coordenadas da tela;
- as teclas viram setas, OK (Enter), Voltar (Esc), Apagar (Backspace), Excluir (Delete) e os caracteres do mapa americano;
- a cada segundo sem eventos, manda um tique, que o `vitral` usa no relógio e para notar um app que terminou sem avisar.

Um app não sabe se a seta veio do teclado ou, depois, de um controle remoto.

## 17.3 A `libtela`

`libs/libtela` é o que os apps usam:

| Módulo | O que tem |
|---|---|
| `protocolo` | As mensagens entre o `vitral`, o `entrada` e os apps, todas de 32 bytes: `Toque`, `Tecla`, `Tique`, `Ponteiro` (a seta do mouse PS/2, Etapa 11), `Janela`, `Quadro`, `Pronto`, `Fechar` e `Saiu` |
| `desenho` | Uma superfície de pontos `0x00RRGGBB` com retângulos, cantos arredondados com a borda suavizada e texto. O texto usa a fonte de 8x8 do núcleo, ampliada com suavização. As cores da marca ficam em `cor`. |
| `janela` | `Janela::abrir` espera a janela do `vitral` e mapeia a memória. O app desenha numa cópia só sua; `mostrar` passa o retângulo que mudou para a memória compartilhada e avisa o `vitral`, que assim nunca copia um desenho pela metade. `proximo_evento` espera o toque, a tecla ou o pedido para fechar. |
| `botao` | Um botão com rótulo, cores, foco (a borda vermelha, para as setas) e o estado de apertado (mais claro e um pouco menor) |

Tudo é desenhado no processador. A GPU entra na Etapa 19, e uma fonte de verdade, com curvas, também vem depois.

## 17.4 A calculadora

`apps/calculadora` tem a mesma cara e as mesmas funções da versão web do repositório `calculadora`:

- as mesmas cores, o histórico em cima, a tela e o teclado num painel de cantos arredondados;
- as teclas AC, apagar, ÷, ×, −, +, ponto e igual, numa grade de 4 colunas;
- o mesmo cálculo: × e ÷ antes de + e −, sem `eval`, e o resultado arredondado para 12 algarismos;
- as mesmas regras da tela: dois sinais seguidos trocam o último, começar com menos e um ponto por número;
- o histórico das contas: tocar numa conta põe o resultado na tela, e "Limpar" apaga o histórico.

Ela responde ao toque e ao teclado. As setas andam pela grade, mostrando o foco, e o Enter aperta a tecla do foco (sem foco, faz a conta). No teclado também valem os números, `+ - * x /`, ponto ou vírgula, `=`, Backspace e Delete. Cada conta feita sai também nos erros (`calculadora: 7+8 = 15`), o que os testes usam.

Por enquanto o histórico fica só na memória, até a calculadora fechar. Guardar no disco vem com a pasta de dados de cada app (Etapa 15).

Decidido em 26/12/2026: esta primeira versão mora no `upaon-os`, como app de teste da `libtela`, que ainda vai mudar muito. Numa fase final, com a `libtela` estável, ela passa para a pasta `upaon/` do repositório `calculadora`, ao lado das versões Android, Linux e Windows.

## 17.5 Testes

O `cargo xtask testar` tem uma partida nova, a 2b, nas duas arquiteturas. Ela controla o QEMU pelo QMP (`ferramentas/xtask/src/qmp.rs`) e confere, nesta ordem:

1. Numa captura da tela, a linha vermelha da abertura: o console desenha no virtio-gpu.
2. `elevar vitral calculadora` abre a calculadora. Numa captura, a tecla = está vermelha e a barra de status aparece.
3. Tocando em 7, +, 8 e =, a calculadora escreve `7+8 = 15`.
4. Com as setas e o Enter, e o `=` do teclado, ela escreve `8×7 = 56`.
5. Esc fecha a calculadora, o `vitral` termina, e numa captura a abertura do console voltou para a tela.

Para ver na mão: `cargo xtask rodar` e entre com `upaon` na tela de entrada. Desde a Etapa 12, a partida 2b testa a área de trabalho: ver o [documento 19](19-area-de-trabalho.md#196-testes).

## 17.6 Ficou para depois

- O `vitral` rodar como um serviço do `farol`, sem o `elevar`, e cada app com o usuário dele: feito na Etapa 12 (parte 2), com os apps rodando com a conta de quem entrou. As permissões de cada app vêm na Etapa 15.
- Vários dedos, gestos e a rolagem do mouse.
- O layout ABNT2 (o `ç` e os acentos no teclado).
- O cursor do mouse desenhado pelo `vitral`.
- A interrupção dos dispositivos, no lugar de conferir a cada tique.
