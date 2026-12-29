# 18. O Upaon num PC e no VirtualBox (Etapa 11)

Até a Etapa 10, o Upaon só conhecia os dispositivos virtio, que o QEMU
oferece. Um PC de verdade e o VirtualBox usam outros: a tela que o UEFI
deixa pronta, o teclado e o mouse PS/2, o disco SATA e uma placa de rede
Intel. A Etapa 11 traz esses drivers em partes:

| Parte | O que entra | Situação |
|---|---|---|
| 1 | Tela do UEFI, teclado e mouse PS/2, disco SATA (AHCI), rede Intel PRO/1000 e a imagem `upaon-desktop-x86_64.iso` | Feita em 26/12/2026 |
| 2 | USB (xHCI) com teclado, mouse e telas de toque USB, discos NVMe e as pontes PCI Express | Feita em 26/12/2026 |
| 3 | Vários processadores ao mesmo tempo (no x86_64) | Feita em 26/12/2026 |
| 4 | Instalador: prepara um disco vazio e instala o Upaon nele, para ligar sem a imagem | Feita em 26/12/2026 |

Com a parte 1, a imagem liga no VirtualBox com as configurações deste
documento e abre a calculadora pelo mouse e pelo teclado. Com a parte 2,
também pelo tablet USB do VirtualBox, que dispensa prender o mouse na
janela, e pelos teclados, mouses e telas de toque USB de um PC. Com a
parte 4, o Upaon se instala no disco da máquina e passa a ligar por ele,
guardando os arquivos entre um boot e outro.

## 18.1 Os drivers da parte 1

### Tela

O UEFI deixa a tela num modo gráfico, com a memória da tela num endereço
conhecido (o GOP). O gerenciador de boot passa esse endereço ao núcleo, e o
console e o `vitral` desenham direto nela. Sem virtio-gpu, `trocar_quadro`
não precisa fazer nada: o desenho aparece na hora. É o caso da VMSVGA do
VirtualBox e da maioria dos PCs. Trocar de resolução depende de um driver
de cada placa de vídeo, que vem depois (ver o documento 8).

### Teclado e mouse PS/2 (`nucleo/src/arq/x86_64/teclado.rs`)

O controlador 8042 do PC atende o teclado (interrupção 1) e o mouse
(interrupção 12). O núcleo liga a porta do mouse e pede os pacotes de 3
bytes: botões e quanto o mouse andou em x e y.

- Cada tecla vira o código do `evdev`, o mesmo do virtio-keyboard, e vai
  para a fila de `eventos`. Sem o `vitral` aberto, a tecla vira caractere
  no console, como antes. Com o `vitral`, vai para o serviço `entrada`, e
  a calculadora recebe as teclas.
- Cada pacote do mouse vira eventos `RELATIVO` (novos na ABI) e o botão
  esquerdo.
- O `entrada` guarda a posição da seta, que começa no meio da tela, e
  manda ao `vitral` a mensagem `Ponteiro` a cada movimento. O clique vira
  `Toque` onde a seta está, então os apps não sabem se foi um dedo ou um
  mouse.
- O `vitral` desenha a seta por cima de tudo. Antes de desenhar qualquer
  coisa, põe de volta o que estava debaixo da seta; depois, guarda o que
  ficou debaixo e desenha a seta de novo.

Num notebook, o teclado de fábrica costuma ser PS/2. Teclado e mouse USB
dependem da parte 2, a não ser que o firmware do PC os imite como PS/2.

### Disco SATA (`nucleo/src/drivers/ahci.rs`)

O controlador AHCI tem até 32 portas. O núcleo liga o modo AHCI, procura
as portas com um disco (as de leitor de CD ficam de fora), lê o tamanho do
disco com o comando `IDENTIFY` e passa a ler e escrever com `READ DMA EXT`
e `WRITE DMA EXT`, em pedaços de até 64 KiB, um comando de cada vez, como
no virtio-blk. O disco aparece como `disco0`, `disco1`... e o `farol`
monta o de rótulo `upaon-dados`, como antes.

### Rede Intel PRO/1000 (`nucleo/src/drivers/e1000.rs`)

