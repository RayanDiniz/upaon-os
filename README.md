<p align="center">
  <img src="docs/imagens/upaon.svg" alt="Upaon, da ZinidTech" width="408">
</p>

# Upaon

Upaon é o sistema operacional da ZinidTech, escrito do zero: **um núcleo do qual se monta um sistema completo, com interface gráfica, para cada plataforma**, começando pelo computador (Desktop) e depois smartphone, tablet, smart TV, relógio e servidor. Não é Linux, não é Android e não usa o núcleo de nenhum dos dois.

O nome vem de Upaon-Açu, o nome tupi da ilha de São Luís.

> **Situação:** projeto de estudo. Etapa 11, partes 1 e 2: a imagem do Desktop (`upaon-desktop-x86_64.iso`) liga no VirtualBox e em PCs com UEFI, com a tela que o firmware deixa pronta, o teclado e o mouse PS/2 (com a seta do mouse no `vitral`), teclados, mouses e telas de toque USB (xHCI), discos SATA e NVMe e a placa de rede Intel PRO/1000; o passo a passo está no [documento 18](docs/18-pc-e-virtualbox.md). Etapa 10: o Upaon tem tela gráfica e toque no QEMU (virtio-gpu e virtio-input), o compositor `vitral`, a biblioteca `libtela` e o primeiro app gráfico, a calculadora da ZinidTech, com a mesma cara da versão web, que responde ao toque e às setas. Etapa 9: o Upaon liga por um gerenciador de boot próprio, em Rust, que mostra as gerações num menu, só liga um núcleo assinado e volta sozinho para a geração anterior quando uma atualização não liga três vezes seguidas; os programas e o núcleo vão para endereços sorteados a cada boot (ASLR e KASLR); o Upaon lê a data do relógio do aparelho, sorteia números bons para criptografia (virtio-rng e ChaCha20), baixa por HTTPS com TLS 1.3 e certificados raiz embutidos e atualiza os pacotes de um repositório na internet com `upa atualizar`. Até a Etapa 8: o Upaon liga no QEMU em aarch64 e x86_64, e o núcleo inicia o `farol` (processo 1). O `farol` monta o disco de dados, liga a geração do sistema em uso, pede endereço de rede pelo DHCP e abre o `login`. O sistema fica instalado no disco em pacotes `.upa`: no primeiro boot, o `upa` instala os pacotes essenciais de um repositório local, conferindo as assinaturas Ed25519 e o SHA-256 de cada pacote, e depois instala, remove e volta versões (`upa voltar`) montando gerações; um pacote adulterado é recusado. Cada pessoa entra com usuário e senha (a imagem de teste vem com a conta `upaon`, senha `upaon`), e as contas ficam no disco; arquivos têm dono e permissões, uma conta comum não lê `/config/senhas` nem escreve em `/sistema`, e o `elevar` roda como raiz o que `/config/elevar.toml` deixa. Pela rede, o Upaon responde ao `ping`, procura nomes no DNS, baixa arquivos por HTTP e HTTPS e abre o shell para o computador com o `ponte shell`. Os comandos têm nome em português, com os nomes do Unix como atalhos (`lista` ou `ls`, `mostra` ou `cat`, `procs` ou `ps`), e são programas em modo usuário. Um erro no núcleo mostra a tela de erro.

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

Na primeira vez, o `xtask` baixa o Limine 12.12.0 do GitHub e confere o hash SHA-256 antes de usar. O Limine fica na imagem como reserva; quem liga o Upaon é o `arranque`.

Para testar no VirtualBox, use a `target/upaon/upaon-desktop-x86_64.iso` (ou baixe o artefato `upaon-desktop-x86_64` de uma execução do CI na aba Actions) e siga o passo a passo do [documento 18](docs/18-pc-e-virtualbox.md). As imagens desta etapa são só UEFI. No `rodar`, o prompt aparece na janela do QEMU e no terminal ao mesmo tempo; no ARM, por enquanto, só se digita pelo terminal.

Entre com o usuário `upaon` e a senha `upaon`. No prompt, experimente `ajuda`, `lista /sistema/atual/bin`, `procs | busca mare` (ou `ps | grep mare`), `diz oi > /temp/a` seguido de `mostra /temp/a`, `espera 30 &` e `diario -s farol`. Para o disco, experimente `editar nota.txt` na pasta pessoal (Ctrl+S salva, Ctrl+Q sai), desligue com `desligar`, rode de novo e `mostra nota.txt`. Para as permissões, `quem`, `lista -l /config`, `mostra /config/senhas` (sem permissão) e `elevar mostra /config/senhas`. Para os pacotes, `upa lista`, `upa disponiveis`, `elevar upa instalar ola`, `ola`, `upa geracoes` e `elevar upa voltar`; `elevar upa instalar exemplo-adulterado` mostra o `upa` recusando um pacote alterado. O disco fica em `target/upaon/dados-<arq>.img`. Para a rede, experimente `rede`, `ping 10.0.2.2` (o computador, visto de dentro do QEMU), `dns exemplo.com.br` e `baixar http://10.0.2.2:8000/arquivo /temp/arquivo` com um servidor no computador (por exemplo, `python3 -m http.server 8000`). Com o `rodar` aberto, `cargo ponte shell` noutro terminal abre um shell do Upaon pela rede. Para a parte gráfica, rode `elevar vitral calculadora`: a calculadora abre na janela do QEMU e responde ao clique do mouse (como toque), às setas e ao teclado; Esc fecha. O menu de boot aparece por três segundos: as setas escolhem a geração, e a entrada "Monitor do núcleo (testes)" abre o monitor antigo do núcleo (`upaon>`), com `testes` e `rodar contar contar`.

## Próxima meta

Etapa 9: atualização pela internet. Detalhes nas [etapas](docs/06-etapas.md#etapa-9--atualização-pela-internet).

## Para estudar

- [OSDev Wiki](https://wiki.osdev.org/): a referência principal sobre como um sistema conversa com o hardware.
- [Writing an OS in Rust](https://os.phil-opp.com/): passo a passo de um núcleo em Rust (em x86_64, mas os conceitos valem para ARM).
- [Manual da arquitetura ARM (Arm ARM)](https://developer.arm.com/documentation/ddi0487/latest) e o [tutorial de núcleo para Raspberry Pi em Rust](https://github.com/rust-embedded/rust-raspberrypi-OS-tutorials).
- [Livro do xv6](https://pdos.csail.mit.edu/6.828/2023/xv6/book-riscv-rev3.pdf): um sistema Unix pequeno, explicado linha a linha.
- [Redox OS](https://www.redox-os.org/) e [Theseus](https://www.theseus-os.com/): sistemas reais escritos em Rust, bons para comparar decisões.
- [Limine](https://github.com/limine-bootloader/limine): documentação do carregador de boot.
