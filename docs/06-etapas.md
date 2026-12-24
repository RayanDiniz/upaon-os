# 6. Etapas

Cada etapa termina com um marco que dá para testar. Os testes rodam no QEMU sem janela, dentro do GitHub Actions, lendo o que o sistema escreve na porta serial. Uma etapa só começa depois da anterior aprovada.

## Etapa 0 — Ambiente

- Workspace Rust, `rust-toolchain.toml`, `cargo xtask` com `compilar`, `rodar` e `testar`.
- GitHub Actions compilando tudo a cada PR.
- **Marco:** `cargo xtask compilar` passa no GitHub Actions e gera `upaon.iso`.

## Etapa 1 — Ligar e mostrar um prompt

- Limine carrega o núcleo em x86_64 pelo UEFI (OVMF) no QEMU.
- Núcleo escreve na serial e na tela, com fonte própria e a tela de abertura da ZinidTech.
- GDT, IDT, interrupções do teclado PS/2 e do relógio.
- Monitor do núcleo com o prompt `upaon>` e os comandos `ajuda`, `ver`, `mem`, `limpar`, `eco`, `reiniciar`, `desligar`.
- **Marco:** o QEMU abre, mostra a tela da ZinidTech e o prompt; digitar `ver` mostra a versão. No GitHub Actions, o teste confere a frase `Upaon iniciado` na serial.

## Etapa 2 — Memória e erros

- Gerenciador de memória física, tabelas de páginas, heap do núcleo.
- Tela de erro do núcleo (com o registro do erro na serial).
- Testes do núcleo rodando dentro do QEMU.
- **Marco:** testes de alocação passam; um erro proposital mostra a tela de erro em vez de travar.

## Etapa 3 — Processos

- Modo usuário, chamadas de sistema, agendador preemptivo.
- Leitor de ELF e initrd em `tar`.
- `libupaon` com as primeiras chamadas.
- **Marco:** o programa `ola` roda em modo usuário, escreve na tela e termina; dois programas rodando ao mesmo tempo alternam a saída.

## Etapa 4 — Shell e comandos básicos

- `farol` como PID 1, `mare`, `base` e `diario`.
- VFS com `ramfs`, `tarfs` e `infofs`.
- Canais (pipes) e redirecionamento.
- **Marco:** `ls`, `cat`, `echo`, `ps`, `kill` e `ps | grep mare` funcionam; o prompt já é um programa, não o núcleo.

## Etapa 5 — Disco e arquivos

- PCI, driver virtio-blk, ext2 com leitura e escrita, `mount`.
- Editor `editar`.
- **Marco:** criar um arquivo com o `editar`, reiniciar o QEMU e o arquivo continuar lá.

## Etapa 6 — Usuários e permissões

- `login`, `contas`, `senha`, `quem`, `elevar`, `chmod`, `chown`.
- Proteções da seção 5.2 (W^X, SMEP, SMAP).
- **Marco:** um usuário comum não consegue ler `/config/senhas` nem escrever em `/sistema`; com `elevar`, consegue o que `/config/elevar.toml` permite.

## Etapa 7 — Pacotes (repositório local)

- Formato `.upa`, `libupa`, `upa` com gerações e `voltar`.
- `ferramentas/upa-assinar` e `cargo xtask empacotar`.
- O próprio sistema passa a ser instalado em pacotes.
- **Marco:** instalar, remover e `upa voltar` funcionam a partir de um disco local; um pacote adulterado é recusado.

## Etapa 8 — Rede

- Driver virtio-net, `smoltcp`, DHCP, DNS.
- `rede`, `ping`, `dns`, `baixar` (HTTP), `conexoes`.
- **Marco:** no QEMU, o Upaon pega IP por DHCP, `ping 10.0.2.2` responde e `baixar` traz um arquivo de um servidor HTTP na máquina de desenvolvimento.

## Etapa 9 — Atualização pela internet

- TLS 1.3 com uma biblioteca Rust que funcione sem sistema operacional, e certificados raiz embutidos.
- GitHub Actions publicando `.upa` nos Releases e o índice assinado no GitHub Pages.
- ASLR e KASLR.
- **Marco:** uma versão nova de um pacote publicada pelo GitHub Actions aparece no `upa atualizar` dentro do QEMU e é instalada.

## Etapa 10 — Hardware de verdade e segunda arquitetura

- Drivers AHCI e NVMe para discos reais, USB (xHCI) para teclado.
- Boot por pendrive num PC real.
- Porte para aarch64: QEMU `virt` primeiro, depois Raspberry Pi.
- **Marco:** o Upaon liga num PC real pelo pendrive e no QEMU aarch64 com o mesmo prompt.

## Depois

Interface gráfica, som, Wi-Fi, um sistema de arquivos próprio, compilador rodando dentro do Upaon. Ficam fora deste plano de propósito: cada um é um projeto do tamanho das etapas acima juntas.

## Decisões em aberto

- **Licença do código.** Sugestão: MIT ou Apache-2.0, as mais comuns em Rust. Enquanto não houver licença, ninguém pode reutilizar o código legalmente.
- **Nomes dos comandos básicos.** O plano mantém os nomes do Unix (`ls`, `cp`). Dá para trocar por nomes em português, mas tutoriais e hábitos de quem vem do Linux deixam de servir.