A placa padrão do VirtualBox (PRO/1000 MT Desktop, 82540EM), que o QEMU
também oferece. A placa tem um anel de descritores para receber e outro
para mandar, cada um com 32 pedaços de 2 KiB. A pilha de rede do núcleo
fala com ela pela mesma interface do virtio-net, então o DHCP, o DNS, o
`ping`, o HTTPS e o `ponte shell` funcionam igual.

### Rede dos PCs de mesa (Etapa 12c)

As placas de rede cabeada das placas-mãe, que a mesma interface liga à
pilha de rede:

- **Intel do chipset e 82574** (`e1000.rs`): o I219 (e os anteriores
  82579, I217 e I218), que vem nas placas-mãe Intel, e o 82574L. Usam os
  mesmos registros e descritores do PRO/1000. As do chipset não são
  reiniciadas (o reinício delas mexe no PHY e pede uma sequência própria;
  o firmware já deixa a placa pronta) e o MAC vem do que o firmware deixou
  no primeiro endereço de recepção.
- **Intel I210, I211, I225 e I226** (`igb.rs`): placas avulsas e de
  placa-mãe, da família do 82576 e do I350. Os registros das filas mudam
  de lugar, e os descritores são os "avançados": para receber, a placa
  escreve o estado e o tamanho por cima do endereço do pedaço, que o Upaon
  põe de volta ao devolver o descritor.
- **Realtek RTL8111/8168 e RTL8125** (`rtl8168.rs`): a rede da maioria
  das placas-mãe. Sem datasheet público, os registros seguem o driver
  `r8169` do Linux. Cada descritor tem o bit "da placa" (OWN), o fim do
  anel e o tamanho. Por enquanto, só a configuração comum a todos os
  chips, sem as sequências de cada versão nem o firmware do PHY que alguns
  pedem.

O QEMU imita o 82574L (`e1000e`) e o 82576 (`igb`), e os testes ligam os
dois, com DHCP e `ping`. O I219, o I210, o I225 e as Realtek só dá para
testar num PC de verdade.

### Pontes PCI Express

Num PC, o NVMe, o USB e a placa de rede costumam ficar atrás de portas PCI
Express, que são pontes para outros barramentos. O Upaon agora segue cada
ponte (o número do barramento de trás, que o firmware já distribuiu) e
procura os dispositivos de todos os barramentos, não só do 0.

### Discos NVMe (`nucleo/src/drivers/nvme.rs`)

Os SSDs de hoje. O controlador conversa por filas na memória: o Upaon
escreve um comando de 64 bytes na fila de envio, toca a campainha (um
registro) e espera a resposta de 16 bytes na fila de respostas. O par de
filas de administração identifica o disco e cria o par de leitura e
escrita. Como nos outros discos, um comando de cada vez, em pedaços de até
64 KiB (a lista de páginas, PRP, aponta as 16 páginas do espaço de troca).
Por enquanto só setores de 512 bytes, o caso do QEMU, do VirtualBox e da
maioria dos SSDs.

### USB (`nucleo/src/drivers/xhci.rs`)

O controlador xHCI, o USB de todo PC de hoje. Ele também conversa por
anéis na memória, feitos de blocos de 16 bytes (TRB): o de comandos, o de
eventos (as respostas) e um para cada ponto de transferência de cada
dispositivo. Ao ligar, o Upaon pede o controlador ao firmware (que pode
estar usando o teclado USB no menu dele), reinicia o controlador e, para
cada porta com algo ligado:

1. reinicia a porta (USB 2 e 1; o USB 3 já vem ligado);
2. pede um lugar (slot) ao controlador e dá um endereço ao dispositivo;
3. lê os descritores e procura uma interface HID (teclado, mouse, tela de
   toque);
4. liga o ponto de interrupção de entrada e deixa 8 relatórios pedidos.

A cada tique do relógio, o Upaon lê o anel de eventos, entrega cada
relatório ao `hid.rs` e pede outro.

Na Etapa 12c entraram os hubs e os pendrives:

