# 6. Etapas

Cada etapa termina com um marco que dá para testar, nas duas arquiteturas (aarch64 e x86_64). Os testes rodam no QEMU sem janela, dentro do GitHub Actions, lendo o que o sistema escreve na serial. Uma etapa só começa depois da anterior aprovada.

As etapas 0 a 9 constroem o núcleo e a linha de comando, que servem para todas as edições. As etapas 10 a 16 trazem a parte gráfica e as edições na ordem decidida pelo Rayan: primeiro a Desktop, no computador (Etapas 11, 12, 12b, 12c, 12d e 12e), depois a Móvel, no celular (Etapa 13), o Tablet (Etapa 14), os apps de terceiros e a loja (Etapa 15) e a TV (Etapa 16). A Etapa 17 traz o Relógio, e as 18 a 21 a integração, a aceleração gráfica e o Desktop como estação de desenvolvimento e de criação (vídeo, jogos e office).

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
- Nesta etapa, os endereços de dispositivos do QEMU `virt` (serial, GIC) ficaram fixos no código; a Etapa 2 trocou isso pela leitura da árvore de dispositivos e do ACPI. O APIC completo e o I/O APIC entram com os vários processadores (ver a Etapa 3).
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

- GIC v3, usado em muitos celulares: entra junto com os vários processadores (ver a Etapa 3) ou com o primeiro aparelho que precisar.
- Reaproveitar a memória que o Limine usou (as tabelas e a pilha dele): exige GDT, pilha e tabelas próprias para cada processador. A GDT própria entrou na Etapa 3; o resto vai com os vários processadores.
- Interpretar o AML do ACPI (bateria, botões, tampa do notebook): Etapa 12, com o Desktop.

## Etapa 3 — Processos

- Modo usuário (EL0 no ARM, anel 3 no x86_64), chamadas de sistema (`svc` e `syscall`), agendador preemptivo.
- Leitor de ELF e initrd em `tar`.
- `libupaon` com as primeiras chamadas.
- **Marco:** o programa `ola` roda em modo usuário, escreve na tela e termina; dois programas rodando ao mesmo tempo alternam a saída.

Como ficou (detalhes no [documento de processos](09-processos.md)):

- Os programas ficam em `sistema/` (`ola`, `contar` e `provas`) e usam a `libupaon`. O `xtask` compila os programas para as duas arquiteturas e junta todos num `initrd.tar`, que o Limine carrega como módulo.
- Cada processo tem a própria metade baixa do espaço de endereços, com as partes do ELF em páginas novas (código só para ler e executar, constantes só para ler, dados sem execução) e uma pilha de 64 KiB. A metade alta é o núcleo, igual em todos.
- Agendador de revezamento, trocando de processo a cada tique do relógio (100 por segundo). O processo 0 é o próprio núcleo, com o monitor, e faz o papel de ocioso.
- Chamadas `sair`, `escrever`, `meu_pid`, `dormir`, `tempo`, `info_sistema` e `ceder`, com os números no pacote `libs/abi`. Todo endereço vindo de um programa é conferido antes de usado.
- x86_64: GDT e TSS próprias (com uma pilha separada para a falha dupla), `syscall` com troca de pilha pelo `swapgs` e volta por `iretq`. ARM: tabela de exceções que guarda o estado inteiro do programa, e TTBR0 trocado a cada processo.
- Um programa que acessa memória que não é dele é encerrado sozinho, e o sistema continua. O comando `rodar` do monitor roda vários programas ao mesmo tempo e espera; Ctrl+C encerra os programas.
- O `cargo xtask testar` roda o `ola`, dois `contar` (e confere que as linhas se alternam) e o `provas` (9 testes em modo usuário e a leitura proibida da memória do núcleo), além dos 12 testes do núcleo.

Ficou para depois:

- Vários processadores ao mesmo tempo: APIC completo e I/O APIC no x86_64, GIC v3 no ARM, uma pilha e uma TSS por processador e travas que funcionem entre processadores. Entra antes do primeiro aparelho real (o PC da Etapa 11), que já tem vários núcleos. Até lá o Upaon usa um processador só. Feito no x86_64 na Etapa 11 (parte 3), com o APIC local de cada processador; as interrupções dos dispositivos seguem no 8259 do primeiro processador, e o I/O APIC fica para quando um dispositivo precisar de interrupções próprias. No ARM, entra com o PinePhone (Etapa 13).
- Reaproveitar a memória que o Limine usou: o processo 0 ainda roda na pilha que o Limine deu. Vai junto com os vários processadores, quando cada processador ganha a pilha dele.
- Registros de ponto flutuante na troca de processo: os programas ainda não usam ponto flutuante por hardware. Entra quando um programa precisar, no máximo na Etapa 10 (calculadora).
- Números de espaço de endereços (ASID no ARM, PCID no x86_64), para não limpar a cache de traduções a cada troca: é só desempenho, fica para quando houver muitos processos.

## Ordem das próximas etapas

Decidida em 24/12/2026: depois dos processos vem tudo o que é de arquivos (o shell e os arquivos em memória na Etapa 4, o disco na Etapa 5), e só depois a rede (Etapa 6). Usuários e pacotes vêm em seguida. A ideia é ir polindo devagar, uma parte de cada vez.

## Etapa 4 — Shell e comandos básicos

- `farol` como PID 1, `mare`, `base` e `diario`.
- VFS com `ramfs`, `tarfs` e `infofs`.
- Canais (pipes) e redirecionamento.
- **Marco:** `ls`, `cat`, `echo`, `ps`, `kill` e `ps | grep mare` funcionam; o prompt já é um programa, não o núcleo.

Como ficou (detalhes no [documento de arquivos e shell](10-arquivos-e-shell.md)):

- O núcleo inicia o `farol` como processo 1 e passa a ser só o ocioso. O `farol` lê os serviços de `/config/farol/*.toml`, inicia o `console` (o `mare`), reinicia o que cair (com limite), recolhe os órfãos e anota tudo em `/estado/diario/farol.log`. `farol lista` e `farol estado` mostram os serviços.
- O `mare` roda programas com argumentos e aspas, liga programas por canais (`|`), redireciona com `>`, `>>` e `<`, roda ao fundo com `&` e tem `cd`, `exit` e `ajuda`. O prompt é `upaon:<pasta>$`.
- O `base` traz 24 comandos num binário só, como links em `/sistema/atual/bin`: `ls`, `cat`, `echo`, `grep`, `wc`, `head`, `tail`, `cp`, `mv`, `rm`, `mkdir`, `rmdir`, `touch`, `pwd`, `ps`, `kill`, `sleep`, `ver`, `uptime`, `mem`, `clear`, `desligar`, `reiniciar` e `ajuda`. O `diario` mostra o diário do núcleo e o dos serviços.
- Sistema de arquivos virtual no núcleo: `ramfs` na raiz, `tarfs` com os programas do initrd em `/sistema/atual/bin`, `infofs` em `/info` (incluindo os processos) e os dispositivos `console` e `nulo` em `/disp`. Descritores por processo, canais de 4 KiB e o console por linhas, com eco e Backspace.
- 19 chamadas novas (7 a 25): arquivos, pastas, `criar_processo` com argumentos e descritores, `esperar`, `matar`, `criar_canal`, `duplicar`, pasta atual, `mapear` (heap dos programas) e desligar/reiniciar. A `libupaon` ganhou `Vec`, `String`, arquivos e processos.
- O menu do Limine tem uma segunda entrada, com o monitor do núcleo, que os testes usam. O `cargo xtask testar` liga cada arquitetura quatro vezes; a primeira digita no `mare` pela serial e confere canais, redirecionamento, `&` com `kill`, e o `farol` abrindo outro shell depois de `exit`.
- Depois da etapa (25/12/2026), os comandos do `base` ganharam nome em português (`lista`, `mostra`, `diz`, `procs`, `fecha`...), e os nomes do Unix continuam funcionando como atalhos. A lista está na seção 10.7.
- Na PL011 (serial do ARM), um byte que chegava no meio do tratamento da interrupção ficava parado até o próximo, e às vezes o Enter de um comando sumia. Agora o aviso é limpo antes de ler.

