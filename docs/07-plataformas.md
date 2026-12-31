# 7. Plataformas

O Upaon é **um núcleo do qual se monta um sistema completo, com interface gráfica, para cada plataforma**: celular, smart TV, computador (desktop e notebook), tablet e relógio. Este documento junta o que isso exige: as edições, o hardware alvo, a camada de hardware, a tela, a entrada, a energia e o que é realista para um projeto de estudo.

## 7.1 Um núcleo, uma edição por plataforma

```
┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐
│ Upaon    │ │ Upaon    │ │ Upaon    │ │ Upaon    │ │ Upaon    │  ← edição: interface
│ Móvel    │ │ TV       │ │ Desktop  │ │ Tablet   │ │ Relógio  │    e serviços próprios
└────┬─────┘ └────┬─────┘ └────┬─────┘ └────┬─────┘ └────┬─────┘
     └────────────┴──────┬─────┴────────────┴────────────┘
        ┌────────────────┴────────────────┐
        │  Base comum                     │   ← gráficos, apps, upa, rede, áudio
        ├─────────────────────────────────┤
        │  Camada de hardware (HAL)       │   ← interfaces de tela, toque, energia...
        ├─────────────────────────────────┤
        │  Núcleo Upaon                   │
        ├────────────────┬────────────────┤
        │  arq/aarch64   │  arq/x86_64    │   ← o que depende do processador
        └────────────────┴────────────────┘
```

- O **núcleo**, a **base comum** e a **camada de hardware** são iguais em todas as edições.
- Cada **edição** é um conjunto de pacotes do `upa` (`edicao-movel`, `edicao-tv`, `edicao-desktop`, `edicao-tablet`, `edicao-relogio`) com a interface e os serviços daquela plataforma.
- Os **apps** usam a mesma biblioteca `libtela`, que se adapta ao tamanho da tela e ao tipo de entrada. Um app bem feito roda em mais de uma edição sem mudar o código.
- A mesma imagem de desenvolvimento roda no QEMU com qualquer edição, escolhida no boot.

### O que cada edição exige

| Edição | Papel | Tela e interface | Entrada | Energia | Peças específicas |
|---|---|---|---|---|---|
| **Desktop** (computador e notebook) | **A mais completa**: desenvolver, criar e editar (código, imagem, vídeo, áudio), servidores, e construir e testar apps para todas as outras edições | Janelas sobrepostas, barra de tarefas, vários monitores | Teclado, mouse, touchpad | Ligado na tomada; no notebook, bateria, tampa e brilho | Drivers de PC: USB, NVMe/SATA, áudio, GPU Intel/AMD, impressora (avançado) |
| **Móvel** (smartphone) | Leve e prática: comunicação, fotos, apps do dia a dia | Tela pequena em pé, tela inicial com ícones, barra de status, rotação | Toque com vários dedos, botões, teclado na tela | Bateria, suspensão agressiva | Sensores, vibração, modem (avançado), câmera |
| **TV** | Leve e prática: assistir, ouvir, jogos simples | Tela grande vista de longe (10 pés), navegação por foco | Controle remoto (HDMI-CEC, infravermelho, Bluetooth) | Modo de espera | Som pelo HDMI, decodificação de vídeo por hardware |
| **Tablet** | Prática, com mais espaço: leitura, desenho, estudo | Tela grande de toque, duas janelas lado a lado, rotação | Toque, caneta, teclado acoplável | Bateria, suspensão | Reusa quase tudo da Móvel, com layout de tela grande |
| **Servidor** (VPS, nuvem, máquina de servidor) | Sem interface gráfica: sites, bancos de dados e APIs ligados o tempo todo | Nenhuma tela; console serial e SSH | Teclado só no console; o resto pela rede | Sempre ligado; reinicia sozinho o que cair | Drivers de VPS e nuvem (virtio), NVMe, vários processadores, firewall |
| **Relógio** | A mais leve: hora, notificações, saúde, atalhos para o celular | Tela muito pequena (redonda ou quadrada), mostradores, notificações | Toque, coroa ou botões | Bateria minúscula: tela sempre ligada em modo econômico, quase tudo dormindo | Sensores de saúde, Bluetooth com o celular |

O Desktop é a edição completa, onde se trabalha e se cria, inclusive os apps das outras edições. O Servidor é o Desktop sem a interface gráfica, feito para ficar ligado servindo pela rede (Etapa 22). Celular, TV, tablet e relógio são leves e eficientes: só o necessário fica ligado, e o núcleo de cada uma é compilado sem o que ela não usa (seção 8.1).

