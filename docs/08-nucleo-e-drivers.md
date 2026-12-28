# 8. Núcleo para qualquer hardware: drivers, ARM, Intel, AMD e GPUs

O mesmo núcleo vai de um relógio com pouca memória e um núcleo de processador até um computador com muitos núcleos, vários monitores e placa de vídeo. Este documento diz como o núcleo é desenhado desde já para isso, e o tamanho real do trabalho com drivers, principalmente de GPU.

## 8.1 Princípios do núcleo

1. **Um núcleo, montado por edição.** O código é um só. Na compilação, cada edição liga só o que precisa (recursos do Cargo, como `edicao-relogio` ou `edicao-desktop`). O núcleo do relógio não carrega driver de NVMe nem de placa de vídeo, e fica pequeno.
2. **Drivers carregados conforme o hardware.** O núcleo descobre o que existe (árvore de dispositivos no ARM, ACPI e PCI no PC, USB nos dois) e carrega o driver que combina, como um módulo assinado. Uma mesma imagem do Desktop roda em PCs diferentes.
3. **Interface estável para drivers.** Todo driver fala com o núcleo por uma interface Rust documentada e versionada (`libdriver`): memória para DMA, interrupções, temporizadores, registro em barramento. Mudanças no núcleo não quebram os drivers.
4. **Drivers grandes fora do núcleo.** Drivers pequenos e críticos (temporizador, interrupções, serial, armazenamento simples) rodam dentro do núcleo. Drivers enormes e de risco, como **GPU, Wi-Fi e Bluetooth**, rodam como **processos de driver isolados**, protegidos pela IOMMU (a peça que impede um dispositivo de escrever onde não deve). Se um driver de GPU travar, ele reinicia sem derrubar o sistema. Isso é o meio-termo entre o monolítico e o micronúcleo (ver seção 1.2).
5. **Vários núcleos de processador desde cedo.** O agendador já nasce pensando em vários núcleos (SMP) e em processadores com núcleos de tamanhos diferentes (os big.LITTLE do ARM e os P-cores e E-cores da Intel), mandando tarefas leves para os núcleos econômicos.
6. **Energia em todo lugar.** Toda interface de driver tem "suspender" e "acordar". O relógio e o celular dependem disso, e o notebook também.
7. **Mesma interface para apps em todas as edições.** As chamadas de sistema e o formato de app são iguais em todas as edições e arquiteturas. É isso que permite a integração entre aparelhos (seção 7.10) e que o Desktop construa apps para todos.

## 8.2 Processadores

| Família | O que muda para o núcleo |
|---|---|
| **ARM** (Broadcom no Raspberry Pi, Amlogic nas TV boxes, Rockchip e Allwinner no Pine, Qualcomm e MediaTek nos celulares comerciais) | Cada fabricante de chip tem seus próprios controladores de relógio, energia, pinos e reset, descritos na árvore de dispositivos. Cada família nova de chip pede um conjunto desses drivers. |
| **Intel** | Gerência de frequência pelo ACPI (CPPC) e pelo `intel_pstate`, IOMMU VT-d, atualização de microcódigo, núcleos P e E nos modelos recentes. |
| **AMD** | Gerência de frequência pelo ACPI (CPPC) e pelo `amd-pstate`, IOMMU AMD-Vi, atualização de microcódigo. |

Intel e AMD usam o mesmo conjunto de instruções (x86_64), então a maior parte do núcleo é igual para os dois; mudam a energia, a IOMMU e o microcódigo. No ARM, a variedade está nos chips de cada fabricante, não no processador.

## 8.3 Ordem dos drivers

| Grupo | Drivers | Quando |
|---|---|---|
| Base em todo hardware | Serial, temporizador, interrupções, memória, tela simples do UEFI | Etapas 0 a 2 |
| Virtuais (QEMU) | virtio-blk, virtio-net, virtio-gpu, virtio-input, virtio-sound | Etapas 5 a 10 |
| PC | Teclado e mouse PS/2, SATA (AHCI), rede Intel PRO/1000 (também a do VirtualBox), PCI Express, USB (xHCI), telas de toque USB (HID), NVMe, áudio HDA, ACPI (bateria, tampa, botões) | Etapas 11 e 12 (PS/2, AHCI e PRO/1000 na parte 1 da 11; pontes PCI Express, NVMe e USB xHCI com HID na parte 2) |
| PCs reais | Hubs USB, pendrive e HD externo (USB mass storage), rede Realtek RTL8111/8125 e Intel I219, I210/I211 e I225/I226, internet pelo USB (CDC-NCM, CDC-ECM, RNDIS), codecs do som HDA. Lista por prioridade no [documento 23](23-drivers-para-pcs.md) | Etapa 12c |
| ARM | Allwinner e Rockchip (PinePhone, PineTab, Pinebook), Raspberry Pi (VideoCore, SD, USB), Amlogic | Etapas 13, 14 e 16 |
| Rede sem fio | Wi-Fi e Bluetooth com firmware do fabricante: Intel primeiro, depois MediaTek e Realtek, Broadcom por último ([documento 23](23-drivers-para-pcs.md)) | Depois da Etapa 15 |
| GPU | Ver seção 8.4 | Em fases, das Etapas 10 a 19 |

## 8.4 GPUs: o tamanho real do trabalho

