# 7. Celular e smart TV

O Upaon é um sistema para **smartphone e smart TV**, não para computador. Este documento junta o que esse foco muda: o hardware alvo, a camada de hardware, a tela, a entrada, a energia e o que é realista para um projeto de estudo.

## 7.1 Um núcleo, dois perfis

```
┌──────────────────────┐   ┌──────────────────────┐
│  Upaon TV            │   │  Upaon Móvel         │   ← perfil: interface e serviços
│  tela de 10 pés,     │   │  toque, bateria,     │
│  controle remoto     │   │  sensores, rotação   │
└──────────┬───────────┘   └───────────┬──────────┘
           └─────────────┬─────────────┘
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

- O **núcleo**, a **base comum** e a **camada de hardware** são iguais para os dois.
- O **perfil** é um conjunto de pacotes do `upa`: o `perfil-tv` traz a interface de TV e o serviço de controle remoto; o `perfil-movel` traz a interface de toque, o serviço de bateria e os sensores.
- A mesma imagem de desenvolvimento roda no QEMU com qualquer perfil, escolhido no boot.

## 7.2 Hardware alvo

| Fase | Aparelho | Por quê |
|---|---|---|
| Desenvolvimento | **QEMU `virt` aarch64 e QEMU `q35` x86_64** | De graça, com tela (virtio-gpu), toque e teclado (virtio-input), disco e rede virtuais. Testes automáticos no GitHub. |
| Primeira placa real | **Raspberry Pi 4 ou 5** ligado na TV por HDMI | Barato, muito documentado e já faz o papel de uma "TV box". Boot UEFI pelos projetos de firmware da comunidade. |
| Smart TV de verdade | **TV box com chip Amlogic** (família S905) | É o hardware das TV boxes vendidas no Brasil, e boa parte dele tem documentação aberta graças ao Linux. Boot pelo U-Boot, que também oferece UEFI. |
| Celular de verdade | **PinePhone ou PinePhone Pro** | Celulares feitos para sistemas alternativos, com esquemas e documentação públicos e bootloader liberado. |
| x86_64 de verdade | **Mini PC ligado na TV** ou tablet Intel/AMD com UEFI | Boot por pendrive, sem nada travado. Bom para testar o perfil de TV fora do emulador. |

### O que não é realista agora

- **Celulares comuns (Samsung, Motorola, Xiaomi).** O bootloader costuma ser travado, e os drivers de tela, modem, câmera e GPU são fechados e sem documentação. Nem projetos grandes conseguem suporte completo.
- **Smart TVs de marca (LG, Samsung, TCL).** Rodam sistemas travados de fábrica. O caminho é a TV box ligada na TV.
- **Rodar apps de Android.** Exigiria reimplementar o Android inteiro. Os apps do Upaon serão feitos para o Upaon.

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
3. **Interface do perfil**:
   - **TV**: interface de 10 pés (para ver do sofá), com fileiras de apps e conteúdo, navegação por foco com setas, OK e Voltar.
   - **Celular**: tela inicial com ícones, barra de status (bateria, sinal, hora), gestos, teclado na tela e rotação.

## 7.6 Entrada

| Entrada | TV | Celular |
|---|---|---|
| Toque com vários dedos | Não | Sim |
| Controle remoto | Infravermelho, HDMI-CEC (o controle da própria TV), Bluetooth | Não |
| Botões físicos | Liga e desliga | Liga, volume |
| Teclado na tela | Navegado pelo controle | Por toque |
| Teclado e mouse USB/Bluetooth | Sim (útil para desenvolver) | Opcional |

O serviço `entrada` traduz tudo para eventos comuns (tocar, mover foco, OK, Voltar, Início, volume) que os apps recebem. Um app de TV não precisa saber se a seta veio do infravermelho ou do HDMI-CEC.

## 7.7 Energia

Essencial no celular e importante na TV (modo de espera):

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

O programa `ponte`, que roda no computador de desenvolvimento, conecta ao aparelho pela rede ou pelo USB e abre o shell `mare` remoto, copia arquivos e instala pacotes. É o equivalente ao `adb` do Android.