### Desktop: a mais completa e a mais difícil

O objetivo do Desktop (decidido em 25/12/2026) é servir para quem quer **editar vídeo, desenvolver jogos, programar apps e trabalhar com office**. É a edição que mais pede do sistema, e a que mais depende de partes que só chegam no fim do plano.

| Uso | O que precisa | Depende de | Etapa |
|---|---|---|---|
| Programar apps | Editor de código, terminal, Git, o compilador Rust e o SDK do Upaon; depois outras linguagens | Portar o compilador Rust e o LLVM (programas grandes em C++), o que pede a biblioteca padrão do Rust para o Upaon e uma libc | 20 |
| Office | Texto, planilha, apresentação e PDF; abrir e salvar `.docx`, `.xlsx` e `.odt`; imprimir | Apps próprios simples dão para começar. Abrir bem os arquivos do Microsoft Office só portando um programa como o LibreOffice | 15 (apps), 21 |
| Desenvolver jogos | Vulkan ou OpenGL, um motor de jogos (como o Godot), controles e áudio com pouco atraso | A aceleração gráfica (19) e portar um motor. Antes disso, só jogos 2D desenhados pelo processador | 19, 21 |
| Editar vídeo | Decodificar e codificar vídeo por hardware, prévia em tempo real, muita memória, disco rápido (NVMe), áudio de vários canais | A aceleração gráfica e de vídeo (19) e codecs (portando o FFmpeg, por exemplo). H.264 e H.265 têm patentes; AV1 e VP9 são livres | 19, 21 |

Sendo honesto: um editor de vídeo, um motor de jogos e uma suíte de office são, cada um, projetos de muitos anos com equipes grandes. Um sistema novo só chega lá em tempo razoável se rodar programas abertos que já existem (FFmpeg, Godot, Blender, LibreOffice, Git, LLVM). Para isso o Upaon precisa de uma camada que imite o Linux para esses programas (seção abaixo).

Decidido em 25/12/2026: o Desktop terá os dois caminhos. Os apps próprios (feitos com a `libtela` e o SDK, instalados pela loja) chegam primeiro, nas Etapas 11, 12 e 15, e servem para o dia a dia. Os programas abertos que já existem chegam pela camada que imita o Linux, na Etapa 21, e servem para o trabalho pesado. Os dois convivem: os programas portados também são pacotes `.upa`, passam pela mesma loja e pedem as mesmas permissões.

Ordem decidida em 25/12/2026: a Desktop vem primeiro, num PC (Etapas 11 e 12), já com periféricos diferentes, como monitor touchscreen; depois a Móvel (Etapa 13). Desde 26/12/2026, o Tablet vem antes da TV: Tablet na Etapa 14, TV na Etapa 16 e Relógio na Etapa 17.

### Como é feita a camada que imita o Linux

Decidido em 26/12/2026, a camada tem duas partes:

- **Do zero, em Rust:** a peça que recebe as chamadas que um programa faria ao núcleo do Linux (abrir arquivo, criar processo, usar a rede, mapear memória) e traduz para as chamadas do Upaon. Nenhum código vem do núcleo do Linux. É o mesmo caminho do primeiro WSL, da Microsoft, e do Linuxulator, do FreeBSD, que também rodam programas do Linux. Por ser escrita do zero, essa peça pode ficar com o código fechado, se o Rayan quiser.
- **Reaproveitado:** as bibliotecas que os programas do Linux esperam encontrar rodam dentro da camada do jeito que são. São a biblioteca C, a musl ou a glibc, e a Mesa para os gráficos. Assim, os programas encontram o ambiente que conhecem.

As licenças dessas bibliotecas permitem levá-las junto num sistema de código fechado, com cuidados:

| Biblioteca | Licença | O que pede |
|---|---|---|
| musl | MIT | Manter o aviso de copyright |
| Mesa | MIT, na maior parte | Manter o aviso de copyright |
| glibc | LGPL 2.1 | Oferecer o código-fonte da própria glibc, com as mudanças que o Upaon fizer nela, e deixar a pessoa trocá-la por outra versão. Por isso ela vai como biblioteca separada, nunca embutida num programa fechado |

Os programas também têm licenças próprias. Para um programa com licença GPL distribuído pela loja, como o Blender, o Upaon precisa oferecer o código-fonte dele, na versão exata que vai no pacote, por exemplo com um link na página do app e a receita no repositório. A camada e o resto do Upaon não precisam abrir o código por isso, porque o programa só conversa com eles pelas chamadas de sistema.

