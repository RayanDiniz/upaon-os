<p align="center">
  <img src="docs/imagens/upaon.svg" alt="Upaon, da ZinidTech" width="408">
</p>

# Upaon

Upaon é o sistema operacional da ZinidTech, escrito do zero: **um núcleo do qual se monta um sistema completo, com interface gráfica, para cada plataforma**, começando pelo computador (Desktop) e depois smartphone, tablet, smart TV, relógio e servidor. Não é Linux, não é Android e não usa o núcleo de nenhum dos dois.

O nome vem de Upaon-Açu, o nome tupi da ilha de São Luís.

> **Situação:** projeto de estudo, na versão 0.12 beta. Etapa 12: o Upaon liga numa tela de entrada e abre uma área de trabalho, com janelas que se movem e mudam de tamanho pelo mouse, pelo toque (com a pinça de dois dedos) e pelo teclado, a barra de tarefas com o menu Início e o relógio, o app `terminal`, com o shell numa janela, os apps rodando com a conta de quem entrou e o som pelo Intel HDA (`som teste`). Etapa 11: a imagem do Desktop (`upaon-desktop-x86_64.iso`) liga no VirtualBox e em PCs com UEFI e se instala no disco da máquina com o `instalar`, com a tela que o firmware deixa pronta, o teclado e o mouse PS/2 (com a seta do mouse no `vitral`), teclados, mouses e telas de toque USB (xHCI), discos SATA e NVMe, a placa de rede Intel PRO/1000 e vários processadores; o passo a passo está no [documento 18](docs/18-pc-e-virtualbox.md). Etapa 10: o Upaon tem tela gráfica e toque no QEMU (virtio-gpu e virtio-input), o compositor `vitral`, a biblioteca `libtela` e o primeiro app gráfico, a calculadora da ZinidTech, com a mesma cara da versão web, que responde ao toque e às setas. Etapa 9: o Upaon liga por um gerenciador de boot próprio, em Rust, que mostra as gerações num menu, só liga um núcleo assinado e volta sozinho para a geração anterior quando uma atualização não liga três vezes seguidas; os programas e o núcleo vão para endereços sorteados a cada boot (ASLR e KASLR); o Upaon lê a data do relógio do aparelho, sorteia números bons para criptografia (virtio-rng e ChaCha20), baixa por HTTPS com TLS 1.3 e certificados raiz embutidos e atualiza os pacotes de um repositório na internet com `upa atualizar`. Até a Etapa 8: o Upaon liga no QEMU em aarch64 e x86_64, e o núcleo inicia o `farol` (processo 1). O `farol` monta o disco de dados, liga a geração do sistema em uso, pede endereço de rede pelo DHCP e abre o `login`. O sistema fica instalado no disco em pacotes `.upa`: no primeiro boot, o `upa` instala os pacotes essenciais de um repositório local, conferindo as assinaturas Ed25519 e o SHA-256 de cada pacote, e depois instala, remove e volta versões (`upa voltar`) montando gerações; um pacote adulterado é recusado. Cada pessoa entra com usuário e senha (a imagem de teste vem com a conta `upaon`, senha `upaon`), e as contas ficam no disco; arquivos têm dono e permissões, uma conta comum não lê `/config/senhas` nem escreve em `/sistema`, e o `elevar` roda como raiz o que `/config/elevar.toml` deixa. Pela rede, o Upaon responde ao `ping`, procura nomes no DNS, baixa arquivos por HTTP e HTTPS e abre o shell para o computador com o `ponte shell`. Os comandos têm nome em português, com os nomes do Unix como atalhos (`lista` ou `ls`, `mostra` ou `cat`, `procs` ou `ps`), e são programas em modo usuário. Um erro no núcleo mostra a tela de erro.

## Baixar e testar

O Upaon já liga numa tela de entrada e abre uma área de trabalho com janelas, com o Terminal e a calculadora, som, arquivos no disco, rede e pacotes assinados. Ainda não tem os apps do dia a dia: é uma beta para testar, não para usar no lugar de outro sistema.

