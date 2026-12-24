# 6. Etapas

Cada etapa termina com um marco que dá para testar, nas duas arquiteturas (aarch64 e x86_64). Os testes rodam no QEMU sem janela, dentro do GitHub Actions, lendo o que o sistema escreve na serial. Uma etapa só começa depois da anterior aprovada.

As etapas 0 a 9 constroem o núcleo e a linha de comando, que servem para todas as edições. As etapas 10 a 14 trazem a parte gráfica, o hardware real e as edições TV e Móvel. As etapas 15 a 17 trazem as edições Desktop, Tablet e Relógio, e as 18 a 20 a integração, a aceleração gráfica e o Desktop como estação de desenvolvimento.

## Etapa 0 — Ambiente

- Workspace Rust, `rust-toolchain.toml`, `cargo xtask` com `compilar`, `rodar` e `testar`.
- Imagens de boot UEFI com o Limine para as duas arquiteturas: QEMU `virt` com o firmware EDK2 de ARM e QEMU `q35` com o OVMF.
- GitHub Actions compilando e ligando as duas imagens a cada PR.
- A versão x86_64 já feita na PR da Etapa 0 é aproveitada; falta acrescentar a aarch64 e a opção `--arq` no xtask.
- **Marco:** `cargo xtask testar` passa no GitHub Actions: o Upaon liga no QEMU das duas arquiteturas e escreve `Upaon iniciado` na serial.

## Etapa 1 — Ligar e mostrar um prompt

- Texto na tela que o firmware deixa pronta, com a fonte 8x8 (crate `font8x8`, domínio público) e a tela de abertura da ZinidTech.
- Interrupções e relógio: tabela de vetores, GIC v2 e temporizador genérico no ARM; IDT, 8259 e PIT no x86_64 (com o APIC local só passando as interrupções do 8259).
- Entrada: serial nas duas arquiteturas e teclado PS/2 no x86_64. O teclado no ARM (virtio-keyboard) fica para a Etapa 10, junto com o toque.
- Monitor do núcleo com o prompt `upaon>` e os comandos `ajuda`, `ver`, `mem`, `tempo`, `eco`, `limpar`, `reiniciar` e `desligar`.
- Nesta etapa, os endereços de dispositivos do QEMU `virt` (serial, GIC) ficaram fixos no código; a Etapa 2 trocou isso pela leitura da árvore de dispositivos e do ACPI. O APIC completo e o I/O APIC entram na Etapa 3, com vários núcleos.
- **Marco:** o QEMU mostra a tela da ZinidTech e o prompt; digitar `ver` mostra a versão. No GitHub Actions, o teste envia `ver` pela serial, confere a resposta e a tela, e manda `desligar`, que fecha o QEMU.

## Etapa 2 — Memória e erros

- Gerenciador de memória física, tabelas de páginas da MMU, heap do núcleo.
- Leitura da árvore de dispositivos (ARM) e das tabelas ACPI (x86_64), no lugar dos endereços fixos da Etapa 1.
- Tela de erro do núcleo (com o registro do erro na serial).
- Testes do núcleo rodando dentro do QEMU.
- **Marco:** testes de alocação passam; um erro proposital mostra a tela de erro em vez de travar.

Como ficou:

- Páginas físicas por mapa de bits, com pedidos de várias páginas seguidas e alinhadas (os drivers vão usar para DMA).
- Tabelas de páginas montadas pelo Upaon, com o mesmo código nas duas arquiteturas (só o formato da entrada muda, em `arq/*/mmu.rs`). Código só leitura e executável, dados sem execução, registros de hardware sem cache e a tela com escrita combinada. A metade baixa do espaço de endereços fica vazia, para os programas da Etapa 3. O mapa do espaço do núcleo está na seção 8.6.
- Heap que cresce sozinho, pedindo páginas novas quando falta espaço.
- ARM: serial PL011, GIC v2, temporizador e o jeito de chamar o firmware de energia (PSCI) vêm da árvore de dispositivos. No QEMU, a máquina `virt` roda com `acpi=off`, porque com ACPI ligado o firmware entrega tabelas de servidor e não a árvore, que é o que celulares e TVs usam.
- x86_64: APIC local, I/O APICs, processadores, desligar e reiniciar vêm do ACPI (MADT, FADT e o objeto `\_S5_` do DSDT). O `desligar` já usa o que foi lido, em vez da porta fixa do QEMU.
- Tela de erro com o que aconteceu e onde, e o registro na serial. Os comandos `erro` e `erro memoria` provocam um erro de propósito.
- O comando `testes` roda 7 testes do núcleo (páginas físicas, tabelas de páginas e heap). O `cargo xtask testar` liga cada arquitetura três vezes: comandos e testes, `erro` e `erro memoria`.