Ficou para depois:

- Ctrl+C no `mare` e sinais em geral: o `kill` só encerra. Entra com as tarefas do shell (`fg`, `bg`), quando houver o que pausar.
- Variáveis, histórico, edição de linha com setas e `Tab`, scripts e `~/.marerc` no `mare`.
- `farol iniciar`, `parar`, `ativar` e `desativar`, dependências entre serviços e desligar em ordem; `diario -f`.
- Os outros comandos da seção 3.3 (`find`, `sort`, `stat`, `date`, `pag`, `ln` e outros), conforme forem precisando. Donos e permissões são da Etapa 7.

## Etapa 5 — Armazenamento e arquivos

- Camada de hardware de armazenamento, driver virtio-blk, ext2 com leitura e escrita, `mount`.
- Editor `editar`.
- **Marco:** criar um arquivo com o `editar`, reiniciar o QEMU e o arquivo continuar lá.

Como ficou (detalhes no [documento de disco e editor](11-disco-e-editor.md)):

- PCI nas duas arquiteturas (portas no x86_64, ECAM da árvore de dispositivos no ARM), transporte virtio 1.0 e o driver virtio-blk, ainda sem interrupções. A camada de armazenamento dá nome aos discos (`disco0`, `disco1`...).
- `ext2` com leitura e escrita no núcleo: arquivos com blocos indiretos e duplamente indiretos, pastas, renomear e apagar. O `e2fsck` do Linux confere o disco nos testes.
- Chamadas `montar` e `desmontar`, comandos `monta`, `desmonta` e `discos` (com os atalhos `mount`, `umount` e `lsblk`). No boot, o `farol` monta o disco de dados em `/usuarios` pelo rótulo, de `/config/montagens.toml`.
- O `xtask` cria o disco de dados do QEMU (um `ext2` vazio de 32 MiB) sem precisar de ferramentas do Linux; `cargo xtask disco-novo` começa outro.
- O `editar`, no estilo do nano: setas, Home, End, Ctrl+S, Ctrl+F e Ctrl+Q. Para ele, o console ganhou o modo cru (chamada `modo_console`), a tela do aparelho passou a entender as sequências de controle do terminal, e o teclado PS/2 ganhou Ctrl e as setas.
- O `cargo xtask testar` liga cada arquitetura cinco vezes. Na primeira, o `editar` grava uma nota em `/usuarios`; na segunda, com o mesmo disco, a nota continua lá, um programa copiado para o disco roda de lá, e o disco é movido e apagado e conferido pelo `e2fsck`.

Ficou para depois:

- Interrupções do virtio (a rede da Etapa 6 também confere a placa a cada tique; ver a seção 12.9), cache de blocos e várias operações de disco ao mesmo tempo. Hoje uma operação de disco segura o processador até terminar.
- Pontes PCI e outros barramentos além do 0, e ler a tradução de endereços PCI da árvore de dispositivos (`ranges`), para aparelhos que não sejam o QEMU.
- Datas nos arquivos (precisa de um relógio de data), donos e permissões (Etapa 7), links (`ln`) e o resto do ext2, como o ext3 e o ext4.
- Instalar o próprio sistema no disco, em vez do initrd: vai com os pacotes (Etapa 8).
- No `editar`: copiar e colar, desfazer, quebrar linhas longas e o teclado ABNT2.

## Etapa 6 — Rede

- Driver virtio-net, `smoltcp`, DHCP, DNS.
- `rede`, `ping`, `dns`, `baixar` (HTTP), `conexoes`, e o `ponte` para shell remoto pela rede.
- Como os usuários e as senhas só chegam na Etapa 7, até lá o `ponte shell` só aceita conexões da rede interna do QEMU.
- **Marco:** no QEMU, o Upaon pega IP por DHCP, `ping 10.0.2.2` responde e `ponte shell` abre o shell do Upaon a partir do computador.

Como ficou (detalhes no [documento de rede](12-rede.md)):

- Driver virtio-net e a camada `hal/rede.rs`; a pilha `smoltcp` no núcleo, com IPv4, ARP, ICMP, TCP, DHCP e DNS. Ainda sem interrupções: a rede é conferida a cada tique do relógio.
- Conexões TCP como descritores, e as chamadas `configurar_rede`, `conectar`, `escutar`, `aceitar`, `ping` e `resolver` (29 a 34). `/info/rede` e `/info/conexoes` mostram o estado.
- O `farol` configura a rede de `/config/rede.toml` (DHCP no QEMU). Comandos `rede`, `ping`, `dns`, `baixar` (HTTP) e `conexoes`, com os atalhos `ifconfig`, `nslookup`, `wget` e `netstat`.
- O `ponte shell`: o serviço `cais` no Upaon (porta 5555) e o `ponte` no computador (`cargo ponte shell`). Até a Etapa 7, o `cais` só aceita conexões da rede interna do QEMU.
- O `cargo xtask testar` liga cada arquitetura seis vezes; a terceira é a da rede: DHCP, `ping 10.0.2.2`, `baixar` de um servidor HTTP aberto pelo teste e o `ponte` de verdade abrindo um shell.

Ficou para depois:

- Interrupções das placas virtio, IPv6, UDP para os programas e várias placas.
- HTTPS (Etapa 9), a `muralha` e as senhas no `cais` (Etapa 7); `ponte enviar`, `receber`, `instalar` e `diario`.
- O `editar` e o Ctrl+C pelo `ponte`, que precisam de um terminal virtual.

## Etapa 7 — Usuários e permissões

- `login`, `contas`, `senha`, `quem`, `elevar`, `chmod`, `chown`.
- Proteções da seção 5.2 nas duas arquiteturas (W^X, PAN no ARM, SMEP e SMAP no x86_64).
- O `ponte shell` passa a pedir login.
- **Marco:** um usuário comum não consegue ler `/config/senhas` nem escrever em `/sistema`; com `elevar`, consegue o que `/config/elevar.toml` permite.

Como ficou (detalhes no [documento de usuários](13-usuarios.md)):

- Processos com usuário, usuário efetivo e grupos; arquivos com dono, grupo e permissões, na memória, no `ext2` e no initrd. A VFS confere cada acesso, e o erro novo é `SEM_PERMISSAO`. Programas da raiz com a marca `COMO_DONO` (o `elevar` e o `senha`) rodam com o usuário efetivo raiz.
- Chamadas `quem_sou`, `trocar_usuario`, `mudar_permissoes`, `mudar_dono` e `aleatorio` (35 a 39); o `modo_console` ganhou o modo sem eco, para senhas.
- Contas em `/config/contas.toml`, senhas em Argon2id em `/config/senhas` (só a raiz lê) e as regras do `elevar` em `/config/elevar.toml`. A imagem de desenvolvimento vem com a conta `upaon`, senha `upaon`, no grupo `admin`.
- `login` (no console e no `ponte shell`), `elevar`, `senha` e `contas`; no `base`, `quem`, `permissoes` e `dono`, com os atalhos `whoami`, `id`, `chmod` e `chown`. O `lista -l` mostra permissões e donos, e o `procs`, o usuário de cada processo.
- O `ponte shell` pede login e esconde a senha no terminal do computador; o `cais` passou a aceitar conexões de qualquer rede.
- Proteções do processador: W^X nas duas arquiteturas, SMEP e SMAP no x86_64, PAN no ARM64. No QEMU, o x86_64 usa `qemu64,+smep,+smap` e o ARM64 passou para o Cortex-A76.
- Os testes entram pelo `login` e conferem o marco: a conta comum leva "sem permissão" em `/config/senhas`, `/sistema` e no processo 1; com o `elevar`, lê as senhas; pelo `ponte shell`, uma conta nova sem regra no `elevar.toml` não consegue.