### No VirtualBox (Windows, Linux ou macOS)

1. **Baixar a imagem:** na aba [Actions](https://github.com/RayanDiniz/upaon-os/actions/workflows/ci.yml?query=branch%3Amain), abra a execução mais recente do **CI** que passou e baixe, no fim da página, o artefato **upaon-desktop-x86_64**. O arquivo `upaon-desktop-x86_64.iso` vem dentro do zip. Depois que as chaves de publicação existirem, a imagem também vai estar nos Releases e na página de baixar.
2. **Criar a máquina:** **Máquina > Nova**, com a ISO escolhida. Tipo **Other**, versão **Other/Unknown (64-bit)**. Use 1024 MB de memória e até 4 processadores, marque **Habilitar EFI** e crie um disco rígido virtual de 8 GB ou mais (o mínimo é 1 GB).
3. **Ajustar antes de ligar:**
   - Em **Sistema**, escolha **Tablet USB** como dispositivo de apontamento e deixe o Secure Boot desmarcado.
   - Em **Armazenamento**, o tipo **Other** cria a máquina com a controladora **IDE**, e o Upaon não enxerga disco nela. Adicione uma controladora **SATA (AHCI)** e passe para ela o disco e o leitor de CD com a ISO (arraste cada um para a controladora SATA). Depois remova a IDE vazia.
   - Em **Tela**, escolha a controladora **VMSVGA**.
   - Em **Rede**, deixe o adaptador em **NAT** e escolha o tipo **Intel PRO/1000 MT Desktop** (a PCnet-FAST III o Upaon não conhece).
   - Em **USB**, escolha a **Controladora USB 3.0 (xHCI)**.
   - Em **Áudio**, escolha o controlador **Intel HD Audio**.
4. **Ligar:** na tela de entrada, use o usuário `upaon` e a senha `upaon`. O botão **Upaon.** da barra de baixo abre o menu, com a Calculadora e o Terminal; as janelas se movem pela barra de título e mudam de tamanho pelo canto. No Terminal, experimente `ajuda`, `procs`, `rede` e `ping 10.0.2.2`. **Desligar**, no menu, desliga a máquina.

5. **Instalar no disco:** no Terminal, rode `elevar instalar disco0`, digite a senha `upaon` e, quando ele pedir, `apagar disco0`. Depois, **Desligar**, tire a ISO da máquina em **Configurações > Armazenamento** e ligue de novo: o Upaon liga pelo disco e guarda os arquivos entre um boot e outro.

Se a máquina não ligar (o Windows com o Hyper-V deixa o VirtualBox num modo lento), escolha **Upaon, com um processador só** no menu ou desmarque **Habilitar EFI**, e a imagem liga pelo Limine. O [documento 18](docs/18-pc-e-virtualbox.md) explica e mostra como guardar a porta serial num arquivo para achar o problema.

Sem instalar, o Upaon roda direto da imagem, e os arquivos ficam só na memória até desligar. Os detalhes e o que ainda não funciona estão no [documento 18](docs/18-pc-e-virtualbox.md).

### Num PC de verdade

Grave a mesma ISO num pendrive com o [Rufus](https://rufus.ie) (modo de imagem DD) ou o [balenaEtcher](https://etcher.balena.io), desligue o Secure Boot e ligue o PC pelo pendrive, no modo UEFI. A tela, o teclado e o mouse (PS/2 ou USB, ligados direto no PC), os discos SATA e NVMe e a placa de rede Intel PRO/1000 já funcionam. Outras placas de rede e de vídeo ainda não. O `instalar` também funciona aqui, mas apaga o disco inteiro: use um disco vazio, não o do Windows.

### No QEMU

Para quem vai compilar: veja [Como compilar e rodar](#como-compilar-e-rodar).

## Versões

As versões são numeradas `0.<etapa>.<correção>`. Até a Etapa 11, cada versão era uma **prévia de desenvolvimento (alfa)**. A **0.12.0**, a atual, é a primeira **beta**: traz a Edição Desktop.

| Versão | O que traz | Tipo |
|---|---|---|
| 0.11 | Etapa 11: PC e VirtualBox, USB, NVMe, vários processadores e o instalador | Prévia de desenvolvimento (alfa) |
| 0.12 (a atual) | Etapa 12: a Edição Desktop, com janelas, tela de entrada, pinça, som e o botão de energia | Beta, a primeira com cara de sistema para o dia a dia |
| 1.0 | O Desktop com a loja e os apps próprios | A primeira versão estável |

O número sai na abertura do sistema e do gerenciador de boot. Cada versão ganha uma tag (`v0.12.0`), que publica a imagem nos Releases quando as chaves de publicação existirem; sem as chaves, a imagem fica nos artefatos do GitHub Actions.

## O plano em uma página

| Decisão | Escolha | Por quê |
|---|---|---|
| Arquiteturas | **ARM64 (aarch64)** e **x86_64**, as duas testadas desde a Etapa 0 | x86_64 é o processador dos PCs e notebooks, onde o Desktop começa, e dos servidores. ARM64 é o de celulares, tablets e TV boxes. |
| Edições | **Desktop**, **Móvel**, **Tablet**, **TV**, **Relógio** e **Servidor** sobre o mesmo núcleo | O Desktop é o mais completo (desenvolver, criar, construir apps para os outros) e vem primeiro, depois Móvel, Tablet e TV. O Servidor é o Desktop sem interface gráfica, para VPS e nuvem. Os outros são leves e práticos. |
| Integração | **Arquipélago** | Aparelhos do mesmo usuário compartilham área de transferência, notificações, arquivos e apps, direto pela rede local. |
| Tipo de núcleo | **Monolítico modular**, com drivers grandes (GPU, Wi-Fi) como processos isolados | Caminho mais curto até um terminal, sem deixar um driver de GPU derrubar o sistema. Drivers carregados conforme o hardware, de ARM a Intel e AMD. |
| Linguagem | **Rust** (com um mínimo de assembly) | Evita a maior parte dos erros de memória que causam falhas de segurança em núcleos escritos em C. |
| Carregador de boot | **arranque**, próprio, em Rust (o Limine fica como reserva) | Programa UEFI para aarch64 e x86_64, que o QEMU, os PCs, o Raspberry Pi, as TV boxes e o PinePhone oferecem (direto ou pelo U-Boot). Menu das gerações, núcleo assinado e volta sozinha. |
| Formato de programas | **ELF64** | Formato aberto e bem documentado. As ferramentas de Rust já geram. |
| Interface | **Linha de comando primeiro, depois gráfica** | O terminal é a base de desenvolvimento. Depois vêm o compositor, a área de trabalho do Desktop, a interface de toque do celular e do tablet, e a de TV. |
| Pacotes | **upa**, com pacotes `.upa` assinados | Instalação atômica, com volta para a versão anterior em um comando. |
| Repositório de pacotes | **Este mesmo repositório no GitHub** | Receitas aqui, pacotes nos Releases, índice no GitHub Pages. Sem custo de servidor no começo. |

## Documentos

1. [Arquitetura do sistema](docs/01-arquitetura.md): núcleo, linguagem, boot, memória, processos e drivers.
2. [Estrutura de pastas](docs/02-pastas.md): como este repositório é organizado e como fica o sistema instalado.
3. [Aplicações e comandos do terminal](docs/03-comandos.md): o que cada programa do sistema faz.
4. [Gerenciador de pacotes upa](docs/04-pacotes.md): formato, dependências, assinatura e repositório.
5. [Segurança](docs/05-seguranca.md): usuários, permissões, proteção do núcleo e atualizações.
6. [Etapas](docs/06-etapas.md): o roteiro, com um marco testável em cada etapa.
7. [Plataformas](docs/07-plataformas.md): as edições (computador, celular, tablet, TV, relógio e servidor), o que cada uma exige, hardware alvo, tela, entrada, energia, apps e a integração entre aparelhos.
8. [Núcleo para qualquer hardware](docs/08-nucleo-e-drivers.md): drivers, ARM, Intel, AMD e o tamanho real do trabalho com GPUs.
9. [Processos e chamadas de sistema](docs/09-processos.md): como um programa roda, a memória de cada processo, o agendador e as chamadas.
10. [Arquivos em memória, o farol e o shell](docs/10-arquivos-e-shell.md): os sistemas de arquivos, descritores e canais, o `farol`, o `mare` e os comandos.
11. [Disco, ext2 e o editor](docs/11-disco-e-editor.md): PCI, virtio, o `ext2`, montar discos e o `editar`.
12. [Rede e o ponte shell](docs/12-rede.md): a placa virtio-net, a pilha TCP/IP, DHCP e DNS, os comandos de rede e o `ponte shell`.
13. [Usuários e permissões](docs/13-usuarios.md): contas, senhas, permissões no núcleo, `login`, `elevar` e as proteções do processador.
14. [Pacotes e gerações](docs/14-pacotes-e-geracoes.md): o sistema instalado no disco, o `upa`, as gerações, as assinaturas e o repositório local.
15. [HTTPS e atualização](docs/15-https-e-atualizacao.md): o relógio, os números sorteados, o TLS 1.3 e o `upa atualizar`.
16. [Gerenciador de boot](docs/16-gerenciador-de-boot.md): o `arranque`, o menu das gerações, a assinatura do núcleo e a volta sozinha.
17. [Gráficos e toque](docs/17-graficos-e-toque.md): a placa de vídeo e o toque virtio, o `vitral`, o serviço `entrada`, a `libtela` e a calculadora.
18. [O Upaon num PC e no VirtualBox](docs/18-pc-e-virtualbox.md): a tela do UEFI, o teclado e o mouse PS/2, o USB (teclado, mouse e toque), os discos SATA e NVMe, a rede Intel PRO/1000, a imagem do Desktop e o passo a passo para testar no VirtualBox.
19. [Área de trabalho](docs/19-area-de-trabalho.md): as janelas, a barra de tarefas, o menu Início, os atalhos e o app `terminal`.
20. [Som](docs/20-som.md): o driver do Intel HDA, `/disp/som` e o comando `som`.
21. [Ilhas e Trilho](docs/21-ilhas-e-trilho.md): o modelo da área de trabalho da Etapa 12b, com as ilhas, o trilho, os tamanhos fixos, o movimento e a acessibilidade.
22. [Fontes](docs/22-fontes.md): o pacote de fontes abertas (Inter, Noto e JetBrains Mono), a `font8x8` de emergência e as condições da licença OFL num sistema fechado.
23. [Drivers para PCs de verdade](docs/23-drivers-para-pcs.md): os drivers, por prioridade, que fazem o Upaon funcionar na maioria dos PCs e notebooks, com a documentação, os firmwares e as licenças.
24. [Temas, escala, resolução, monitores e o app Configurações](docs/24-temas.md): as cores dos dois temas, a escala da interface de 100% a 200%, a troca de resolução, os vários monitores, como os apps trocam na hora, a transparência simples da barra e dos menus e o app Configurações.
25. [A Edição Móvel](docs/25-edicao-movel.md): o Upaon do celular, com a barra de status, a tela inicial, um app por vez e o teclado na tela, e o plano do PinePhone.
26. [O SDK](docs/26-sdk.md): o kit para criar apps do Upaon fora do repositório, com as bibliotecas compiladas, o modelo de app, o `upaon.toml`, os pacotes `.upa` assinados pelo desenvolvedor, o modo desenvolvedor, o emulador do celular e do Desktop e as permissões dos apps (a internet só com o sim da pessoa).
27. [A loja de apps](docs/27-loja.md): os apps de outros desenvolvedores, com as contas, a curadoria automática, o índice assinado pela chave da loja, o `upa loja` e o app Loja.
28. [A Edição Tablet](docs/28-edicao-tablet.md): o Upaon do tablet, a Edição Móvel numa tela grande, com dois apps lado a lado, o divisor e a tela girando, e o plano do PineTab 2.

## Como compilar e rodar

Precisa de Linux, macOS ou Windows com WSL, e de:
- [Rust](https://rustup.rs/) (a versão certa é instalada sozinha pelo `rust-toolchain.toml`)
- QEMU, xorriso e o firmware UEFI das duas arquiteturas
  - Debian/Ubuntu: `sudo apt install qemu-system-arm qemu-efi-aarch64 qemu-system-x86 ovmf xorriso`
  - Fedora: `sudo dnf install qemu-system-aarch64 edk2-aarch64 qemu-system-x86 edk2-ovmf xorriso`
  - macOS: `brew install qemu xorriso`

```
cargo xtask compilar                # gera target/upaon/upaon-aarch64.iso e upaon-x86_64.iso
cargo xtask rodar                   # abre o Upaon em aarch64 no QEMU; digite os comandos no terminal
cargo xtask rodar --arq x86_64      # o mesmo, em x86_64; dá para digitar também na janela do QEMU
cargo xtask testar                  # roda os testes e liga as duas arquiteturas no QEMU sem janela
cargo xtask verificar               # formatação e clippy
cargo xtask empacotar               # monta os pacotes .upa e o disco do repositório local (o compilar já faz)
cargo xtask disco-novo              # apaga o disco de dados do rodar e cria outro (o Upaon instala o sistema de novo)
cargo ponte shell                   # com o rodar aberto: o shell do Upaon neste terminal, pela rede
```

A biblioteca de desenho, a [`zinidtech-desenho`](https://github.com/RayanDiniz/zinidtech-desenho), é um repositório privado da ZinidTech: o Cargo a baixa com o git do sistema, então compilar precisa de uma conta do GitHub com acesso a ela. O CI baixa com uma chave só de leitura ([documento 22](docs/22-fontes.md)).

Na primeira vez, o `xtask` baixa o Limine 12.12.0 do GitHub e confere o hash SHA-256 antes de usar. O Limine fica na imagem como reserva; quem liga o Upaon é o `arranque`.

Para testar no VirtualBox, use a `target/upaon/upaon-desktop-x86_64.iso` (ou baixe o artefato `upaon-desktop-x86_64` de uma execução do CI na aba Actions) e siga o passo a passo do [documento 18](docs/18-pc-e-virtualbox.md). As imagens desta etapa são só UEFI. No `rodar`, o prompt aparece na janela do QEMU e no terminal ao mesmo tempo; no ARM, por enquanto, só se digita pelo terminal.

Entre com o usuário `upaon` e a senha `upaon`. No prompt, experimente `ajuda`, `lista /sistema/atual/bin`, `procs | busca mare` (ou `ps | grep mare`), `diz oi > /temp/a` seguido de `mostra /temp/a`, `espera 30 &` e `diario -s farol`. Para o disco, experimente `editar nota.txt` na pasta pessoal (Ctrl+S salva, Ctrl+Q sai), desligue com `desligar`, rode de novo e `mostra nota.txt`. Para as permissões, `quem`, `lista -l /config`, `mostra /config/senhas` (sem permissão) e `elevar mostra /config/senhas`. Para os pacotes, `upa lista`, `upa disponiveis`, `elevar upa instalar ola`, `ola`, `upa geracoes` e `elevar upa voltar`; `elevar upa instalar exemplo-adulterado` mostra o `upa` recusando um pacote alterado. O disco fica em `target/upaon/dados-<arq>.img`. Para a rede, experimente `rede`, `ping 10.0.2.2` (o computador, visto de dentro do QEMU), `dns exemplo.com.br` e `baixar http://10.0.2.2:8000/arquivo /temp/arquivo` com um servidor no computador (por exemplo, `python3 -m http.server 8000`). Com o `rodar` aberto, `cargo ponte shell` noutro terminal abre um shell do Upaon pela rede. Na janela do QEMU fica a área de trabalho: entre com `upaon` e `upaon` na tela de entrada, e o botão "Upaon." da barra abre o menu com a Calculadora e o Terminal. A calculadora responde ao clique do mouse (como toque), às setas e ao teclado; a janela se move pela barra de título e muda de tamanho pelo canto; Alt+F4 fecha a janela e "Sair", no menu, volta à tela de entrada. O login pelo terminal do computador (a serial) continua ao mesmo tempo. O menu de boot aparece por três segundos: em "Opções avançadas", as setas escolhem uma geração anterior, e a entrada "Monitor do núcleo (testes)" abre o monitor antigo do núcleo (`upaon>`), com `testes` e `rodar contar contar`.

## Próxima meta

A Etapa 12b (o modelo Ilhas e Trilho, [documento 21](docs/21-ilhas-e-trilho.md)) e a 12c (os drivers dos PCs reais, [documento 23](docs/23-drivers-para-pcs.md)) estão prontas. A Etapa 12d, testar ou instalar, também: a imagem liga em "Testar o Upaon", sem senha e sem mexer no computador, e o ícone "Instalar o Upaon" abre o instalador com telas, que cria a sua conta ([documento 18](docs/18-pc-e-virtualbox.md)). A Etapa 12e, o visual do Upaon, também: o texto sai com a Inter, a Noto Sans e a JetBrains Mono do pacote `fontes`, desenhadas pela `zinidtech-desenho` 0.2, há os temas claro (o padrão) e escuro, com a barra e os menus um pouco translúcidos, e o app Configurações troca o tema, a escala da interface (de 100% a 200%), a resolução e os monitores ([documento 24](docs/24-temas.md)). A Etapa 13, a Edição Móvel, já tem a interface do celular no QEMU, com a tela em pé ([documento 25](docs/25-edicao-movel.md)); os drivers do PinePhone esperam o aparelho. Agora vem a Etapa 15, os apps de terceiros: o SDK, que cria apps fora do repositório, o modo desenvolvedor, o emulador e as permissões já estão prontos ([documento 26](docs/26-sdk.md)), e a loja também, com o app Loja que instala apps de outros desenvolvedores ([documento 27](docs/27-loja.md)). Um app com uma biblioteca de falha conhecida perde a internet até ser recompilado. Falta o envio pela internet. A Etapa 15b também está pronta: em Configurações, Aparência, dá para trocar Ilhas e Trilho por um modo clássico, com janelas soltas, ícones na área de trabalho e uma barra ou uma dock ([documento 21](docs/21-ilhas-e-trilho.md#o-modo-clássico)). Agora vem a Etapa 14, a Edição Tablet: no QEMU, o tablet já mostra dois apps lado a lado, e a tela gira, a caneta toca com pressão, e o teclado acoplável fecha o teclado na tela ([documento 28](docs/28-edicao-tablet.md)); o emulador do tablet no SDK e os drivers do PineTab 2 vêm depois. A bateria, a tampa e o brilho do notebook entram quando houver um notebook para testar. Detalhes nas [etapas](docs/06-etapas.md).

## Para estudar

- [OSDev Wiki](https://wiki.osdev.org/): a referência principal sobre como um sistema conversa com o hardware.
- [Writing an OS in Rust](https://os.phil-opp.com/): passo a passo de um núcleo em Rust (em x86_64, mas os conceitos valem para ARM).
- [Manual da arquitetura ARM (Arm ARM)](https://developer.arm.com/documentation/ddi0487/latest) e o [tutorial de núcleo para Raspberry Pi em Rust](https://github.com/rust-embedded/rust-raspberrypi-OS-tutorials).
- [Livro do xv6](https://pdos.csail.mit.edu/6.828/2023/xv6/book-riscv-rev3.pdf): um sistema Unix pequeno, explicado linha a linha.
- [Redox OS](https://www.redox-os.org/) e [Theseus](https://www.theseus-os.com/): sistemas reais escritos em Rust, bons para comparar decisões.
- [Limine](https://github.com/limine-bootloader/limine): documentação do carregador de boot.