- **Hub USB**: quando o dispositivo é um hub (classe 9), o Upaon lê o
  descritor do hub (o 0x29 do USB 2 ou o 0x2A do USB 3, que também pede o
  SET_HUB_DEPTH), marca o slot como hub, com o número de portas, liga a
  energia das portas e reinicia cada uma que tem algo ligado. Cada
  dispositivo atrás do hub ganha a "route string" (a porta em cada nível,
  até 5 níveis) e a mesma porta do controlador do hub. Um teclado ou mouse
  de velocidade baixa ou plena atrás de um hub de alta velocidade usa o
  "transaction translator" do hub, que vai no contexto do slot.
- **Pendrive e HD externo** (`usb_armazenamento.rs`): a classe de
  armazenamento (8), com comandos SCSI no "Bulk-Only Transport". Cada
  comando é um bloco de 31 bytes pelo ponto bulk de saída, os dados e 13
  bytes de estado pelo ponto de entrada. O Upaon pergunta quem é
  (INQUIRY), espera ficar pronto (TEST UNIT READY), lê o tamanho (READ
  CAPACITY, de 10 ou 16 bytes), vê se está travado contra escrita (MODE
  SENSE) e lê e escreve em pedaços de 64 KiB (READ e WRITE). O pendrive
  vira um disco como os outros, com as partições GPT, e entra na lista
  depois dos discos internos: o `disco0` de um PC continua sendo o de
  dentro.

Os aparelhos também podem ser ligados e tirados com o sistema rodando. O
controlador avisa, no anel de eventos, quando uma das portas dele muda; as
portas dos hubs, o Upaon pergunta a cada segundo (GET_STATUS, o aviso
C_PORT_CONNECTION). O núcleo ocioso liga o que chegou, como no boot, e
desliga o slot do que saiu, com uma linha no diário:

```
USB: ligado na porta 2.2: teclado USB (QEMU QEMU USB Keyboard)
USB: tirado da porta 2.2: teclado USB (QEMU QEMU USB Keyboard)
```

O comando `usb` (ou `lsusb`) mostra o que está ligado, de `/info/usb`: a
porta (a do controlador e, depois, a de cada hub no caminho), a
velocidade, o id (fabricante:produto) e o que é, com o nome que o aparelho
dá. Um pendrive tirado sem desmontar deixa de responder (o disco continua
na lista até desligar), e a rede pelo USB tirada não volta sozinha ao ser
ligada de novo. Por enquanto, só a unidade lógica 0 dos pendrives e só
blocos de 512 bytes. Os discos USB 3
que falam UASP também falam o Bulk-Only, que é o que o Upaon usa.

### Rede pelo USB (`nucleo/src/drivers/usb_rede.rs`, Etapa 12c)

O celular ancorado ("Ancoragem USB" no Android) e os adaptadores de rede
USB, sem driver de fabricante. O `xhci` acha a placa na primeira ou na
segunda configuração do dispositivo (muitos adaptadores, e a placa do
QEMU, oferecem duas), liga os pontos bulk e deixa sempre 8 pedidos de
recepção de 2 KiB no ponto de entrada. O `usb_rede` fala um de três
padrões:

- **RNDIS**, o do Android: os comandos vão pela interface de controle
  (iniciar, perguntar o MAC e ligar o filtro de quadros), e cada quadro
  vai e volta com um cabeçalho de 44 bytes.
- **CDC-ECM**, o padrão do USB nos adaptadores: o MAC é um texto do
  aparelho, e os quadros vão sem cabeçalho.
- **CDC-NCM**, o padrão mais novo, de celulares e adaptadores recentes: o
  MAC como no ECM, e os quadros em blocos com um índice. O Upaon pede
  blocos de até 2 KiB e manda um quadro por bloco.

Se houver rede pelo USB e uma placa da placa-mãe, o Upaon usa a do USB
(quem liga o celular quer usar essa rede); a outra fica de fora, com um
aviso, até o Upaon usar mais de uma placa. O QEMU imita o RNDIS
(`usb-net`), que os testes ligam; o ECM e o NCM só dá para testar com um
adaptador ou um celular de verdade. Os adaptadores com chip próprio (ASIX
e Realtek RTL8152/8153 no modo do fabricante) ainda não funcionam; os da
Realtek costumam ter também o modo ECM, que funciona.

### Teclados, mouses e telas de toque USB (`nucleo/src/drivers/hid.rs`)