Ficou para depois:

- Guardar as contas no disco (hoje o `/config` vem do initrd a cada boot): vai com o sistema instalado, na Etapa 8.
- Contas próprias para os serviços do `farol`, capacidades, `umask` e o bit "sticky" do `/temp`.
- Criptografia no `ponte shell` (Etapa 9), PAC e BTI no ARM, ASLR e KASLR.

## Etapa 8 — Pacotes (repositório local)

- Formato `.upa`, `libupa`, `upa` com gerações e `voltar`.
- `ferramentas/upa-assinar` e `cargo xtask empacotar`.
- O próprio sistema passa a ser instalado em pacotes.
- **Marco:** instalar, remover e `upa voltar` funcionam a partir de um disco local; um pacote adulterado é recusado.

Como ficou (detalhes no [documento de pacotes e gerações](14-pacotes-e-geracoes.md)):

- `libs/libupa`: o formato `.upa` (tar com zstd e `MANIFESTO.toml`), o índice, a cadeia de assinaturas Ed25519 (a chave raiz assina a lista de chaves, uma chave de publicação assina o índice, o índice traz o SHA-256 de cada pacote) e um resolvedor de dependências simples. Roda no Upaon e no computador, com testes.
- `upa lista`, `disponiveis`, `instalar`, `remover`, `geracoes`, `voltar` e `verificar`. Cada mudança monta uma geração em `/sistema/geracoes/<n>/` com ligações (o mesmo arquivo com outro nome) para `/pacotes/<nome>/<versão>/`, e troca a geração em uso de uma vez.
- O núcleo ganhou as ligações no `ext2` (chamada 40, `ligar`), o renomear por cima de um arquivo e a ligação de pastas (`montar` com uma pasta como origem, como o `mount --bind`).
- O disco de dados fica em `/disco`, com `usuarios`, `config`, `pacotes` e `sistema` ligadas nos lugares de sempre. As contas e senhas passaram a ficar depois de desligar.
- No primeiro boot, o `farol` pede ao `upa` do initrd para instalar os pacotes essenciais do repositório local (o disco `upaon-pacotes`, em `/repositorio`). Os programas do initrd continuam em `/sistema/inicial/bin`.
- `pacotes/receitas/`, `cargo xtask empacotar` (que o `compilar` já roda) e `ferramentas/upa-assinar`, com chaves de desenvolvimento em `target/upaon/chaves/`.
- Os testes conferem o marco na partida 1 (instalar, remover, voltar, recusar o `exemplo-adulterado`) e a geração depois de desligar na partida 2.

Ficou para depois:

- O núcleo e o `farol` ainda vêm da imagem de boot. (Feito na Etapa 9: o núcleo e o initrd, com o `farol`, viraram o pacote `nucleo`, e cada geração leva o seu; ver o [gerenciador de boot](16-gerenciador-de-boot.md).)
- `upa limpar`, `buscar`, `info` e `atualizar`; as ações declaradas dos pacotes; a validade do índice com data (falta um relógio de verdade).
- As chaves de verdade e o repositório pela internet (Etapa 9).

## Etapa 9 — Atualização pela internet

