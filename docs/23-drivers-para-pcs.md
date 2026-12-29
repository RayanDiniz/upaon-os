# 23. Drivers para PCs de verdade

Até a Etapa 12, o Upaon tem os drivers do hardware que as máquinas virtuais imitam. Este documento lista, por prioridade, os drivers que fazem o Upaon ligar e ficar usável na maioria dos PCs e notebooks, e diz em que etapa cada grupo entra. A pesquisa é de 28/12/2026, e o Rayan aprovou no mesmo dia a parte "PCs reais" no plano (a [Etapa 12c](06-etapas.md)).

A conclusão: o que mais rende são padrões abertos, não drivers de fabricante. Wi-Fi e placa de vídeo cobrem muita gente, mas são o trabalho mais longo e dependem de firmware dos fabricantes.

## O que o Upaon já tem

Barramento PCI, discos SATA (AHCI) e NVMe, a placa de rede Intel PRO/1000 nos modelos que as máquinas virtuais imitam (82540EM e 82545, ids `100E` e `100F`), as placas de rede dos PCs (Intel I219 e parecidas, 82574, I210, I211, I225 e I226, e Realtek RTL8111/8168 e RTL8125, na Etapa 12c; só as que o QEMU imita foram testadas), USB xHCI com teclado, mouse, tablet e tela de toque HID, hubs USB (Etapa 12c) e pendrives e HDs externos pelo Bulk-Only (Etapa 12c), a rede pelo USB (RNDIS, CDC-ECM e CDC-NCM, Etapa 12c; só o RNDIS testado, no QEMU), teclado e mouse PS/2, a tela que o UEFI deixa pronta, o som Intel HD Audio (com as saídas dos codecs dos PCs na Etapa 12c), o botão de energia e o desligar pelo ACPI, vários processadores e os virtio (disco, rede, vídeo, entrada e sorteio).

## Ordem, da que cobre mais máquinas para a que cobre menos

1. **Hubs USB no xHCI.** Muitos teclados, mouses e portas internas de placas-mãe ficam atrás de um hub.
2. **Rede Realtek RTL8111/8168 e RTL8125.** Uma família só, perto de 44% das placas de rede cabeada na amostra do linux-hardware.org.
3. **Rede Intel dos PCs (I219 e 82579, I210/I211, I225/I226).** São outras famílias, não as que o driver `e1000` de hoje reconhece.
4. **Pendrive e HD externo (USB mass storage, BOT e UASP).**
5. **Internet pelo USB (CDC-NCM, CDC-ECM e RNDIS).** Celular ancorado e adaptadores USB de rede, sem driver de fabricante.
6. **Leitor de AML do ACPI**, e com ele o touchpad e a tela de toque I2C-HID, a bateria, a tampa e o brilho.
7. **Codecs do som HDA** (Realtek ALC e parecidos): cada notebook liga os pinos de um jeito.
8. **Wi-Fi:** Intel primeiro, depois MediaTek e Realtek.
9. **Tela da Intel integrada** (resolução e vários monitores), depois AMD e por último NVIDIA.

## Classes genéricas