Ficou para depois:

- GIC v3, usado em muitos celulares: entra junto com os vários núcleos (Etapa 3) ou com o primeiro aparelho que precisar.
- Reaproveitar a memória que o Limine usou (as tabelas e a pilha dele): exige GDT, pilha e tabelas próprias para cada processador, na Etapa 3.
- Interpretar o AML do ACPI (bateria, botões, tampa do notebook): Etapa 15, com o Desktop.

## Etapa 3 — Processos

- Modo usuário (EL0 no ARM, anel 3 no x86_64), chamadas de sistema (`svc` e `syscall`), agendador preemptivo.
- Leitor de ELF e initrd em `tar`.
- `libupaon` com as primeiras chamadas.
- **Marco:** o programa `ola` roda em modo usuário, escreve na tela e termina; dois programas rodando ao mesmo tempo alternam a saída.

## Etapa 4 — Shell e comandos básicos

- `farol` como PID 1, `mare`, `base` e `diario`.
- VFS com `ramfs`, `tarfs` e `infofs`.
- Canais (pipes) e redirecionamento.
- **Marco:** `ls`, `cat`, `echo`, `ps`, `kill` e `ps | grep mare` funcionam; o prompt já é um programa, não o núcleo.

## Etapa 5 — Armazenamento e arquivos

- Camada de hardware de armazenamento, driver virtio-blk, ext2 com leitura e escrita, `mount`.
- Editor `editar`.
- **Marco:** criar um arquivo com o `editar`, reiniciar o QEMU e o arquivo continuar lá.

## Etapa 6 — Usuários e permissões

- `login`, `contas`, `senha`, `quem`, `elevar`, `chmod`, `chown`.
- Proteções da seção 5.2 nas duas arquiteturas (W^X, PAN no ARM, SMEP e SMAP no x86_64).
- **Marco:** um usuário comum não consegue ler `/config/senhas` nem escrever em `/sistema`; com `elevar`, consegue o que `/config/elevar.toml` permite.

## Etapa 7 — Pacotes (repositório local)

- Formato `.upa`, `libupa`, `upa` com gerações e `voltar`.
- `ferramentas/upa-assinar` e `cargo xtask empacotar`.
- O próprio sistema passa a ser instalado em pacotes.
- **Marco:** instalar, remover e `upa voltar` funcionam a partir de um disco local; um pacote adulterado é recusado.

## Etapa 8 — Rede

- Driver virtio-net, `smoltcp`, DHCP, DNS.
- `rede`, `ping`, `dns`, `baixar` (HTTP), `conexoes`, e o `ponte` para shell remoto pela rede.
- **Marco:** no QEMU, o Upaon pega IP por DHCP, `ping 10.0.2.2` responde e `ponte shell` abre o shell do Upaon a partir do computador.

## Etapa 9 — Atualização pela internet

- TLS 1.3 com uma biblioteca Rust que funcione sem sistema operacional, e certificados raiz embutidos.
- GitHub Actions publicando `.upa` nos Releases e o índice assinado no GitHub Pages.
- ASLR e KASLR.
- **Marco:** uma versão nova de um pacote publicada pelo GitHub Actions aparece no `upa atualizar` dentro do QEMU e é instalada.

## Etapa 10 — Gráficos e toque

- Driver virtio-gpu e virtio-input (toque e teclado) no QEMU.
- Compositor `vitral`, serviço `entrada` e a biblioteca `libtela`.
- Primeiro app gráfico: a calculadora da ZinidTech.
- **Marco:** no QEMU, a calculadora abre na tela, responde ao toque (clique do mouse como toque) e às setas do teclado.

## Etapa 11 — Primeira placa real: Raspberry Pi na TV

- Boot UEFI no Raspberry Pi 4 ou 5, imagem para cartão SD.
- Drivers de serial, tela HDMI, cartão SD e USB (teclado e controle remoto USB).
- **Marco:** o Raspberry Pi ligado na TV mostra a tela da ZinidTech e abre a calculadora com um controle ou teclado USB.

## Etapa 12 — Edição Upaon TV

- Interface de 10 pés: fileiras de apps, navegação por foco, OK, Voltar e Início.
- Controle remoto por HDMI-CEC (o controle da própria TV), infravermelho e Bluetooth.
- Som pelo HDMI e um tocador de vídeo (primeiro decodificando no processador; depois por hardware).
- Modo de espera.
- **Marco:** o controle remoto da TV navega pela interface do Upaon no Raspberry Pi, abre um app e toca um vídeo com som.