- TLS 1.3 com uma biblioteca Rust que funcione sem sistema operacional, e certificados raiz embutidos.
- GitHub Actions publicando `.upa` nos Releases, o índice assinado no GitHub Pages e as primeiras imagens para baixar, as de teste no QEMU (seção 7.11 das [plataformas](07-plataformas.md#711-imagens-para-baixar)).
- ASLR e KASLR.
- Gerenciador de boot próprio, em Rust, no lugar do Limine (decidido em 25/12/2026). É um programa UEFI para x86_64 e ARM64 (`x86_64-unknown-uefi` e `aarch64-unknown-uefi`, Rust estável), na partição EFI como `BOOTX64.EFI` e `BOOTAA64.EFI`.
  - Carrega o núcleo e o initrd e entrega ao núcleo o mapa de memória, a tela, a árvore de dispositivos ou o ACPI, a linha de comando e os módulos.
  - Mostra a tela da ZinidTech desde o início, com o menu das gerações.
  - Conta as tentativas de boot numa variável UEFI: depois de três boots que não chegam ao `farol`, volta sozinho para a geração anterior.
  - Confere a assinatura Ed25519 do núcleo e do initrd com a chave da ZinidTech, na mesma estrutura de chaves dos pacotes.
  - O Limine fica como reserva até o gerenciador próprio passar nos mesmos testes do `cargo xtask testar` nas duas arquiteturas.
  - Preparação, antes desta etapa, quando couber: o núcleo passa a ler as informações de boot por uma estrutura própria, preenchida a partir do Limine, para a troca mexer só nesse ponto. Até aqui, a marca da ZinidTech no menu pode ser feita no próprio `limine.conf`.
  - Limites: nos aparelhos que têm firmware antes do sistema (Raspberry Pi com EDK2 ou U-Boot, TV box Amlogic e PinePhone com U-Boot), ele substitui só o Limine. Celulares e TVs comuns com o boot travado pelo fabricante não ligam nem o Limine nem ele. Num PC com Secure Boot e as chaves de fábrica, só liga assinado pela Microsoft (via shim) ou com a chave da ZinidTech cadastrada pelo dono, como o Limine hoje.
- **Marco:** uma versão nova de um pacote publicada pelo GitHub Actions aparece no `upa atualizar` dentro do QEMU e é instalada. O Upaon liga nas duas arquiteturas pelo gerenciador de boot próprio, e uma geração com núcleo quebrado volta sozinha para a anterior.

## Etapa 10 — Gráficos e toque

- Driver virtio-gpu e virtio-input (toque, mouse e teclado) no QEMU.
- Compositor `vitral`, serviço `entrada` e a biblioteca `libtela`.
- Primeiro app gráfico: a calculadora da ZinidTech.
- **Marco:** no QEMU, a calculadora abre na tela, responde ao toque (clique do mouse como toque) e às setas do teclado.
- Feito em 26/12/2026: ver o [documento de gráficos e toque](17-graficos-e-toque.md). A calculadora começa no `upaon-os` e, com a `libtela` estável, passa para a pasta `upaon/` do repositório `calculadora` (decisão do Rayan).

## Etapa 11 — Primeira máquina real: um PC

- Boot por pendrive num PC ou notebook x86_64 com UEFI, com a imagem gravada como no QEMU.
- Drivers de PC: PCI Express, USB (xHCI) com teclado, mouse e telas de toque USB (HID), NVMe e SATA (AHCI), tela pelo modo gráfico que o UEFI deixa pronto.
- Vários processadores ao mesmo tempo (ver a Etapa 3), porque o PC já tem vários núcleos.
- Imagem para baixar: `upaon-desktop-x86_64.iso`, para pendrive e máquinas virtuais.
- Instalador: a partir da imagem, prepara um disco vazio (SATA, NVMe ou o disco de uma máquina virtual) com a partição do sistema e o disco de dados `upaon-dados`, instala os pacotes essenciais e o gerenciador de boot, e o aparelho passa a ligar pelo disco, sem o pendrive. Pergunta antes de apagar qualquer coisa. Pedido do Rayan em 26/12/2026.
- **Marco:** um PC liga pelo pendrive no Upaon, mostra a tela da ZinidTech e abre a calculadora pelo mouse, pelo teclado e, num monitor touchscreen USB, pelo toque.
- Em partes, a pedido do Rayan, que quer testar no VirtualBox: a parte 1 traz o que o VirtualBox usa (a tela do UEFI, o teclado e o mouse PS/2, o disco SATA e a placa de rede Intel PRO/1000, que entrou porque é a placa padrão das máquinas virtuais), a parte 2 o USB e o NVMe, a parte 3 os vários processadores e a parte 4 o instalador. Partes 1, 2, 3 e 4 feitas em 26/12/2026: ver o [documento do PC e do VirtualBox](18-pc-e-virtualbox.md). Na parte 2, o USB começa sem hubs e só com HID. Na parte 3, os vários processadores entram no x86_64; no ARM, entram com o PinePhone (Etapa 13), o primeiro aparelho ARM de verdade. Na parte 4, o instalador usa o disco inteiro (três partições GPT: boot em FAT32, `upaon-pacotes` e `upaon-dados`); dividir o disco com outro sistema fica para depois.

## Etapa 12 — Edição Upaon Desktop

- Área de trabalho com janelas, barra de tarefas, menu de apps e atalhos.
- Periféricos diferentes ao mesmo tempo: mouse, teclado e monitor touchscreen. Tocar, arrastar e pinçar movem e redimensionam as janelas como o mouse; mais de um monitor, cada um com a sua resolução.
- Áudio HDA e USB.
- No notebook: touchpad, bateria e tampa pelo ACPI, brilho da tela.
- **Marco:** um PC x86_64 liga pelo pendrive na área de trabalho do Upaon, com dois apps em janelas que se movem pelo mouse e pelo toque num monitor touchscreen.
- Em partes. A parte 1, feita em 26/12/2026, traz a área de trabalho: janelas que se movem, mudam de tamanho, maximizam, minimizam e fecham, a barra de tarefas com o menu Início e o relógio, os atalhos (Super ou Ctrl+Esc, Alt+Tab, Alt+F4) e o app `terminal`. Ver o [documento da área de trabalho](19-area-de-trabalho.md). A parte 2, também de 26/12/2026, abre a área de trabalho no boot, numa tela de entrada com usuário e senha, roda os apps com a conta de quem entrou (a chamada nova `criar_como`) e põe "Sair" e "Desligar" no menu. A parte 3 traz a tela de toque de vários dedos (o `virtio-multitouch`), com a pinça mudando o tamanho das janelas. A parte 4 traz o som: o driver do Intel HDA (o do VirtualBox e dos PCs), a saída `/disp/som` e o comando `som` ([documento do som](20-som.md)). A parte 5 traz o botão de energia do ACPI, que desliga o Upaon como o comando `desligar` (no VirtualBox, **Desligar por ACPI**). A bateria, a tampa e o brilho do notebook precisam de um leitor do AML do ACPI, e o QEMU não imita bateria nem tampa, então só dá para testar num notebook (ou no VirtualBox, que mostra a bateria do computador). Também ficam abertos o touchpad de precisão, o som pelo USB, as telas de toque USB com vários dedos e mais de um monitor.
- Fechada em 26/12/2026 com a versão 0.12, a primeira beta (decisão do Rayan): a bateria, a tampa e o brilho do notebook entram quando houver um notebook para testar.

## Etapa 12b — Refinamento do Desktop: Ilhas e Trilho

O modelo de área de trabalho da ZinidTech para o `vitral`, aprovado pelo Rayan em 26/12/2026 ([documento 21](21-ilhas-e-trilho.md)). Fica entre a 12 e a 13 porque a primeira parte refina o que a Etapa 12 acabou de entregar e não precisa de hardware novo, enquanto a 13 começa um aparelho novo. As peças que esperam outras etapas entram quando elas chegarem.

- Parte 1, antes da Etapa 13: o trilho com as colunas nos quatro tamanhos fixos (1/3, 1/2, 2/3 e tela inteira), as ilhas empilhadas, as zonas de encaixe ao arrastar, a pinça trocando entre os tamanhos e os atalhos com Super.
- Parte 2, antes da Etapa 13: a camada flutuante e os diálogos presos à janela (tipo de janela nas mensagens da `libtela`), as animações no nível leve, com "Reduzir movimento" desde o começo, e a busca única.
- Parte 3: as notificações, a área de transferência e o arrastar entre ilhas. Como o Arquipélago (Etapa 18) também usa a área de transferência e as notificações, essa parte pode ir para depois da 13 se o PinePhone apertar.
- O texto TrueType, os cantos e as sombras suavizados, o pacote `fontes` e os temas claro e escuro passaram para a Etapa 12e, o visual do Upaon.
- Na Etapa 19: o nível cheio, com escala suave, desfoque e 120 Hz pela GPU.
- A árvore de acessibilidade da `libtela`, para o leitor de tela, não depende de hardware e entra assim que o trilho estiver estável.
- **Marco:** no QEMU, três apps abrem lado a lado no trilho sem nenhum redimensionamento à mão, uma janela vai de uma ilha para outra pelo teclado, pelo mouse e pelo toque, e o teste confere as posições das colunas pelo registro do `vitral`.
- A parte 1, de 29/12/2026, traz o trilho com os quatro tamanhos fixos, as ilhas com os botões na barra, as zonas de encaixe ao arrastar, a pinça e o canto trocando entre os tamanhos e os atalhos com Super ([documento 19](19-area-de-trabalho.md)). Rolar o trilho com Shift+roda e dois dedos espera a roda do mouse e o gesto de dois dedos na `entrada`. A parte 2 começa com a camada flutuante (Super+F, e `flutuante` no catálogo) e a busca única (Super sozinha ou Super+Espaço, com janelas, apps e ações); depois, as animações no nível leve, com "Reduzir movimento" desde o começo; e os avisos que um app pede, presos à janela dele (o diálogo mais simples); os diálogos com conteúdo próprio do app vêm depois. A parte 3 traz as notificações no canto da tela, a área de transferência de texto (copiar e colar entre quaisquer janelas) e arrastar um texto de uma janela para outra, trocando de ilha pelos botões da barra no caminho.

## Etapa 12c — PCs reais

Os drivers que tiram o Upaon do VirtualBox e o fazem funcionar na maioria dos PCs de mesa, aprovados pelo Rayan em 28/12/2026. A lista por prioridade, com o que cada driver cobre, a documentação e as licenças, está no [documento 23](23-drivers-para-pcs.md). Fica antes da Etapa 13 e não mexe no `vitral`, então pode andar junto com a 12b.

- Hubs USB no xHCI, porque muitos teclados, mouses e portas internas das placas-mãe ficam atrás de um.
- Pendrive e HD externo pelo USB (mass storage, BOT e UASP).
- Rede cabeada Realtek RTL8111/8168 e RTL8125, a mais comum nos PCs.
- Rede cabeada Intel dos PCs: I219 e 82579, I210/I211 e I225/I226.
- Internet pelo USB: celular ancorado e adaptadores USB de rede (CDC-NCM, CDC-ECM e RNDIS).
- Os codecs do som HDA dos PCs reais, em cima do driver do controlador da Etapa 12.
- O comando `usb` (`lsusb`), que lista os aparelhos USB, e os aparelhos ligados e tirados com o sistema rodando.
- O que o QEMU imita (hub USB, pendrive e rede pelo USB) é testado no QEMU; as placas Realtek e Intel dos PCs, só num PC de verdade.
- O notebook (leitor de AML do ACPI, touchpad e tela de toque I2C-HID, bateria, tampa e brilho) e mais de um monitor na Intel integrada continuam como a Etapa 12 diz: entram quando houver um notebook para testar.
- **Marco:** um PC de mesa comum liga pelo pendrive, acha o teclado e o mouse atrás de um hub USB, pega endereço pela placa de rede da placa-mãe ou pelo celular ligado no USB, e copia um arquivo para outro pendrive.
- Em partes. A parte 1, de 28/12/2026, traz os hubs USB (USB 2 e USB 3, até 5 níveis) e os pendrives e HDs externos pelo Bulk-Only; o instalador grava o Upaon num pendrive, e o Upaon liga por ele ([documento do PC e do VirtualBox](18-pc-e-virtualbox.md)). A parte 2, também de 28/12/2026, traz a rede cabeada dos PCs: Intel I219 (e 82579, I217, I218), 82574, I210, I211, I225 e I226 e Realtek RTL8111/8168 e RTL8125. O QEMU testa o 82574 e o 82576; as outras esperam um PC de verdade. A parte 3, também de 28/12/2026, traz a internet pelo USB: o celular ancorado e os adaptadores, pelo RNDIS, o CDC-ECM e o CDC-NCM, com a preferência sobre a placa da placa-mãe; o QEMU testa o RNDIS. A parte 4, também de 28/12/2026, ajusta o som HDA para os codecs dos PCs: o codec do HDMI fica de lado, e todas as saídas (alto-falante, fone e saída de linha) tocam juntas, cada uma com o próprio caminho até um conversor ([documento do som](20-som.md)). A parte 5, pedida pelo Rayan em 28/12/2026, traz o comando `usb` (com o atalho `lsusb`, lendo `/info/usb`) e os aparelhos USB ligados e tirados com o sistema rodando, nas portas do controlador e dos hubs, com uma linha no diário.

## Etapa 12d — Testar ou instalar

O jeito de começar que o Ubuntu usa, pedido pelo Rayan em 29/12/2026: quem liga a imagem (a ISO ou o pendrive) pode experimentar o Upaon antes de instalar, e a instalação começa por um ícone na própria área de trabalho de teste. Hoje o instalador só existe como o comando `elevar instalar` no Terminal, e a imagem entra direto com a conta de teste `upaon`. Fica antes da Etapa 13 porque só precisa do PC e do VirtualBox, que já funcionam, e é o que falta para alguém de fora instalar o Upaon sozinho.

- **Menu no boot da imagem**: "Testar o Upaon" (o primeiro, que liga sozinho depois de alguns segundos) e "Instalar o Upaon", no nosso gerenciador de boot e no Limine (o boot sem UEFI). Só a imagem mostra esse menu; o sistema instalado liga direto.
- **Modo de teste**: entra sem senha numa sessão de teste. Os arquivos ficam na memória e somem ao desligar, e a barra avisa disso. Os discos do computador não são tocados.
- **Ícone "Instalar o Upaon"** na área de trabalho de teste e no menu Início, que abre o instalador numa janela.
- **O instalador com telas** (um app novo, `instalador`, com a `libtela`), em passos com Voltar e Avançar: idioma e teclado, fuso horário, o disco (a lista com o tamanho e o modelo de cada um, avisando que tudo nele será apagado e pedindo a confirmação), a conta da pessoa (nome, usuário e senha, que vira a conta de administrador), o andamento da cópia e, no fim, reiniciar e tirar a ISO ou o pendrive. Funciona com o mouse, o teclado e o toque. Por baixo, ele usa o mesmo trabalho do `instalar` de hoje (a `libformatar`), que continua no Terminal para quem preferir.
- **"Instalar o Upaon" direto no menu do boot** abre só o instalador, na tela inteira, sem a área de trabalho.
- **O sistema instalado** já liga na tela de entrada com a conta criada no instalador. A conta de teste `upaon` com a senha `upaon` fica só na imagem e não vai para o disco.
- Ficam para depois: instalar ao lado do Windows ou de outro sistema (dividir o disco) e o disco criptografado.
- **Marco:** no QEMU, a ISO liga no modo de teste, o teste toca no ícone "Instalar o Upaon", preenche o instalador pelo teclado e pelo toque, instala num NVMe vazio, e o sistema liga pelo disco, sem a ISO, e entra com a conta criada.
- Feita em 29/12/2026 ([documento do PC e do VirtualBox](18-pc-e-virtualbox.md)). O menu da imagem liga sozinho em "Testar o Upaon" quando o computador não tem um disco do Upaon; com um, liga o sistema do disco, como antes. O `farol` não monta os discos do computador nos dois modos. O instalador com telas é o app `instalador` (só na imagem, rodando como a raiz), com o trabalho de instalar na `libinstalar`, que o `instalar` do Terminal também usa; ele grava em `config/` do disco de dados a conta da pessoa, no grupo `admin`, a senha, o nome e a região (`regiao.toml`, com o fuso que o relógio da barra usa). O idioma e o teclado ainda têm uma opção só (português e o teclado americano). No Limine (o boot sem UEFI), as entradas "Testar o Upaon" e "Instalar o Upaon" ficam no fim do menu, e a primeira continua a de sempre. O teste é a partida 2n (instalar pelas telas) e a 2o (ligar pelo disco e entrar com a conta). A pedido do Rayan, o menu do boot ficou só com o que uma pessoa usa: na imagem, "Testar o Upaon" e "Instalar o Upaon"; com o Upaon no disco, "Upaon"; as gerações, um processador só, o monitor do núcleo e o Limine ficam em "Opções avançadas" ([documento 16](16-gerenciador-de-boot.md)).

## Etapa 12e — O visual do Upaon

O visual que o documento do Ilhas e Trilho descreve e que a Etapa 12b deixou de fora, mais as telas de tamanhos diferentes e os vários monitores, aprovado pelo Rayan em 29/12/2026. Fica antes da Etapa 13: dá para testar tudo no QEMU e no VirtualBox, e o celular já começa com o visual pronto.

- **A `zinidtech-desenho` 0.2**, no repositório próprio dela (`RayanDiniz/zinidtech-desenho`): o texto TrueType (ler as fontes, desenhar as letras suavizadas, espaçamento e quebra de linha), os gradientes, os cantos arredondados e as sombras suavizados. Ela vem numa PR naquele repositório, para o merge do Rayan, e a release `v0.2.0` é dele, porque o GitHub recusa daqui criar a tag. Só depois da release o `upaon-os` passa a usar a versão nova, presa no Cargo (como a 0.1.0).
- **O pacote `fontes`**: Inter na interface, Noto para as outras línguas e JetBrains Mono no Terminal, todas de licença OFL, com a licença de cada uma no pacote e numa tela de licenças ([documento 22](22-fontes.md)). A `libtela` passa a escrever com elas. A `font8x8` fica como a fonte de emergência do núcleo e do gerenciador de boot.
- **Os temas claro e escuro**, com as cores do documento do Ilhas e Trilho: o azul-maré como cor de destaque e, no escuro, a elevação mostrada pelo fundo mais claro, sem sombra pesada. Os apps recebem as cores do tema pela `libtela`, e a troca vale para todas as janelas na hora. O tema troca pela busca ("Tema claro" e "Tema escuro") e pelas configurações, e fica guardado em `/config/vitral/`.
- **A transparência simples** na barra, nos menus e nas notificações. O desfoque atrás das janelas, como no Mac, fica na Etapa 19, porque precisa da GPU.
- **A escala da interface**, de 100% a 200%, em passos de 25%, para telas pequenas e grandes. O `vitral` escolhe a escala sozinho pelo tamanho da tela, quando o monitor diz o tamanho (o EDID), e a pessoa pode mudar nas configurações. Os apps desenham no tamanho de verdade, e o toque e o mouse seguem a escala.
- **A troca de resolução**: a lista das resoluções que a placa de vídeo e o monitor aceitam (no UEFI, no virtio-gpu e no VMSVGA do VirtualBox), escolhida nas configurações, com a volta sozinha para a anterior se ninguém confirmar em 15 segundos.
- **Vários monitores**: cada monitor com a sua resolução e a sua escala, colocados lado a lado como a pessoa arrumar. Cada monitor mostra uma ilha, e a barra fica no principal. Uma janela vai de um monitor para outro arrastando ou com Super+Shift+setas. O QEMU (virtio-gpu com várias saídas) e o VirtualBox (Tela > Quantidade de monitores) testam; a Intel integrada do notebook continua para quando houver um notebook.
- **Um app Configurações**, com tema, escala, resolução, monitores e "Reduzir movimento", para tudo isso não depender só de arquivos em `/config`.
- **Marco:** no QEMU, a área de trabalho aparece com a Inter, troca do tema escuro para o claro pela busca sem reabrir os apps, muda a escala para 150% e a resolução pelas configurações, e com dois monitores uma calculadora vai de um para o outro. O teste confere as cores, a escala e o lugar das janelas pelo registro do `vitral` e por capturas da tela.
- A parte 1, de 29 e 30/12/2026, traz a `zinidtech-desenho` 0.2 (PR 2 e release `v0.2.0` no repositório dela) e o pacote `fontes`, com a `libtela` escrevendo com a Inter, a Noto Sans de reserva e a JetBrains Mono no Terminal ([documento 22](22-fontes.md)). O teste confere que o `vitral` escreve com a Inter.
- A parte 2, de 30/12/2026, traz os temas claro e escuro, a transparência simples e o começo do app Configurações ([documento 24](24-temas.md)). O claro é o padrão, e o escuro fica em Configurações, Aparência (pedido do Rayan em 30/12/2026, por isso o app veio antes da escala). As cores ficam na `libtela`, o `vitral` manda o tema para cada app antes da janela e a cada troca, e a escolha fica em `/config/vitral/aparencia.toml`; "Tema claro" ou "Tema escuro" na busca também troca. A barra, os menus, a busca e as notificações deixam ver um pouco o que está atrás. O teste troca o tema pela busca e pelas Configurações com os apps abertos e confere a barra na captura.
- A parte 3, de 30/12/2026, traz a escala da interface, de 100% a 200% ([documento 24](24-temas.md)): o `vitral`, a tela de entrada, a calculadora, o Terminal, o instalador e as Configurações desenham tudo maior, e a escala troca em Configurações, Aparência, Tamanho. Sem escolha, o `vitral` escolhe pelo tamanho da tela. O teste troca para 150% com os apps abertos e confere a barra e o lugar das janelas.
- A parte 4, de 30/12/2026, traz a troca de resolução em Configurações, Tela ([documento 24](24-temas.md)): no virtio-gpu do QEMU troca na hora, com a pergunta "Manter esta resolução?" e a volta sozinha em 15 segundos; na tela do UEFI (VirtualBox e PCs), o gerenciador de boot põe a resolução escolhida no próximo boot. A troca na hora no VMSVGA do VirtualBox fica para um driver próprio dele.
- A parte 5, de 30/12/2026, traz os vários monitores em Configurações, Monitores ([documento 24](24-temas.md)): no virtio-gpu, cada saída de vídeo liga num tamanho, os monitores ficam lado a lado, cada um mostra uma ilha e a barra fica no principal; uma janela vai de um monitor para outro arrastando ou com Super+Shift+setas. A escala ainda vale para todos os monitores juntos, e os monitores do VirtualBox e da Intel integrada esperam drivers próprios. O marco também é de 30/12/2026: o teste da área de trabalho no QEMU passa por tudo isso com a calculadora e as Configurações abertas, sem reabrir os apps (a Inter, os dois temas pela busca e pelas Configurações, a escala de 150%, a troca de resolução e a calculadora indo para o segundo monitor e voltando), e confere pelo registro do `vitral` e pelas capturas de cada monitor. Com isso a Etapa 12e está pronta; a próxima é a 13.

## Etapa 13 — Edição Upaon Móvel

- Porte para o PinePhone, o primeiro aparelho ARM real: boot pelo U-Boot com UEFI, tela, toque, botões, bateria, suspensão, cartão SD e USB.
- Tela inicial de toque, barra de status, teclado na tela, rotação pelo acelerômetro.
- Serviço `energia` com suspender e acordar.
- Imagem para baixar: `upaon-movel-pinephone.img.xz`, para cartão microSD.
- **Marco:** o PinePhone liga no Upaon, abre apps pelo toque, mostra a bateria e acorda pelo botão depois de suspender.
- Em partes, começadas em 31/12/2026, quando o Rayan ainda não tinha o PinePhone: primeiro o que o QEMU testa, depois os drivers do aparelho, que só poderão ser testados nele ([documento 25](25-edicao-movel.md)). A parte 1, de 31/12/2026, traz a interface do celular no `vitral`: a barra de status, a tela inicial com os apps abertos e a grade de apps, um app por vez na tela toda, a barra de gestos com a pílula e o teclado na tela. O teste liga o QEMU com a tela em pé do PinePhone (720x1440). A parte 2, também de 31/12/2026, traz o botão de energia para o celular (suspender e acordar, com a tela apagada), as teclas de volume, a bateria na barra de status (o QEMU não imita bateria) e girar a tela 90° pelas Configurações; girar sozinho pelo acelerômetro e a suspensão de verdade vêm com os drivers do PinePhone.
- Em 31/12/2026, sem o PinePhone, o Rayan escolheu seguir para a Etapa 15; as partes 3 (os drivers do PinePhone) e 4 (a imagem e o marco) voltam quando houver o aparelho.

## Etapa 14 — Edição Upaon Tablet

- Interface da Móvel com layout de tela grande e dois apps lado a lado. Vem logo depois da Móvel porque reaproveita quase tudo dela, e o PineTab 2 usa peças parecidas com as do PinePhone.
- Caneta e teclado acoplável.
- Imagem para baixar: `upaon-tablet-pinetab2.img.xz`, para cartão microSD.
- **Marco:** no QEMU com tela grande de toque, e depois num PineTab 2, dois apps rodam lado a lado e a tela gira.
- Começada em 02/01/2027, sem o aparelho ([documento 28](28-edicao-tablet.md)). A parte 1, a interface no QEMU, está pronta: a tela grande a 125%, o botão de dividir, dois apps lado a lado com o divisor que encaixa em 1/3, 1/2 e 2/3, e um em cima do outro com a tela em pé. A parte 2 também: a caneta (no QEMU, a mesa digitalizadora da Wacom, com a pressão da ponta e o botão do lado) e o teclado acoplável, que fecha o teclado na tela quando é ligado.

## Etapa 15 — Apps de terceiros

Este é o caminho dos apps próprios do Upaon. O outro caminho, rodar programas abertos que já existem, entra na Etapa 21; os dois ficam (decisão do Rayan em 25/12/2026).

- SDK para criar apps do Upaon, com modelo de app e manifesto de permissões:
  - roda no computador do desenvolvedor (Linux, Windows e Mac), porque o compilador Rust só chega dentro do Upaon na Etapa 20;
  - cria o projeto pelo modelo, compila para aarch64 e x86_64 e gera o pacote `.upa` assinado com a chave do desenvolvedor;
  - traz emuladores das edições, para testar o app antes de publicar: cada um liga a imagem da edição no QEMU com o app instalado, a tela no tamanho do aparelho e o toque pelo mouse, como o emulador do Android. Desktop e Móvel vêm primeiro; Tablet, TV e Relógio entram no SDK quando a edição existir (Etapas 14, 16 e 17). Pedido do Rayan em 31/12/2026;
  - o `ponte` ([seção 7.9](07-plataformas.md#79-desenvolver-para-um-aparelho-real)) instala o app num aparelho de verdade.
- Pedido e retirada de permissões pela interface.
- Loja de apps como interface gráfica do `upa`. Decisões do Rayan em 01/01/2027: qualquer desenvolvedor com conta publica; a aprovação é automática, com uma curadoria automática (assinatura, permissões, falhas nas bibliotecas), e o Rayan pode tirar um app do ar; todos os apps são grátis por enquanto, e os pagamentos ficam para depois. A conta de desenvolvedor começa grátis, e a loja fica no mesmo lugar das atualizações do sistema; os dois dá para mudar depois.
- Falhas nas bibliotecas dos apps ([seção 4.7](04-pacotes.md#47-falhas-de-segurança-nas-bibliotecas-dos-apps)):
  - cada `.upa` declara as bibliotecas e versões com que foi compilado;
  - o repositório publica `falhas.toml`, assinado, a partir do RustSec;
  - o `upa atualizar` cruza as duas listas e age pela gravidade: aviso, perda das permissões que a falha alcança, ou bloqueio só numa falha crítica já explorada;
  - o GitHub Actions recompila e publica os apps da ZinidTech quando uma biblioteca é corrigida.
- Em partes, começadas em 31/12/2026. A parte 1 traz o SDK ([documento 26](26-sdk.md)): o `cargo xtask sdk` monta o kit com o programa `upaon-sdk` e as bibliotecas do Upaon compiladas, sem o código (decisão do Rayan em 31/12/2026); o `upaon-sdk novo`, `compilar` e `empacotar` criam um app pelo modelo, compilam para os dois processadores e geram os `.upa`, com a entrada do app no Início. O teste cria o `ola-sdk` com o SDK, publica no repositório local, instala pelo `upa` e abre pela tela inicial do celular. A parte 2 traz o modo desenvolvedor e o emulador ([documento 26](26-sdk.md)): o modo vem desligado e liga nas Configurações (decisão do Rayan em 31/12/2026); ligado, o `upa desenvolvedor` instala apps assinados pelas chaves de desenvolvedor confiáveis, e o `farol` instala no boot os do disco do desenvolvedor. O `upaon-sdk empacotar` assina com a chave do desenvolvedor, e o `upaon-sdk emular` liga o Upaon no QEMU, no celular ou no Desktop, com o app instalado. A parte 3 traz as permissões ([seção 26.8](26-sdk.md#268-as-permissões)): o app declara no `upaon.toml` o que pede (hoje, a internet) e pede quando precisa; o `vitral` pergunta à pessoa, guarda a resposta e dá o acesso pelo núcleo, que recusa a rede a um app de fora sem o sim; a pessoa tira nas Configurações, na seção Apps. A parte 4 traz a loja ([documento 27](27-loja.md)): o índice assinado pela chave da loja (que não assina o sistema), as contas dos desenvolvedores, a curadoria automática da `upaon-loja`, o `upa loja` e o app Loja, que instala pelo `vitral`. A parte 5 traz as falhas nas bibliotecas ([seção 4.7](04-pacotes.md#47-falhas-de-segurança-nas-bibliotecas-dos-apps)): o SDK anota no manifesto as bibliotecas de cada app, o repositório publica a lista assinada de falhas conhecidas (feita a partir do RustSec pela `upaon-loja`), o `upa` avisa e tira a internet de um app com biblioteca grave (ou bloqueia, numa falha crítica já explorada), o `vitral` e as Configurações respeitam, e a curadoria da loja recusa o app; a versão recompilada devolve a internet. A recompilação automática dos apps da ZinidTech pelo GitHub Actions fica para quando esses apps existirem. Falta o envio pela internet, que espera a chave real da loja. O modo clássico da área de trabalho veio logo depois da loja ([Etapa 15b](#etapa-15b--modo-clássico-da-área-de-trabalho)).
- **Marco:** um app feito fora do repositório principal roda no emulador da Edição Móvel no PC do desenvolvedor, é publicado, instalado pela loja no QEMU, pede permissão de rede e funciona só depois do sim. Quando o repositório marca uma biblioteca desse app como grave, o `upa atualizar` tira dele a internet e avisa; a versão recompilada devolve a internet.

## Etapa 15b — Modo clássico da área de trabalho

Pedido do Rayan em 01/01/2027, para quem prefere o jeito tradicional de um sistema operacional ao modelo Ilhas e Trilho ([documento 21](21-ilhas-e-trilho.md)). Vem depois da loja (decisão dele: "primeiro vamos concluir a loja").

- Um modo clássico no Desktop: janelas soltas, que se sobrepõem e se arrastam livremente, ícones na área de trabalho e uma barra com os apps abertos, no estilo do Windows, ou uma dock, no estilo do Mac e do Ubuntu.
- Em Configurações, Aparência, a escolha entre Ilhas e Trilho e o modo clássico, que vale na hora, sem reiniciar. Os apps não mudam: a `libtela` é a mesma nos dois modos.
- O que já existe continua nos dois: a busca, as notificações, a área de transferência, arrastar texto entre apps, os temas, a escala e os vários monitores.
- **Marco:** a pessoa troca para o modo clássico em Configurações, abre dois apps em janelas que se sobrepõem, move e muda o tamanho delas, abre um app pelo ícone da área de trabalho e volta para Ilhas e Trilho com as janelas abertas.
- Feita em 01/01/2027 ([documento 21](21-ilhas-e-trilho.md#o-modo-clássico)): o Rayan escolheu ter a barra e a dock, com a escolha em Configurações, Aparência.

## Etapa 16 — Edição Upaon TV

- Raspberry Pi 4 ou 5 ligado na TV: boot UEFI, imagem para cartão SD, tela HDMI e USB.
- Interface de 10 pés: fileiras de apps, navegação por foco, OK, Voltar e Início.
- Controle remoto por HDMI-CEC (o controle da própria TV), infravermelho e Bluetooth.
- Som pelo HDMI e um tocador de vídeo (primeiro decodificando no processador; depois por hardware).
- Modo de espera.
- Imagem para baixar: `upaon-tv-raspberrypi.img.xz`, para cartão SD.
- **Marco:** o controle remoto da TV navega pela interface do Upaon no Raspberry Pi, abre um app e toca um vídeo com som.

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
- Mesa por cima, para Vulkan e OpenGL, começando pela Intel integrada (a do PC da Edição Desktop), depois AMD, Raspberry Pi (V3D) e Mali.
- Decodificação de vídeo por hardware.
- **Marco:** o compositor `vitral` desenha pela GPU num PC Intel e no Raspberry Pi, e um vídeo em 1080p toca sem pesar no processador.

## Etapa 20 — Desktop como estação de desenvolvimento

- A biblioteca padrão do Rust (`std`) para o Upaon e uma libc, o mínimo para portar o compilador Rust e o LLVM.
- Compilador Rust e o SDK do Upaon rodando dentro do próprio Upaon.
- Editor de código próprio (o `editor-codigo` do catálogo de programas próprios da ZinidTech), no estilo do VS Code: abas, árvore de arquivos, realce, completar e erros pelo rust-analyzer, terminal embutido, Git, depurador e um botão que compila e abre o app no emulador. Pedido do Rayan em 31/12/2026.
- Terminal, e os emuladores das edições Móvel, Tablet, TV e Relógio dentro do Upaon (os mesmos do SDK da Etapa 15).
- Servidores básicos (web e arquivos) como serviços do `farol`.
- **Marco:** no Desktop do Upaon, um app é escrito, compilado para aarch64 e x86_64 e instalado num celular Upaon pelo Arquipélago.

## Etapa 21 — Desktop para criar: vídeo, jogos e office

O Desktop é a edição mais completa (seção 7.1 das [plataformas](07-plataformas.md#desktop-a-mais-completa-e-a-mais-difícil)). O Upaon segue os dois caminhos ao mesmo tempo (decisão do Rayan em 25/12/2026): os apps próprios, feitos com a `libtela` e o SDK e instalados pela loja, entram nas Etapas 11, 12 e 15; os programas abertos que já existem entram aqui, por uma camada que imita o jeito Unix (e Linux) de chamar o sistema. Os dois convivem no mesmo Desktop, e o usuário escolhe qual usar.

- A camada que imita o Linux ([seção 7.1](07-plataformas.md#como-é-feita-a-camada-que-imita-o-linux)):
  - a tradução das chamadas de sistema do Linux para as do Upaon, escrita do zero em Rust, sem código do núcleo do Linux: arquivos, processos, sinais, threads, memória compartilhada e sockets;
  - um carregador para os programas ELF do Linux, que roda cada um com o mesmo isolamento e as mesmas permissões dos apps próprios;
  - as bibliotecas que esses programas esperam (musl ou glibc, e a Mesa para os gráficos), reaproveitadas como são;
  - uma ponte do `vitral` para os programas desenhados com SDL, e depois com Qt e GTK.
- Programas, nesta ordem: Git, FFmpeg (vídeo e áudio), Godot (jogos), Blender (3D e edição de vídeo), LibreOffice (office).
- Programas próprios para jogos (pedido do Rayan em 31/12/2026), em cima da biblioteca `zinidtech-3d` e da GPU da Etapa 19:
  - `motor-jogos`: motor gráfico próprio e editor de jogos, no estilo do Unreal e do Unity: cena, luz, física, som, scripts em Rust, e o jogo exportado como `.upa` para as edições;
  - `modelagem-3d`: modelar, texturizar, animar e renderizar, salvando no formato que o motor lê e em glTF, que é aberto;
  - começam depois do marco da Etapa 19, um de cada vez (fase 8 do catálogo de programas próprios); até lá, o Godot e o Blender pela camada fazem esse trabalho.
- Áudio com pouco atraso e vários canais; impressão.
- **Marco:** no Desktop do Upaon num PC com GPU Intel, um vídeo é cortado e exportado, um projeto do Godot roda e um `.docx` é aberto, editado e salvo.

## Etapa 22 — Edição Upaon Servidor

Uma edição a mais, com o mesmo núcleo e sem interface gráfica nem `vitral`, para VPS, nuvem e máquinas de servidor (decidido em 26/12/2026). Fica depois da Etapa 21 porque as tecnologias de servidor chegam primeiro pela camada que imita o Linux. Ela também usa as máquinas reais da Etapa 11 (vários processadores, NVMe) e a atualização pela internet da Etapa 9. A ordem Desktop, Móvel, Tablet e TV não muda.

- Acesso e serviços:
  - SSH de verdade (servidor e cliente), no lugar do `ponte shell`;
  - um gerenciador de serviços no `farol`, que liga sites, bancos de dados e APIs no boot, reinicia o que cair e guarda o diário de cada um;
  - a `muralha`, o firewall, com regras de entrada e saída por porta e endereço.
- Máquinas de servidor: os drivers que VPS e nuvens oferecem (virtio de disco e rede, console serial), NVMe, vários processadores e sem tela nenhuma.
- Tecnologias de servidor, primeiro pela camada que imita o Linux e, com o tempo, em versões próprias: Nginx, PostgreSQL, Node.js e Python. O Docker vem por último, porque os contêineres pedem que a camada imite também os namespaces e os cgroups do Linux.
- Imagem própria para baixar, para instalar numa VPS ou numa máquina virtual (seção 7.11).
- **Marco:** numa VPS de verdade, o Upaon Servidor liga sem tela, aceita entrada por SSH e serve um site pelo Nginx com um banco PostgreSQL. Os dois voltam sozinhos depois de um boot e depois de o processo ser derrubado.

## Depois

Mini PC x86_64 na TV, TV box Amlogic, Wi-Fi e Bluetooth nos aparelhos reais, câmera, chamadas pelo modem do celular, GPUs NVIDIA e Adreno. Cada um é um projeto do tamanho de várias etapas.

## Decisões em aberto

(Decidido em 26/12/2026: a camada que imita o Linux na Etapa 21 traduz as chamadas de sistema do Linux para as do Upaon com código escrito do zero em Rust, sem código do núcleo do Linux, e pode ficar com o código fechado. As bibliotecas que os programas esperam, como a musl ou a glibc e a Mesa, são reaproveitadas como são, seguindo as licenças delas. Ver a seção 7.1 das [plataformas](07-plataformas.md#como-é-feita-a-camada-que-imita-o-linux).)

(Decidido em 26/12/2026: o Tablet vem antes da TV. A ordem das edições fica Desktop (Etapas 11 e 12), Móvel (13), Tablet (14), TV (16) e Relógio (17); os apps de terceiros e a loja continuam na Etapa 15.)

(Decidido em 26/12/2026: o Upaon terá uma edição Servidor, sem interface gráfica, com SSH, gerenciador de serviços, firewall e as tecnologias de servidor pela camada que imita o Linux. Entra como Etapa 22, depois da camada da Etapa 21.)

(Decidido em 26/12/2026: falhas de segurança nas bibliotecas dos apps são tratadas em camadas, com a lista do que vai dentro de cada pacote, a lista assinada de falhas conhecidas, a conferência no `upa atualizar` pela gravidade e a recompilação automática dos apps da ZinidTech. Bloquear o app fica só para falha crítica já explorada. Entra na Etapa 15.)

(Decidido em 25/12/2026: os comandos básicos têm nome em português, e os nomes do Unix ficam como atalhos, para tutoriais e hábitos de quem vem do Linux continuarem servindo.)

- **Licença do código.** Sugestão: MIT ou Apache-2.0, as mais comuns em Rust. Enquanto não houver licença, ninguém pode reutilizar o código legalmente.

(Decidido em 25/12/2026: a ordem das edições é Desktop, Móvel e TV. O Desktop vem primeiro, no computador, já com periféricos diferentes, como monitor touchscreen. Tablet e Relógio continuam depois. O PinePhone é o primeiro aparelho ARM real, sem uma placa de passagem antes; o Raspberry Pi vem com a TV.)

(Decidido em 25/12/2026: o Desktop terá as duas opções. Os apps próprios do Upaon, feitos com a `libtela` e o SDK e instalados pela loja, entram nas Etapas 11, 12 e 15. Os programas abertos que já existem, como FFmpeg, Godot, Blender e LibreOffice, rodam por uma camada que imita o jeito Unix e Linux de chamar o sistema, na Etapa 21, depois da biblioteca padrão do Rust e da libc na Etapa 20.)