| Driver | O que cobre | Documentação | Dificuldade | No Upaon |
|---|---|---|---|---|
| Tela do UEFI (GOP) | Imagem em qualquer PC com UEFI | Especificação UEFI pública | Baixa | Tem |
| USB xHCI com hubs | Todas as portas USB | [xHCI 1.2c e 2.0](https://www.intel.com/content/www/us/en/products/docs/io/universal-serial-bus/universal-serial-bus-specifications.html), públicas | Média | Tem, com hubs e aparelhos ligados e tirados com o sistema rodando (Etapa 12c) |
| USB HID | Teclado, mouse, tablet, toque, controle de jogo | [HID 1.11](https://usb.org/node/1826) | Baixa | Tem |
| USB mass storage (BOT e UASP) | Pendrive, HD externo, leitor de cartão | USB-IF | Baixa a média | Não |
| USB rede (CDC-NCM, CDC-ECM, RNDIS) | Celular ancorado, adaptadores USB de rede | USB-IF; a Microsoft recomenda NCM no lugar de RNDIS ([classes USB do Windows](https://learn.microsoft.com/windows-hardware/drivers/usbcon/supported-usb-classes)) | Média | Tem (Etapa 12c) |
| SATA (AHCI) | 46% dos discos na amostra | [AHCI 1.3.1](https://www.intel.com/content/www/us/en/io/serial-ata/serial-ata-ahci-spec-rev1-3-1.html) | Média | Tem |
| NVMe | 45% dos discos na amostra, e as VPS | [NVMe Base 2.0e](https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-2.0e-2024.07.29-Ratified.pdf) | Média | Tem |
| SD e eMMC (SDHCI) | Notebooks baratos, leitores SD, Pine e Raspberry Pi | SD Association (não conferida) | Média | Não |
| Som HD Audio | Quase todo PC, inclusive o som do HDMI | [HDA 1.0a](https://www-ssl.intel.com/content/www/us/en/standards/high-definition-audio-specification.html) | Média a alta nos codecs | Tem o controlador |
| Leitor de AML do ACPI | Bateria, tampa, brilho, botões, temperatura, suspender, achar os dispositivos I2C | Especificação ACPI pública | Alta | Só tabelas e desligar |
| I2C-HID e controladores I2C | Touchpad e tela de toque de notebooks; o touchpad de precisão do Windows usa HID sobre I2C, USB ou SPI ([Microsoft](https://learn.microsoft.com/sv-se/windows-hardware/design/component-guidelines/touchpad-device-bus-connectivity)) | [HID over I2C](https://learn.microsoft.com/en-us/previous-versions/windows/hardware/design/dn642101(v=vs.85)) | Média, depende do AML | Não |
| PS/2 (i8042) | PCs antigos, teclado interno de muitos notebooks | Bem conhecido | Baixa | Tem |
| USB Bluetooth | Adaptadores e o Bluetooth embutido | Bluetooth SIG e USB-IF | Alta | Não |
| USB áudio e webcam (UAC, UVC) | Fones USB, webcams | USB-IF | Média | Não |
| virtio | VPS com KVM e o QEMU | [virtio 1.3](https://docs.oasis-open.org/virtio/virtio/v1.3/virtio-v1.3.html) | Baixa a média | Tem a maior parte |

## Drivers de fabricante

As porcentagens vêm do [relatório Trends do linux-hardware.org](https://gh.r-mj.com/linuxhw/Trends) de dezembro de 2025 (7.050 computadores com Linux, uma cópia do relatório do site).

| Grupo | Família | Fatia na amostra | Documentação e firmware |
|---|---|---|---|
| Rede cabeada | Realtek RTL8111/8168, RTL8125, RTL8126 | 34,19%, 9,5% e 1,34%; Realtek no total, 54,95% | Sem datasheet público, segundo o mantenedor do driver do Linux ([netdev](https://lore.kernel.org/netdev/c60e31ad-ddc6-4c93-83d3-d1255927c5d4@gmail.com/T/)); alguns chips pedem firmware para o PHY |
| Rede cabeada | Intel I219 e 82579 | 1,61% e 2,48% | [Datasheet do I219](https://www.intel.com/content/www/us/en/content-details/612523/intel-ethernet-connection-i219-datasheet.html), público; sem firmware |
| Rede cabeada | Intel I211, I225-V, I226-V | 1,93%, 1,92% e 1,79%; Intel no total, 27,58% | Datasheets da Intel (não conferidos); sem firmware |
| Rede cabeada | Realtek RTL8153 (adaptador USB) e RTL810x (PCs antigos) | 3,45% e 3,4% | Como a Realtek acima |
| Wi-Fi | Intel AX200, AX210, 8265, AX201, 7265 | Intel no total, 43,89% | Firmware: pode redistribuir sem mudar, proíbe engenharia reversa, e a licença de patente cobre o uso sozinho ou com um sistema de código aberto aprovado ([licença](https://kernelsources.org/source/xref/freebsd/sys/contrib/dev/iwlwififw/LICENCE.iwlwifi_firmware?a=true)) |
| Wi-Fi | Realtek RTL8821CE, RTL8822CE, RTL8852BE | Realtek no total, 17,68% | Licença do firmware não conferida |
| Wi-Fi | MediaTek MT7922, MT7921 | MediaTek no total, 11,86% | Firmware: pode redistribuir para uso com chips MediaTek, só não dentro do núcleo Linux ([licença](https://chromium.googlesource.com/chromiumos/third_party/linux-firmware/+/HEAD/LICENCE.mediatek)) |
| Vídeo | Intel integrada | 41,32% | [Manuais públicos](https://www.intel.com/content/www/us/en/docs/graphics-for-linux/developer-reference/1-0/hardware-specs.html), do 965/G35 até a 11ª geração |
| Vídeo | AMD Radeon | 29,03% | Só os manuais do conjunto de instruções, RDNA 1 a 4 ([GPUOpen](https://gpuopen.com/amd-isa-documentation)); precisa de firmware da AMD |
| Vídeo | NVIDIA | 27,78% | Driver do núcleo aberto em MIT/GPLv2, e a Blackwell em diante só tem o aberto ([NVIDIA](https://download.nvidia.com/XFree86/Linux-x86_64/595.84/README/kernel_open.html)); depende do firmware GSP |
| Bluetooth | Intel, Realtek | 44,05% e 11,52% | Chegam pela classe USB, mas costumam pedir firmware (não conferido) |

O Wi-Fi pede, além do driver de cada chip, uma pilha 802.11 e um cliente WPA2/WPA3 do próprio Upaon, que servem para todos os chips. Os touchpads (Synaptics, Elan e outros) entram pelo I2C-HID genérico, sem driver por fabricante.

A amostra é de quem usa Linux e tende a ter mais máquinas antigas e Intel integrada. Na [pesquisa do Steam de novembro de 2026](https://store.steampowered.com/hwsurvey/Steam-Hardware-Software-Survey-Welcome-to-Steam), a placa mais comum é a NVIDIA RTX 5070 (3,68%), então entre jogadores a NVIDIA pesa mais.

## Licenças e um Upaon fechado

- As especificações das classes genéricas são públicas, e um driver escrito a partir delas pode ser fechado.
- Os drivers do Linux são GPL: servem para ler como o hardware funciona, sem copiar código (seção 8.5 do [documento 8](08-nucleo-e-drivers.md)). Drivers do FreeBSD e o driver aberto da NVIDIA (MIT) podem ser aproveitados mantendo o aviso de licença.
- Firmware Intel Wi-Fi: com o Upaon fechado, perguntar à Intel ou a um advogado antes de distribuir, por causa da licença de patente.
- Firmware MediaTek: pode ir no Upaon.
- Firmware Realtek, AMD, NVIDIA e Bluetooth: licenças ainda não lidas.

## Em que etapa cada grupo entra

| Etapa | Drivers |
|---|---|
| 12c, PCs reais | Hubs USB, pendrive e HD externo, rede Realtek RTL8111/8125 e Intel I219, I210/I211 e I225/I226, internet pelo USB, codecs do som HDA |
| 12, parte do notebook (quando houver notebook para testar) | Leitor de AML, bateria, tampa, brilho, I2C-HID, SD e eMMC, tela da Intel com vários monitores |
| 13 e 14 | SD e eMMC, Allwinner e Rockchip, o Wi-Fi do aparelho |
| Depois da 15 | Pilha Wi-Fi e WPA, Wi-Fi Intel, depois MediaTek e Realtek; Bluetooth |
| 19 | Aceleração Intel, depois AMD, NVIDIA por último |
| 21 | Fones e microfones USB (UAC), webcam (UVC), controles de jogo |
| 22 | virtio-scsi e console; as placas virtuais das nuvens (Azure, AWS, VMware) ainda não foram pesquisadas |

## O que não foi confirmado

- O total por fabricante de GPU e de processador no Steam.
- A separação entre desktops e notebooks no linux-hardware.org.
- As licenças dos firmwares Realtek, AMD, NVIDIA e Bluetooth, e os datasheets do I210/I211 e I225/I226.
- Que o touchpad I2C é achado pelo ACPI (id `PNP0C50`), como no Linux.
