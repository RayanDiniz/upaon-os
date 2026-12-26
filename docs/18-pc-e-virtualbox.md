# 18. O Upaon num PC e no VirtualBox (Etapa 11)

Até a Etapa 10, o Upaon só conhecia os dispositivos virtio, que o QEMU
oferece. Um PC de verdade e o VirtualBox usam outros: a tela que o UEFI
deixa pronta, o teclado e o mouse PS/2, o disco SATA e uma placa de rede
Intel. A Etapa 11 traz esses drivers em partes:

| Parte | O que entra | Situação |
|---|---|---|
| 1 | Tela do UEFI, teclado e mouse PS/2, disco SATA (AHCI), rede Intel PRO/1000 e a imagem `upaon-desktop-x86_64.iso` | Feita em 26/12/2026 |
| 2 | USB (xHCI) com teclado, mouse e telas de toque USB, e discos NVMe | Próxima |
| 3 | Vários processadores ao mesmo tempo | Depois da 2 |
| 4 | Instalador: prepara um disco vazio e instala o Upaon nele, para ligar sem a imagem | Depois da 3 |

Com a parte 1, a imagem liga no VirtualBox com as configurações deste
documento e abre a calculadora pelo mouse e pelo teclado.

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

### A imagem do Desktop

O `cargo xtask compilar` gera, além da `upaon-x86_64.iso`, uma cópia com o
nome `upaon-desktop-x86_64.iso`. É a mesma imagem: serve para o QEMU, para
o VirtualBox e para gravar num pendrive. O GitHub Actions guarda essa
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
5. Em **Hardware**: memória de **1024 MB** (512 MB é o mínimo), **1
   processador** (o Upaon ainda usa um só) e marque **Habilitar EFI**.
6. Em **Disco rígido**: **Não adicionar um disco rígido virtual**. O Upaon
   ainda não formata discos sozinho (ver 18.3).
7. **Finalizar**.

### Ajustar antes de ligar

Em **Configurações** da máquina:

- **Sistema > Placa-mãe**: em **Dispositivo de apontamento**, escolha
  **Mouse PS/2**. Deixe **Habilitar EFI** marcado e, se aparecer,
  **Habilitar Secure Boot** desmarcado (o gerenciador de boot do Upaon é
  assinado com a chave do Upaon, não com a da Microsoft).
- **Tela**: a controladora **VMSVGA**, que já vem escolhida, serve.
- **Rede**: o **Adaptador 1** em **NAT**, com o tipo **Intel PRO/1000 MT
  Desktop**, que já vem escolhido. A **Rede Paravirtualizada (virtio-net)**
  também funciona.
- **Áudio** e **USB**: podem ficar como estão; o Upaon ainda não usa.

### Ligar

1. **Iniciar**. Aparece o menu do gerenciador de boot, com a marca da
   ZinidTech, e o Upaon liga sozinho em **Upaon, da imagem de boot**.
2. Entre com o usuário `upaon` e a senha `upaon`.
3. Para abrir a calculadora: `elevar vitral calculadora` e a senha
   `upaon` de novo.
4. Clique dentro da janela para o VirtualBox entregar o mouse ao Upaon. A
   seta aparece no meio da tela. A tecla **Host** (o Ctrl da direita, no
   Windows) solta o mouse de volta para o seu computador.
5. **Esc** fecha a calculadora e volta ao terminal. `desligar` desliga a
   máquina.

Se algo não funcionar, uma foto da tela do VirtualBox no momento do erro
já ajuda a achar o problema.

## 18.3 O que ainda não funciona

- **Guardar arquivos**: sem um disco com o sistema de arquivos ext2 de
  rótulo `upaon-dados`, o Upaon roda direto da imagem, e os arquivos ficam
  só na memória até desligar. O driver SATA já lê e escreve, mas o
  instalador, que prepara um disco vazio, chega na parte 4.
- **Mouse USB e tablet USB** do VirtualBox: parte 2. Por isso o mouse é o
  PS/2, e é preciso clicar na janela para entregar o mouse.
- **Vários processadores**: parte 3. Com mais de um, o Upaon usa só o
  primeiro.
- **Mudar a resolução** e as **Guest Additions** do VirtualBox: não fazem
  parte da Etapa 11.
- **Som**: Etapa 12.

## 18.4 Num pendrive

A mesma imagem pode ser gravada num pendrive (com o Rufus no **modo de
imagem DD**, o balenaEtcher ou o `dd`) e ligada num PC com UEFI, com o
Secure Boot desligado. Com a parte 1, a tela e o teclado de fábrica de
muitos notebooks já funcionam. Teclado, mouse e telas de toque USB chegam
com a parte 2.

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