- **Teclado**: no protocolo de boot, cada relatório traz os modificadores
  e até 6 teclas apertadas. Comparando com o relatório anterior, sai cada
  tecla apertada e solta, com o mesmo código do `evdev` do PS/2 e do
  virtio. O teclado USB serve no console e nos apps.
- **Mouse**: no protocolo de boot, botões e quanto andou, como o PS/2.
- **Tela de toque e tablet**: cada aparelho tem o próprio formato de
  relatório, descrito no descritor de relatório. O Upaon lê esse descritor
  e acha onde ficam o x e o y (posições absolutas), com os valores mínimo
  e máximo, e o botão ou o toque na tela. Cada relatório vira `ABSOLUTO`,
  de 0 a 32767, como o virtio-tablet. É o caso do tablet USB do QEMU e do
  VirtualBox e dos monitores touchscreen.

### Vários processadores (`nucleo/src/arq/x86_64/cpus.rs`)

O firmware entrega o PC com um processador rodando; os outros ficam
parados até receberem pelo APIC a sequência INIT, SIPI, SIPI. O SIPI faz o
processador começar no modo de 16 bits, numa página abaixo de 1 MiB que o
Upaon reserva logo no começo: é o trampolim, um pedaço de assembly que
passa pelo modo de 32 bits, liga a paginação e
salta para o modo de 64 bits, já na pilha e na função que o primeiro
processador deixou escritas nele. Os processadores vêm da tabela MADT do
ACPI, até 16.