## 7.2 Hardware alvo

| Fase | Aparelho | Por quê |
|---|---|---|
| Desenvolvimento | **QEMU `virt` aarch64 e QEMU `q35` x86_64** | De graça, com tela (virtio-gpu), toque e teclado (virtio-input), disco e rede virtuais. Testes automáticos no GitHub. |
| Primeira máquina real | **Qualquer PC ou notebook x86_64 com UEFI**, com mouse, teclado e, se tiver, monitor touchscreen USB | Boot por pendrive, sem nada travado, e o mesmo x86_64 do QEMU. É onde a Edição Desktop nasce (Etapas 11 e 12). |
| Celular de verdade | **PinePhone ou PinePhone Pro** | Celulares feitos para sistemas alternativos, com esquemas e documentação públicos e bootloader liberado. É o primeiro aparelho ARM (Etapa 13). |
| TV de verdade | **Raspberry Pi 4 ou 5** ligado na TV por HDMI | Barato, muito documentado e já faz o papel de uma "TV box". Boot UEFI pelos projetos de firmware da comunidade (Etapa 16). |
| Smart TV de verdade | **TV box com chip Amlogic** (família S905) | É o hardware das TV boxes vendidas no Brasil, e boa parte dele tem documentação aberta graças ao Linux. Boot pelo U-Boot, que também oferece UEFI. |
| x86_64 de verdade | **Mini PC ligado na TV** ou tablet Intel/AMD com UEFI | Boot por pendrive, sem nada travado. Bom para testar a edição TV fora do emulador. |
| Computador ARM | Notebooks ARM abertos, como o Pinebook Pro | Boot pelo U-Boot com UEFI. A tela começa pelo modo gráfico que o firmware deixa pronto, sem aceleração. |
| Tablet | **PineTab 2** (ARM) ou tablet Intel/AMD com UEFI | Hardware documentado ou sem bootloader travado. |
| Relógio | **QEMU com tela pequena** primeiro | Quase não há relógio aberto com processador que rode o Upaon (ver abaixo). |

### O que não é realista agora

- **Celulares comuns (Samsung, Motorola, Xiaomi).** O bootloader costuma ser travado, e os drivers de tela, modem, câmera e GPU são fechados e sem documentação. Nem projetos grandes conseguem suporte completo.
- **Smart TVs de marca (LG, Samsung, TCL).** Rodam sistemas travados de fábrica. O caminho é a TV box ligada na TV.
- **Rodar apps de Android.** Exigiria reimplementar o Android inteiro. Os apps do Upaon serão feitos para o Upaon.
- **Relógios comuns.** Relógios abertos e baratos, como o PineTime, usam microcontroladores sem MMU, que não rodam um núcleo como o do Upaon. Os relógios que poderiam rodar são travados e sem documentação. A edição Relógio começa no QEMU e espera um hardware aberto aparecer.
- **Aceleração gráfica em PCs.** Os drivers de GPU da Intel, AMD e NVIDIA são enormes. No computador, a edição Desktop começa sem aceleração, desenhando no processador.

## 7.3 Arquiteturas

Quase todo celular e TV box usa processadores ARM de 64 bits (aarch64), então o ARM é a referência do produto. O x86_64 vem junto desde a Etapa 0, para mini PCs, tablets e para desenvolver mais rápido no próprio PC. O núcleo é o mesmo, com uma camada separada para cada processador (ver a seção 1.1).

O que muda entre as duas:

| | aarch64 | x86_64 |
|---|---|---|
| Descoberta de hardware | Árvore de dispositivos (DTB) | Tabelas ACPI e barramento PCI |
| Interrupções | GIC | APIC |
| Temporizador | Temporizador genérico do ARM | APIC e HPET |
| Serial de desenvolvimento | PL011 | COM1 (16550) |
| Proteções do núcleo | UXN/PXN, PAN, PAC, BTI | NX, SMEP, SMAP |
| Firmware | UEFI (EDK2) ou U-Boot com UEFI | UEFI |

O Limine é o carregador de boot nas duas, e os drivers virtio do QEMU (disco, rede, tela, toque) também.

## 7.4 Camada de hardware (HAL)

Cada tipo de peça tem uma interface (*trait* em Rust) no núcleo. O resto do sistema só fala com a interface, nunca com o chip:

| Interface | O que oferece | Drivers previstos |
|---|---|---|
| `Tela` | Resolução, buffer de imagem, troca de quadro sem tremer, brilho | virtio-gpu (QEMU), VideoCore (Raspberry Pi), DRM do Amlogic, painel do PinePhone |
| `Toque` | Pontos de toque com posição, pressão e vários dedos | virtio-tablet (QEMU), controlador Goodix (PinePhone) |
| `Teclas` | Botões físicos, teclado e controle remoto | virtio-keyboard, botões GPIO, receptor infravermelho, HDMI-CEC, Bluetooth |
| `Audio` | Saída e entrada de som | virtio-sound, HDMI, codec do PinePhone |
| `Energia` | Bateria, carregador, suspender e acordar, frequência do processador | PMIC do PinePhone, reguladores do Device Tree |
| `Sensores` | Acelerômetro, giroscópio, luz, proximidade | Sensores do PinePhone |
| `RedeSemFio` | Wi-Fi e Bluetooth | virtio-net no QEMU; Wi-Fi real depois |
| `Armazenamento` | Blocos de dados | virtio-blk, cartão SD e eMMC |
| `Video` | Decodificar H.264, H.265 e VP9 por hardware | Decodificadores do Amlogic e do Raspberry Pi (etapa avançada) |

Um driver diz no Device Tree com que aparelho combina (o campo `compatible`), e o núcleo liga o driver certo sozinho.

## 7.5 Tela e interface gráfica

A linha de comando continua sendo a primeira meta: ela é a ferramenta de desenvolvimento e manutenção (como o `adb shell` do Android). Depois vem a parte gráfica, em camadas:

1. **Compositor `vitral`**: o único programa que desenha direto na tela. Cada app desenha na sua própria área de memória, e o `vitral` junta tudo e manda para a tela 60 vezes por segundo.
2. **Biblioteca de interface `libtela`**: botões, listas, texto, imagens, animações e foco, usada por todos os apps. Começa desenhando no processador e passa a usar a GPU quando houver driver.
3. **Interface da edição**:
   - **Móvel**: tela inicial com ícones, barra de status (bateria, sinal, hora), gestos, teclado na tela e rotação.
   - **TV**: interface de 10 pés (para ver do sofá), com fileiras de apps e conteúdo, navegação por foco com setas, OK e Voltar.
   - **Desktop**: área de trabalho com janelas que se movem e mudam de tamanho, barra de tarefas, menu de apps e atalhos de teclado.
   - **Tablet**: a tela inicial da Móvel em tela grande, com dois apps lado a lado.
   - **Relógio**: mostrador com a hora, notificações e apps de uma tela só, navegados por deslize ou coroa.

## 7.6 Entrada

| Entrada | Móvel | TV | Desktop | Tablet | Relógio |
|---|---|---|---|---|---|
| Toque com vários dedos | Sim | Não | Em telas de toque | Sim | Sim |
| Controle remoto | Não | Infravermelho, HDMI-CEC, Bluetooth | Não | Não | Não |
| Teclado e mouse | Opcional | Opcional | Principal | Teclado acoplável | Não |
| Touchpad | Não | Não | Notebook | Não | Não |
| Caneta | Não | Não | Opcional | Sim | Não |
| Botões físicos e coroa | Liga, volume | Liga | Liga | Liga, volume | Botões e coroa |
| Teclado na tela | Por toque | Navegado pelo controle | Não | Por toque | Não |

O serviço `entrada` traduz tudo para eventos comuns (tocar, clicar, mover foco, OK, Voltar, Início, volume) que os apps recebem. Um app não precisa saber se a seta veio do infravermelho, do HDMI-CEC ou do teclado.

## 7.7 Energia

Essencial no celular, no tablet e no relógio, importante no notebook e na TV (modo de espera):

- **Suspender e acordar**: desligar tela e processador, manter a memória, acordar pelo botão, alarme ou rede.
- **Frequência do processador** sobe e desce conforme o uso (DVFS).
- **Travas de acordado**: um app tocando música pede para o sistema não dormir; o serviço `energia` decide.
- **Bateria**: carga, temperatura, estado do carregador, aviso de bateria fraca.
- Tela apaga sozinha e o brilho se ajusta ao sensor de luz.

## 7.8 Apps

- Um app é um pacote `.upa` com um manifesto que declara as **permissões** que pede (rede, câmera, microfone, localização, arquivos).
- Cada app roda com **um usuário próprio do sistema**, com pasta de dados só sua em `/dados/apps/<app>/`. Um app não lê os dados de outro.
- O usuário aprova as permissões sensíveis na primeira vez que o app precisa delas, e pode tirar depois.
- A loja de apps é o próprio `upa`, com uma interface gráfica por cima.

## 7.9 Desenvolver para um aparelho real