O driver de placa de vídeo é a maior peça de qualquer sistema operacional. Para ter uma ideia: no Linux, só o driver da AMD tem milhões de linhas, e a parte que compila shaders e oferece Vulkan e OpenGL (o Mesa) tem outros milhões. Sem aceleração da GPU, a interface funciona, mas desenhada pelo processador: boa para 2D simples, ruim para jogos, vídeo em alta resolução e efeitos.

Uma GPU tem duas partes:
- **Tela (display):** ligar monitores, escolher resolução, trocar quadros sem tremer. É a parte menor.
- **Aceleração (3D e vídeo):** gerenciar a memória da GPU, enviar comandos, compilar shaders, decodificar vídeo. É a parte enorme.

| Fabricante | Documentação | Dificuldade |
|---|---|---|
| **Intel** (integrada) | Manuais públicos completos | Alta, mas a mais acessível entre os PCs. Presente na maioria dos notebooks. |
| **AMD** (Radeon) | Documentação pública e driver aberto de referência | Muito alta: driver enorme, precisa carregar firmware da AMD. |
| **NVIDIA** | Driver do núcleo aberto, mas depende de um firmware grande da NVIDIA | Muito alta. Fica por último. |
| **Raspberry Pi** (VideoCore, V3D) | Documentada | A menor GPU real; boa primeira GPU. |
| **ARM Mali** (Amlogic, Rockchip) | Sem documentação oficial; drivers abertos feitos por engenharia reversa | Alta. Necessária para TV box e Pine. |
| **Adreno** (Qualcomm) | Sem documentação; engenharia reversa | Muito alta, e só importa para celulares comerciais. |

### Estratégia em fases

1. **Tela simples em qualquer hardware**: usar o modo gráfico que o UEFI deixa pronto. Funciona em todo PC e placa, sem driver de GPU. (Etapa 1)
2. **GPU virtual**: virtio-gpu no QEMU, primeiro 2D e depois 3D pelo próprio QEMU. Permite fazer o compositor e a `libtela` com aceleração antes de existir driver real. (Etapa 10)
3. **Primeira GPU real com tela**: troca de resolução e vários monitores na Intel integrada e no VideoCore do Raspberry Pi. (Etapas 11, 12 e 14)
4. **Aceleração 3D aproveitando o Mesa**: o Mesa é uma biblioteca aberta (licença MIT) que roda fora do núcleo e já foi levada para outros sistemas que não são Linux. O Upaon escreve a parte do núcleo (memória da GPU, envio de comandos, tela) e oferece ao Mesa a interface que ele espera. Assim o Upaon ganha Vulkan e OpenGL sem reescrever milhões de linhas de compiladores de shader. Ordem: Intel, AMD, Raspberry Pi (V3D), Mali. (Etapa 19)
5. **Decodificação de vídeo por hardware**: para a TV e o celular, nos decodificadores do Amlogic, do Raspberry Pi e da Intel. (Etapas 16 e 19)

Escrever tudo do zero, inclusive a parte do Mesa, não é viável para uma pessoa. Reaproveitar o Mesa não faz do Upaon um Linux: o núcleo, os drivers do núcleo e o sistema continuam sendo do Upaon.

## 8.5 Como aprender a lidar com hardware

- Começar sempre pelo QEMU, onde dá para depurar passo a passo, e só depois ir para a placa real.
- Ler o código dos drivers abertos do Linux e do BSD como referência de como o hardware funciona (sem copiar código, por causa das licenças).
- Ter um aparelho de cada família à mão: Raspberry Pi (ARM Broadcom), um PC com Intel, um PC com AMD, um aparelho Pine (ARM Rockchip ou Allwinner).
- Testar cada driver com uma serial ligada, para ver os registros do núcleo mesmo quando a tela não funciona.

## 8.6 Memória do núcleo

Desde a Etapa 2, o Upaon monta as próprias tabelas de páginas e para de usar as do Limine. O espaço virtual do núcleo é igual nas duas arquiteturas, sempre na metade alta:

| Região | Onde começa | Para quê |
|---|---|---|
| Mapa direto da RAM | o endereço que o Limine informa (`0xffff_8000_0000_0000` no x86_64, `0xffff_0000_0000_0000` no ARM) | Ler e escrever qualquer página física, sem mapear antes |
| Heap do núcleo | `0xffff_c000_0000_0000` | `Box`, `Vec` e `String`; cresce até 64 GiB |
| Área de testes | `0xffff_d000_0000_0000` | Usada pelos testes do núcleo |
| Registros de hardware | `0xffff_e000_0000_0000` | Cada driver pede o mapa dos registros do dispositivo dele, sem cache |
| Pilhas do núcleo | `0xffff_f000_0000_0000` | Uma pilha de 32 KiB por processo, com 32 KiB sem mapa embaixo para pegar estouro |
| Imagem do núcleo | `0xffff_ffff_8000_0000` | Código e dados do núcleo |

Desde a Etapa 3, cada processo tem a própria metade baixa, e a metade alta continua a mesma em todos (ver o [documento de processos](09-processos.md)). O processo 0, o próprio núcleo, tem a metade baixa vazia.

Regras que valem para qualquer driver:

1. Registros de hardware só por `memoria::mapear_dispositivo`, nunca pelo mapa direto, para não ficarem na cache.
2. Memória para DMA vem de `memoria::fisica::alocar_alinhado`, que entrega páginas seguidas e alinhadas.
3. Nada é executável e gravável ao mesmo tempo.