O trampolim liga a paginação com tabelas só dele, como o Linux: três
páginas abaixo de 4 GiB, com os primeiros 2 MiB no próprio endereço (onde
ele roda) e a metade alta igual à do núcleo. Só no Rust, já na metade
alta, o processador passa para as tabelas do núcleo. Com as tabelas do
núcleo direto, o VirtualBox sobre o Hyper-V derrubava a máquina ("Guru
Meditation") logo na primeira instrução depois de ligar a paginação. Um
processador que não responde em 3 segundos fica de fora, e o Upaon segue
com os outros.

- Cada processador tem a própria GDT, TSS e área do `syscall`, e liga as
  mesmas proteções do primeiro (NX, SMEP e SMAP).
- As interrupções dos dispositivos continuam todas no primeiro. A cada
  tique do relógio, ele repassa o tique aos outros (o vetor 48), e cada um
  troca de processo quando é a vez.
- O agendador tem uma fila só e um processo atual por processador (ver o
  documento 9).
- Com vários processadores, cada um joga fora as traduções de página
  guardadas a cada tique, e uma pilha do núcleo liberada só volta a ser
  usada depois que todos fizeram isso.

O ARM continua com um processador só até o primeiro aparelho ARM de
verdade (o PinePhone, Etapa 13), onde entram o PSCI e os outros núcleos.

### O instalador (`sistema/instalar`, `libs/libformatar`)

Ligando pela imagem, o gerenciador de boot monta na memória um `tar` com
uma cópia da própria partição de boot (o gerenciador de boot, o núcleo, o
initrd e as assinaturas) e o repositório local de pacotes, e entrega esse
`tar` ao núcleo junto com o initrd. Ele aparece em `/info/instalacao`. A
partição de boot só guarda a lista dos arquivos (`boot/instalacao.lista`)
e o repositório (`boot/instalacao/repositorio.tar`), sem uma segunda cópia
do núcleo e do initrd: no CD, o firmware só lê a partição de boot até
32 MiB (o catálogo El Torito guarda o tamanho num número de 16 bits), e o
do VirtualBox não liga se ela passar disso. O `cargo xtask compilar` para
com erro se a partição crescer além do limite. Assim o instalador funciona mesmo quando o
núcleo não lê o lugar de onde a imagem veio (o CD do VirtualBox, um
pendrive USB).

O núcleo ganhou duas coisas para isso:

- **Partições GPT**: cada partição de um disco vira um disco também, com o
  número dela (`disco0p1`, `disco0p2`...). O disco de dados pode ser uma
  partição, achada pelo rótulo `upaon-dados` como antes.
- **Discos em `/disp`**: `/disp/disco0` e as partições, só para a raiz,
  para ler e escrever setores inteiros. Escrever num disco com uma
  partição montada é recusado. Ao fechar um disco inteiro em que se
  escreveu, o núcleo lê a tabela de partições de novo.

`elevar instalar disco0` mostra o que tem no disco, pede para digitar
`apagar disco0` e então:

1. grava a tabela de partições GPT, com três partições:
   - **boot** (256 MiB, FAT32), com o conteúdo da partição de boot da
     imagem, que o UEFI do computador acha sozinho
     (`EFI/BOOT/BOOTX64.EFI`);
   - **upaon-pacotes** (128 MiB, ext2), o repositório local de pacotes;
   - **upaon-dados** (o resto do disco, ext2), com usuários, configuração
     e as gerações do sistema;
2. formata as três (o FAT32 e o ext2 de qualquer tamanho saem da
   `libformatar`, que o `e2fsck` e o crate `fatfs` conferem nos testes);
3. copia os pacotes para o `upaon-pacotes`, pelo ext2 do núcleo.

No primeiro boot pelo disco, o `farol` acha o disco de dados vazio e
instala os pacotes essenciais do repositório, criando a geração 1, como no
QEMU. Do boot seguinte em diante, o gerenciador de boot liga a geração do
disco de dados, e o `upa atualizar` cria as próximas. O disco precisa ter
pelo menos 1 GiB.

### A imagem do Desktop

O `cargo xtask compilar` gera, além da `upaon-x86_64.iso`, uma cópia com o
nome `upaon-desktop-x86_64.iso`. É a mesma imagem: serve para o QEMU, para
o VirtualBox e para gravar num pendrive. Ela é híbrida: o UEFI liga o
`arranque`, e um computador sem UEFI (ou o VirtualBox com o EFI
desmarcado) liga o Limine pelo catálogo El Torito do CD, que lê o núcleo e
o initrd do próprio CD. O GitHub Actions guarda essa
imagem em cada execução (artefato `upaon-desktop-x86_64`), e a página de
baixar a publica quando as chaves de verdade existirem (documento 15).

## 18.2 Testar no VirtualBox, passo a passo

Funciona no VirtualBox 7 para Windows, Linux e macOS com processador Intel
ou AMD.

### Baixar a imagem

1. No GitHub, abra a aba **Actions** do repositório e escolha a última
   execução do **CI** que passou (na `main` ou na PR da Etapa 11).
2. No fim da página, em **Artifacts**, baixe **upaon-desktop-x86_64**.
3. Extraia o `.zip`: dentro está a `upaon-desktop-x86_64.iso`.

### Criar a máquina

1. **Máquina > Nova**.
2. Nome: `Upaon`. Em **Imagem ISO**, escolha a `upaon-desktop-x86_64.iso`.
3. Tipo: **Other**. Versão: **Other/Unknown (64-bit)**.
4. Marque **Pular instalação desassistida**, se aparecer.
5. Em **Hardware**: memória de **1024 MB** (512 MB é o mínimo), até
   **4 processadores** e marque **Habilitar EFI**.
6. Em **Disco rígido**: **Criar um disco rígido virtual agora**, com
   **8 GB** ou mais (o mínimo é 1 GB), tipo **VDI**. O Upaon se instala
   nele (ver "Instalar no disco", abaixo). Para só experimentar pela
   imagem, sem instalar, escolha **Não adicionar um disco rígido
   virtual**.
7. **Finalizar**.

### Ajustar antes de ligar

Em **Configurações** da máquina:

- **Sistema > Placa-mãe**: em **Dispositivo de apontamento**, escolha
  **Tablet USB**: a seta segue o mouse do seu computador, sem prender o
  mouse na janela. O **Mouse PS/2** também funciona, mas aí é preciso
  clicar na janela para entregar o mouse ao Upaon. Deixe **Habilitar EFI**
  marcado e, se aparecer,
  **Habilitar Secure Boot** desmarcado (o gerenciador de boot do Upaon é
  assinado com a chave do Upaon, não com a da Microsoft).
- **Armazenamento**: com o tipo **Other**, o VirtualBox cria a máquina
  com a controladora **IDE**, e o Upaon ainda não tem driver de IDE: ele
  liga pelo CD, mas não enxerga o disco para instalar. Clique no ícone de
  adicionar controladora, escolha **SATA (AHCI)** e arraste para ela o
  disco (`Upaon.vdi`) e o leitor de CD com a ISO. Depois remova a
  controladora IDE, que ficou vazia.
- **Tela**: escolha a controladora **VMSVGA** (o tipo **Other** vem com a
  VBoxVGA).
- **Rede**: o **Adaptador 1** em **NAT**, com o tipo **Intel PRO/1000 MT
  Desktop** (o tipo **Other** vem com a PCnet-FAST III, que o Upaon não
  conhece). A **Rede Paravirtualizada (virtio-net)** também funciona.
- **USB**: marque **Habilitar controladora USB** e escolha **Controladora
  USB 3.0 (xHCI)**. O tablet USB precisa dela; as controladoras 1.1 e 2.0
  o Upaon ainda não conhece.
- **Áudio**: marque **Habilitar áudio** e, em **Controlador de áudio**, escolha **Intel HD Audio** (o Upaon não conhece o ICH AC97). No Upaon, `som teste` toca um tom.

### Ligar

1. **Iniciar**. Aparece o menu do gerenciador de boot, com a marca da
   ZinidTech. Num computador sem o Upaon instalado, ele liga sozinho em
   **Testar o Upaon** (Etapa 12d): a área de trabalho abre sem senha, na
   conta de teste, e nada no computador muda. A barra mostra **Modo de
   teste**, e os arquivos ficam na memória até desligar. Para ir direto ao
   instalador, escolha **Instalar o Upaon** no menu, com as setas. As
   reservas (um processador só, o monitor do núcleo e o Limine) ficam em
   **Opções avançadas**.
2. Depois de instalado (com a ISO ainda no leitor), o menu liga sozinho o
   sistema do disco, e a tela de entrada pede a conta criada no
   instalador.
3. O botão **Upaon.** da barra de baixo abre o menu, com a Calculadora e
   o Terminal.
4. Com o tablet USB, a seta aparece onde o mouse estiver. Com o mouse
   PS/2, clique dentro da janela para o VirtualBox entregar o mouse ao
   Upaon (a seta aparece no meio da tela), e a tecla **Host** (o Ctrl da
   direita, no Windows) solta o mouse de volta para o seu computador.
5. As janelas se movem pela barra de título e mudam de tamanho pelo
   canto (detalhes no [documento 19](19-area-de-trabalho.md)). **Sair**,
   no menu, volta à tela de entrada, e **Desligar** desliga a máquina.

### Se o UEFI não achar o CD ou a máquina parar com "Guru Meditation"

Quando o Windows usa o Hyper-V (por exemplo, com a Integridade de memória,
o WSL 2 ou o Docker), o VirtualBox não consegue usar o VT-x e roda por cima
do Hyper-V, num modo lento. O ícone de uma tartaruga verde aparece na barra
de baixo da janela da máquina, e o `VBox.log` diz "Snail execution mode".
Nos testes de 26 a 28/12/2026 no VirtualBox 7.2.6, nesse modo, apareceram
três problemas, todos já corrigidos:

- O UEFI não achava o CD ("Not Found"): a imagem tinha também um mapa de
  partições da Apple, que confundia o firmware. A imagem agora tem só o
  El Torito e a tabela GPT.
- A máquina parava com "Guru Meditation" ao acordar o segundo processador:
  ver as tabelas do trampolim, acima.
- O `arranque` parava em "saindo do UEFI": ele marcava a memória do núcleo
  com um tipo próprio (que a especificação permite), e o firmware do
  VirtualBox usa o tipo como posição numa tabela dele e cai numa falta de
  página dentro do próprio firmware. Agora toda a memória é pedida como
  `LOADER_DATA`, e o `arranque` guarda à parte quais pedaços são do núcleo.

Para achar problemas assim, o `arranque` escreve cada passo no rodapé da
tela, com a hora, e na porta serial 1. Para guardar a serial num arquivo:
em **Configurações > Portas Seriais > Porta 1**, marque **Habilitar Porta
Serial**, porta **COM1**, modo **Arquivo de saída** (ou **Arquivo Bruto**) e
um caminho completo. O núcleo também escreve lá. Uma falta entre o
`arranque` e o núcleo aparece na tela, com o endereço.

Se algo ainda falhar, a imagem também liga sem UEFI, pelo Limine:

1. Em **Sistema > Placa-mãe**, desmarque **Habilitar EFI**.
2. Ligue. Se a máquina parar ao ligar os processadores, escolha **Upaon (um
   processador só)** no menu, com as setas (no menu do `arranque`, com o
   UEFI, é **Upaon, com um processador só**, em **Opções avançadas**).

Sem o UEFI não há a conferência da assinatura do núcleo nem as gerações do
disco, e o `instalar` não funciona (o sistema instalado liga pelo UEFI).

### Instalar no disco

Pelo instalador com telas (Etapa 12d):

1. Ligue pela imagem em **Testar o Upaon** e toque no ícone **Instalar o
   Upaon**, no canto de cima da área de trabalho (ou escolha **Instalar o
   Upaon** no menu do boot, que abre o instalador na tela inteira).
2. Siga os passos com **Avançar**: idioma e teclado, fuso horário, o disco
   (o disco virtual aparece como `disco0`; marque **Apagar o disco0 e
   instalar o Upaon nele**) e a sua conta (o nome, o usuário, que ele
   sugere a partir do nome, e a senha duas vezes). No resumo, **Instalar**.
   Leva menos de um minuto.
3. No fim, desligue a máquina, tire a ISO do leitor (como no passo 4
   abaixo) e ligue de novo. O Upaon liga pelo disco, prepara o sistema na
   primeira vez e mostra a tela de entrada: entre com o usuário e a senha
   que você criou. A conta de teste `upaon` não existe no sistema
   instalado. A sua conta é do grupo `admin`, que usa o `elevar` com a
   sua senha.

Pelo Terminal, como antes (o disco fica com a conta de teste `upaon`):

1. Com a máquina ligada pela imagem, entre com `upaon` e a senha `upaon`
   e abra o **Terminal** pelo menu.
2. `instalar` lista os discos. O disco virtual do VirtualBox aparece como
   `disco0`.
3. `elevar instalar disco0`, a senha `upaon` e, quando ele pedir, digite
   `apagar disco0`. Leva menos de um minuto.
4. **Desligar**, no menu. Em **Configurações > Armazenamento**, clique na imagem
   (`upaon-desktop-x86_64.iso`) e, no ícone do disco à direita, escolha
   **Remover disco da unidade virtual**.
5. **Iniciar** de novo: o Upaon liga pelo disco. No primeiro boot, ele
   instala os pacotes e cria a geração 1; os arquivos e as contas ficam
   guardados entre um boot e outro.

Se, em vez do menu do Upaon, aparecer uma tela de texto chamada **UEFI
Interactive Shell**, o firmware não tentou o disco: digite `exit`, escolha
**Boot Manager** e, na lista, o disco (**VBOX HARDDISK**). Em
**Configurações > Sistema > Placa-mãe > Ordem de boot**, o **Disco rígido**
precisa estar marcado (vem marcado).

Se algo não funcionar, uma foto da tela do VirtualBox no momento do erro
já ajuda a achar o problema.

## 18.3 O que ainda não funciona

- **Guardar arquivos sem instalar**: ligado pela imagem, sem disco de
  dados, os arquivos ficam só na memória até desligar. Instale num disco
  (18.2) para guardar.
- **O teclado ABNT2 e outros idiomas**: o instalador mostra o idioma e o
  teclado, mas por enquanto só há o português e o teclado americano. O
  fuso horário escolhido vale para o relógio da barra.
- **Instalar ao lado de outro sistema**: o instalador usa o disco inteiro
  e apaga o que houver nele. Dividir o disco com o Windows ou o Linux fica
  para depois.
- **Ler o pendrive ou o CD de onde a imagem ligou**: o núcleo ainda não
  tem drivers de pendrive USB nem de leitor de CD. O instalador não
  precisa deles (ver o instalador, em 18.1).
- **Tirar um pendrive ou a rede pelo USB**: o teclado e o mouse podem
  entrar e sair a qualquer hora (Etapa 12c), mas o disco de um pendrive
  tirado continua na lista até desligar, e a rede pelo USB não volta
  sozinha ao ser ligada de novo.
- **Controladoras USB 1.1 e 2.0** do VirtualBox: só a 3.0 (xHCI).
- **Mudar a resolução** e as **Guest Additions** do VirtualBox: não fazem
  parte da Etapa 11.
- **Som**: desde a Etapa 12, pelo Intel HD Audio ([documento 20](20-som.md)).
- **Bateria, tampa e brilho do notebook**: precisam de um leitor do AML do
  ACPI, que ainda não existe.

O **botão de energia** funciona desde a Etapa 12 (parte 5): no VirtualBox,
**Máquina > Desligar por ACPI** (ou o botão de desligar do próprio PC)
desliga o Upaon como o comando `desligar`, guardando o que estava no disco.
É o botão fixo do ACPI: o núcleo liga o aviso dele nos registros PM1 do
FADT e olha a cada tique; quando o botão é apertado, o núcleo roda o
`desligar`. No ARM, o botão vem com o PinePhone (Etapa 13).

## 18.4 Num pendrive

A mesma imagem pode ser gravada num pendrive (com o Rufus no **modo de
imagem DD**, o balenaEtcher ou o `dd`) e ligada num PC com UEFI, com o
Secure Boot desligado. A tela, o teclado de fábrica de muitos notebooks
(que costuma ser PS/2) e, desde a parte 2, teclados, mouses e telas de
toque USB ligados direto nas portas do PC funcionam. Discos SATA e NVMe
aparecem no `discos`, e o `instalar` instala o Upaon num deles (o disco
inteiro é apagado). Depois, é só tirar o pendrive.

## 18.5 Como os testes automáticos conferem

O `cargo xtask testar` tem uma partida a mais no x86_64, a **2c**, com o
hardware de um PC e do VirtualBox no QEMU: placa de vídeo comum (`-vga
std`), o disco de dados no controlador SATA da máquina `q35`, a placa
`e1000` e o teclado e o mouse PS/2 que a máquina já tem. A partida confere
que:

1. o gerenciador de boot liga a geração em uso pelo disco SATA, e o núcleo
   acha o disco, a placa de rede e o mouse;
2. a nota gravada nas partidas anteriores está no disco;
3. a rede pega endereço pelo DHCP e responde ao `ping`;
4. a calculadora faz 7 + 8 com cliques do mouse, a seta aparece na tela, e
   9 × 3 sai pelo teclado PS/2.

E mais duas, sem o controlador PS/2 (`-machine i8042=off`), com o disco de
dados num NVMe e o controlador USB `qemu-xhci`:

- a **2d**, com o teclado e o tablet USB: entra no console digitando pelo
  teclado USB, lê a nota pelo NVMe, confere o hub e o tablet no `usb`,
  liga e tira dois teclados com o sistema rodando (um numa porta do
  controlador, outro no hub), toca 7 + 8 no tablet e faz 9 × 3 pelo
  teclado;
- a **2e**, com o teclado e o mouse USB: 7 + 8 com cliques do mouse. O
  mouse fica numa partida própria porque, com os dois ligados, o QEMU manda
  o clique para o tablet.

E mais três para o instalador, com a ISO no leitor de CD e um disco SATA
vazio de 1 GiB, como no VirtualBox:

- a **2f** liga pela ISO, recusa instalar sem a confirmação e instala no
  `disco0`;
- a **2g** liga só pelo disco, sem a ISO: o núcleo acha as três
  partições, o `farol` instala os pacotes e cria a geração 1;
- a **2h** liga de novo, e o gerenciador de boot liga a geração 1 do
  disco. No fim, o `e2fsck` confere as partições de pacotes e de dados.

E as mesmas três com um pendrive vazio atrás de um hub USB no lugar do
disco SATA (Etapa 12c): a **2k** instala no pendrive, a **2l** liga por
ele, sem a ISO (numa porta do controlador, porque nem toda versão do
firmware do QEMU liga um pendrive atrás de um hub), e pega endereço e responde ao `ping` pela rede do USB (o
`usb-net` do QEMU, que fala RNDIS, no mesmo hub), e a **2m** liga a geração
1 do pendrive.

E o teste do núcleo "USB: lê o descritor do tablet (HID)" confere a leitura
do descritor de relatório. Desde a parte 3, todas as partidas do x86_64
rodam com dois processadores (`-smp 2`).