O programa `ponte`, que roda no computador de desenvolvimento, conecta ao aparelho pela rede ou pelo USB e abre o shell `mare` remoto, copia arquivos e instala pacotes. É o equivalente ao `adb` do Android. Os emuladores das edições chegam antes, no SDK da Etapa 15, rodando no computador do desenvolvedor (Linux, Windows e Mac). Quando o Desktop do Upaon puder compilar apps (Etapa 20), o `ponte` e os mesmos emuladores vêm com ele, ao lado do editor de código próprio.

## 7.10 Integração entre aparelhos: Arquipélago

Cada aparelho do usuário é uma ilha, e juntos formam um arquipélago. A ideia é que usar vários aparelhos Upaon seja tão simples quanto usar um só.

| O que o usuário faz | Como funciona |
|---|---|
| Liga um aparelho novo | Entra com a mesma conta Upaon, ou aproxima de um aparelho já seu e confirma um código. O aparelho entra no Arquipélago. |
| Copia no celular e cola no computador | Área de transferência compartilhada. |
| Recebe notificação | Aparece no relógio, no celular e no computador; responder num some dos outros. |
| Manda um arquivo | Arrasta para o nome do aparelho; vai direto pela rede local, sem nuvem. |
| Continua de onde parou | Abre no tablet o documento ou vídeo que estava no celular, no mesmo ponto. |
| Usa o celular como controle | O celular vira controle remoto e teclado da TV. |
| Instala um app | Escolhe em quais aparelhos instalar, a partir de qualquer um deles. |
| Desenvolve um app no Desktop | Compila para todas as edições e manda para o celular ou a TV de teste com um clique. |

O que isso pede do núcleo, e por isso entra no desenho desde já:
- **Identidade do aparelho**: cada aparelho tem um par de chaves gerado no primeiro boot, guardado num lugar que só o núcleo lê. Os aparelhos do mesmo usuário confiam uns nos outros por essas chaves, sem senha trafegando.
- **Canais que atravessam a rede**: a comunicação entre programas (canais e serviços) usa o mesmo formato dentro do aparelho e entre aparelhos. Um app pede "o serviço de notificações do Arquipélago" e não precisa saber se ele está no mesmo aparelho ou no celular ao lado.
- **Descoberta na rede local** (mDNS) e conexão direta e criptografada entre aparelhos.
- **Mesmo formato de app e mesmas chamadas de sistema** em todas as edições (seção 8.1), com pacotes `.upa` para aarch64 e x86_64.
- **Permissões**: um app só usa o Arquipélago se o usuário permitir, como qualquer outra permissão.

Na Etapa 18 o Arquipélago ganha forma; antes disso, as etapas de rede e de apps já deixam as peças prontas.

## 7.11 Imagens para baixar

Cada edição tem a sua imagem para baixar e testar, publicada pelo GitHub Actions nos Releases do repositório, com uma página no GitHub Pages separada por edição. Cada imagem vem com o SHA-256 numa lista assinada com a mesma chave de publicação dos pacotes.

| Imagem | Para quê | Arquivo | A partir da |
|---|---|---|---|
| Teste no QEMU (aarch64) | Experimentar sem instalar nada, no QEMU com UEFI. No x86_64, a imagem do Desktop faz esse papel desde a Etapa 11 | `upaon-qemu-aarch64.iso` | Etapa 9 |
| Desktop para PC | Pendrive num PC ou notebook com UEFI, e máquinas virtuais (QEMU, VirtualBox, VMware) | `upaon-desktop-x86_64.iso` | Etapa 11 (linha de comando e calculadora); com a área de trabalho, Etapa 12 |
| Móvel no PinePhone | Cartão microSD | `upaon-movel-pinephone.img.xz` | Etapa 13 |
| Tablet no PineTab 2 | Cartão microSD | `upaon-tablet-pinetab2.img.xz` | Etapa 14 |
| TV no Raspberry Pi 4 ou 5 | Cartão SD | `upaon-tv-raspberrypi.img.xz` | Etapa 16 |
| Relógio | QEMU com tela pequena | `upaon-relogio-qemu-aarch64.iso` | Etapa 17 |
| Servidor | VPS, nuvem e máquinas virtuais, sem tela | `upaon-servidor-x86_64.iso` e `upaon-servidor-aarch64.img.xz` | Etapa 22 |

As imagens de teste vêm com a conta `upaon` (senha `upaon`), como hoje. As imagens que não são de teste não trazem a autoridade de certificados de desenvolvimento nem as chaves de desenvolvimento.