## Etapa 13 — Edição Upaon Móvel

- Porte para o PinePhone: tela, toque, botões, bateria, suspensão.
- Tela inicial de toque, barra de status, teclado na tela, rotação pelo acelerômetro.
- Serviço `energia` com suspender e acordar.
- **Marco:** o PinePhone liga no Upaon, abre apps pelo toque, mostra a bateria e acorda pelo botão depois de suspender.

## Etapa 14 — Apps de terceiros

- SDK para criar apps do Upaon, com modelo de app e manifesto de permissões.
- Pedido e retirada de permissões pela interface.
- Loja de apps como interface gráfica do `upa`.
- **Marco:** um app feito fora do repositório principal é publicado, instalado pela loja no QEMU, pede permissão de rede e funciona só depois do sim.

## Etapa 15 — Edição Upaon Desktop

- Área de trabalho com janelas, barra de tarefas, menu de apps e atalhos.
- Drivers de PC: USB (teclado, mouse), NVMe e SATA, áudio HDA, tela pelo modo gráfico do UEFI.
- No notebook: touchpad, bateria e tampa pelo ACPI, brilho da tela.
- **Marco:** um PC x86_64 liga pelo pendrive na área de trabalho do Upaon, com dois apps em janelas que se movem pelo mouse.

## Etapa 16 — Edição Upaon Tablet

- Interface da Móvel com layout de tela grande e dois apps lado a lado.
- Caneta e teclado acoplável.
- **Marco:** no QEMU com tela grande de toque, e depois num PineTab 2, dois apps rodam lado a lado e a tela gira.

## Etapa 17 — Edição Upaon Relógio

- Interface de tela pequena: mostrador, notificações, apps de uma tela.
- Energia no limite: tela em modo econômico, processador quase sempre dormindo.
- Conexão com a edição Móvel por Bluetooth para notificações.
- **Marco:** no QEMU com uma tela de 400×400, o mostrador mostra a hora e recebe uma notificação vinda de outro Upaon pela rede.

## Etapa 18 — Arquipélago (integração entre aparelhos)

- Identidade de cada aparelho, pareamento por código e descoberta na rede local.
- Área de transferência, notificações e envio de arquivos entre aparelhos.
- Celular como controle remoto da TV.
- **Marco:** dois Upaon no QEMU (um Móvel e um Desktop) se pareiam; um texto copiado num é colado no outro, e uma notificação do Móvel aparece no Desktop.

## Etapa 19 — Aceleração gráfica (GPU)

- Parte do núcleo para GPU como processo de driver isolado: memória da GPU, envio de comandos, tela.
- Mesa por cima, para Vulkan e OpenGL, começando pelo Raspberry Pi (V3D), depois Intel, AMD e Mali.
- Decodificação de vídeo por hardware.
- **Marco:** o compositor `vitral` desenha pela GPU no Raspberry Pi e num PC Intel, e um vídeo em 1080p toca sem pesar no processador.

## Etapa 20 — Desktop como estação de desenvolvimento

- Compilador Rust e o SDK do Upaon rodando dentro do próprio Upaon.
- Editor de código, terminal, e emuladores das edições Móvel, TV e Relógio.
- Servidores básicos (web e arquivos) como serviços do `farol`.
- **Marco:** no Desktop do Upaon, um app é escrito, compilado para aarch64 e x86_64 e instalado num celular Upaon pelo Arquipélago.

## Depois

Mini PC x86_64 na TV, TV box Amlogic, Wi-Fi e Bluetooth nos aparelhos reais, câmera, chamadas pelo modem do celular, GPUs NVIDIA e Adreno. Cada um é um projeto do tamanho de várias etapas.

## Decisões em aberto

- **Licença do código.** Sugestão: MIT ou Apache-2.0, as mais comuns em Rust. Enquanto não houver licença, ninguém pode reutilizar o código legalmente.
- **Nomes dos comandos básicos.** O plano mantém os nomes do Unix (`ls`, `cp`). Dá para trocar por nomes em português, mas tutoriais e hábitos de quem vem do Linux deixam de servir.
- **Primeiro aparelho real depois do Raspberry Pi.** O plano vai para TV primeiro (Etapa 12) e celular depois (Etapa 13), porque a TV precisa de menos drivers. Dá para inverter.
- **Ordem das outras edições.** Desktop, Tablet e Relógio, nessa ordem, porque o Desktop aproveita o x86_64 e o Relógio depende de hardware que quase não existe aberto. Dá para trazer o Desktop para antes, se o computador ficar mais importante.
