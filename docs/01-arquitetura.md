# 1. Arquitetura do sistema

Este documento explica as decisões de base do Upaon e o motivo de cada uma.

## 1.1 Arquiteturas de processador

**ARM64 (aarch64) e x86_64, as duas desde a Etapa 0.**

| Arquitetura | Para quê | Onde roda |
|---|---|---|
| **aarch64** | Celulares e TV boxes (as edições Móvel e TV) | QEMU `virt`, Raspberry Pi na TV, TV box Amlogic, PinePhone |
| **x86_64** | PCs e notebooks da Edição Desktop, a primeira a chegar ao hardware real; mini PCs usados como TV box, tablets e notebooks com tela de toque Intel/AMD, emuladores; e desenvolvimento mais rápido no próprio PC | QEMU `q35` (com aceleração KVM em PCs Linux), qualquer PC com UEFI |

Detalhes das plataformas, do hardware e do que não é realista, em [Plataformas](07-plataformas.md).

### Como o núcleo fica portável

- Tudo que depende do processador fica em `nucleo/src/arq/aarch64/` e `nucleo/src/arq/x86_64/`. Cada pasta implementa a mesma interface: interrupções, tabelas de páginas, troca de contexto, chamadas de sistema, relógio e a forma de descobrir o hardware.
- Todo o resto (memória, processos, arquivos, rede, gráficos, shell, `upa`, apps) é escrito uma vez e compila para as duas.
- Descoberta de hardware: no ARM, pela **árvore de dispositivos** (Device Tree) que o firmware entrega; no x86_64, pelas tabelas **ACPI** e pelo barramento **PCI**. Os drivers virtio (disco, rede, tela, toque) servem para as duas no QEMU.
- O GitHub Actions compila e liga o Upaon no QEMU das duas arquiteturas em toda PR. Uma mudança que quebra uma delas não entra.
- Os pacotes `.upa` são publicados por arquitetura, cada uma com o seu índice.

### Qual vem primeiro e quanto custa

Em cada etapa, as duas arquiteturas avançam juntas, para uma não ficar para trás. A diferença de trabalho está só nas partes de baixo nível:

| Parte | Trabalho extra por ter as duas |
|---|---|
| Boot, interrupções, memória virtual, troca de contexto, chamadas de sistema (Etapas 0 a 3) | Quase o dobro: cada uma é escrita uma vez para ARM (GIC, EL0/EL1, `svc`) e outra para x86_64 (APIC, anéis 0/3, `syscall`) |
| Descoberta de hardware | Duas formas (Device Tree e ACPI/PCI) atrás da mesma interface |
| Shell, comandos, arquivos, rede, pacotes, gráficos, apps (Etapas 4 em diante) | Quase nenhum: o mesmo código compila para as duas |
| Drivers de aparelhos reais | Só para a arquitetura do aparelho (Raspberry Pi e PinePhone são ARM) |

Na conta geral, as Etapas 0 a 3 levam cerca de 1,5 vez o tempo de uma arquitetura só, e o resto quase não muda. Em troca, escrever para duas arquiteturas desde cedo obriga o núcleo a ficar bem separado, o que facilita qualquer porte futuro (como RISC-V).

Quando as duas não couberem no mesmo passo, a ordem é: aarch64 é a referência do produto, e x86_64 acompanha dentro da mesma etapa.

## 1.2 Tipo de núcleo

**Monolítico modular, com os drivers grandes fora do núcleo.**

| Tipo | Como funciona | Vantagem | Custo |
|---|---|---|---|
| Monolítico (Linux, BSDs) | Drivers, sistema de arquivos e rede rodam dentro do núcleo | Simples de começar, rápido | Um driver com defeito derruba tudo |
| Micronúcleo (seL4, Minix, Redox) | Só o mínimo no núcleo; drivers são processos separados | Mais isolamento e segurança | Muito mais trabalho com mensagens entre processos antes de ter um terminal |
| Híbrido (Windows NT, macOS) | Meio-termo | Flexível | Complexo de projetar sozinho |

Para um projeto de uma pessoa, o micronúcleo atrasa demais o primeiro terminal. A escolha é monolítica, com duas regras para não fechar a porta:

1. Cada driver implementa uma interface (um *trait* em Rust), como `DispositivoDeBloco` ou `PlacaDeRede`. O núcleo nunca chama o driver direto.
2. O Rust já impede a maior parte dos erros de memória dentro do núcleo, o que dá parte do isolamento que o micronúcleo daria.

Se um dia valer a pena, um driver pode virar processo sem mudar quem o usa. Isso já está previsto para os drivers enormes e de risco (GPU, Wi-Fi, Bluetooth), que rodam como processos isolados pela IOMMU. Detalhes, e como o mesmo núcleo serve do relógio ao computador, em [Núcleo para qualquer hardware](08-nucleo-e-drivers.md).

## 1.3 Linguagem

**Rust, em modo `no_std`, com assembly só onde não há outro jeito** (entrada do núcleo, troca de contexto, chamadas de sistema).

| Critério | Rust | C |
|---|---|---|
| Erros de memória (estouro de buffer, uso após liberar) | Barrados pelo compilador fora dos blocos `unsafe` | Responsabilidade do programador |
| Material de estudo para sistemas | Bom e crescendo (phil-opp, Redox, Theseus) | Enorme (OSDev, xv6, Linux) |
| Bibliotecas prontas sem sistema operacional | Muitas: TCP/IP, compressão, criptografia | Poucas e espalhadas |
| Curva de aprendizado | Maior no começo | Menor no começo |
| Ferramentas | `cargo` cuida de compilação cruzada e testes | Make, linker scripts e compilador cruzado à mão |

O Rust pesa mais no começo, mas paga de volta em segurança, que é um dos objetivos do sistema. Os programas do terminal também serão em Rust, para dividir código com o núcleo.

Regras do projeto:
- Todo bloco `unsafe` tem um comentário `// SEGURANÇA:` explicando por que está correto.
- Programas do sistema usam `#![forbid(unsafe_code)]` sempre que possível.
- A versão do Rust fica fixa em `rust-toolchain.toml`, para todo mundo compilar igual.

### O que significa "do zero"

O núcleo, o shell, os comandos e o gerenciador de pacotes são escritos aqui. Para partes muito especializadas, o projeto usa bibliotecas Rust abertas que funcionam sem sistema operacional, em vez de reinventar:

| Parte | Biblioteca | Motivo |
|---|---|---|
| Pilha TCP/IP | `smoltcp` | Implementar TCP corretamente leva anos |
| Criptografia (Ed25519, SHA-256, Argon2) | `ed25519-dalek`, `sha2`, `argon2` | Nunca se escreve criptografia própria |
| Compressão | `ruzstd` | Formato zstd, usado nos pacotes |
| Protocolo de boot | `limine` (crate) | Lê as informações que o Limine entrega |
| Heap do núcleo | `linked_list_allocator` | Algoritmo de blocos livres já testado; o Upaon cuida das páginas e do crescimento |
| Fonte da tela | `font8x8` | Desenhos de letras 8x8 em domínio público |

Nenhuma delas é Linux ou depende dele.

A árvore de dispositivos e o básico do ACPI são lidos por código próprio (`dt/` e `acpi/`): o Upaon precisa de pouco deles, e é um bom lugar para aprender como o hardware se descreve. Quando o núcleo precisar interpretar o AML, o código que vem dentro das tabelas ACPI, vale avaliar a crate `acpi`.

## 1.4 Boot

```
Firmware UEFI (EDK2 no QEMU e no Raspberry Pi, U-Boot nas TV boxes e no PinePhone)
   └── arranque  (gerenciador de boot próprio: menu das gerações, confere a assinatura do núcleo)
         └── nucleo.elf  (recebe mapa de memória, tela, árvore de dispositivos e o initrd)
               └── farol  (primeiro processo, PID 1)
                     └── edição: interface de celular, TV, computador, tablet ou relógio (e o shell mare)
```

- Até a Etapa 9, quem ligava o núcleo era o **Limine**, que já entrega o processador em modo 64 bits, com a MMU ligada, a tela configurada, o mapa de memória e a árvore de dispositivos. Isso pulou semanas de trabalho de boot em assembly.
- Desde a última parte da Etapa 9, quem liga é o `arranque`, um gerenciador de boot próprio em Rust que fala o mesmo protocolo do Limine com o núcleo. Ele mostra o menu das gerações, confere a assinatura do núcleo e volta sozinho para a geração anterior quando uma atualização não liga. O Limine fica na imagem como reserva. Detalhes no [gerenciador de boot](16-gerenciador-de-boot.md).
- A imagem de boot tem uma partição EFI com o `arranque`, o Limine e o núcleo.
- No começo, os programas vêm num **initrd** em formato `tar`, carregado na memória junto com o núcleo. O armazenamento de verdade entra na Etapa 5.

## 1.5 Partes do núcleo

| Parte | Pasta em `nucleo/src/` | O que faz |
|---|---|---|
| Arquitetura ARM | `arq/aarch64/` | Níveis de exceção (EL1 núcleo, EL0 apps), tabela de vetores, GIC, troca de contexto, chamadas de sistema (`svc`) |
| Arquitetura x86_64 | `arq/x86_64/` | GDT, IDT, APIC, anéis 0 e 3, troca de contexto, chamadas de sistema (`syscall`/`sysret`) |
| Descoberta de hardware | `dt/` e `acpi/` | Lê a árvore de dispositivos (ARM) ou as tabelas ACPI e o PCI (x86_64) e liga cada peça ao driver certo |
| Saída de texto | `console/` | Serial (PL011 no ARM, COM1 no x86_64) para logs e testes, e texto na tela com fonte própria |
| Memória física | `memoria/fisica.rs` | Controla quais páginas de 4 KiB da RAM estão livres |
| Memória virtual | `memoria/paginas.rs` e `arq/*/mmu.rs` | Tabelas de páginas, espaço separado por processo, páginas não executáveis |
| Heap do núcleo | `memoria/heap.rs` | `alloc` para o núcleo usar `Vec`, `Box` e `String` |
| Relógio | `tempo/` | Temporizador genérico do ARM ou do APIC (troca de tarefa) e RTC (data e hora) |
| Processos e agendador | `proc/` | Processos, threads, agendamento preemptivo por fatias de tempo |
| Carregador de programas | `proc/elf.rs` | Lê ELF64 e monta o processo na memória |
| Chamadas de sistema | `chamadas/` | A interface entre programas e núcleo (ver 1.6) |
| Sistema de arquivos virtual | `arquivos/` | VFS, com `ramfs`, `tarfs` (initrd), `ext2` e o `infofs` (informações do sistema) |
| Camada de hardware e drivers | `hal/` e `drivers/` | Interfaces de tela, toque, teclas, áudio, energia e armazenamento, e os drivers virtio do QEMU; depois os do Raspberry Pi, Amlogic e PinePhone |
| Energia | `energia/` | Suspender e acordar, frequência do processador, travas de acordado |
| Rede | `rede/` | Liga a `smoltcp` aos drivers de rede e às chamadas de sistema |
| Segurança | `seguranca/` | Usuários, permissões e conferência de ponteiros vindos dos programas |

## 1.6 Chamadas de sistema

O Upaon tem sua própria interface de chamadas, pequena e documentada, em vez de imitar a do Linux. As primeiras:

| Grupo | Chamadas |
|---|---|
| Processos | `sair`, `criar_processo` (carrega um programa novo), `esperar`, `matar`, `meu_pid`, `dormir` |
| Arquivos | `abrir`, `ler`, `escrever`, `fechar`, `posicionar`, `info_arquivo`, `listar_pasta`, `criar_pasta`, `remover`, `renomear` |
| Memória | `mapear`, `desmapear` |
| Comunicação | `criar_canal` (pipe), `duplicar` |
| Usuários | `meu_usuario`, `trocar_usuario` |
| Rede | `socket`, `conectar`, `escutar`, `aceitar` |
| Sistema | `info_sistema`, `desligar`, `reiniciar`, `suspender` |
| Tela e entrada | `abrir_tela`, `trocar_quadro`, `ler_eventos` (usadas pelo compositor e pelo serviço de entrada) |

As que já existem, com os números e o jeito de chamar em cada arquitetura, estão no [documento de processos](09-processos.md).

A biblioteca `libupaon` embrulha essas chamadas em funções Rust, e todo programa do sistema usa ela. Diferente do Unix, não haverá `fork`: um processo novo nasce já com o programa carregado (`criar_processo`), o que é mais simples e mais seguro.

## 1.7 Como compilar e rodar

Tudo passa por um único comando no computador de desenvolvimento (Linux, Windows com WSL ou macOS). O núcleo é compilado para as duas arquiteturas de qualquer computador, e o QEMU emula o aparelho:

```
cargo xtask rodar                  # compila e abre o Upaon no QEMU (aarch64 por padrão)
cargo xtask rodar --arq x86_64     # o mesmo, em x86_64
cargo xtask testar                 # roda os testes e liga as duas arquiteturas no QEMU sem janela
cargo xtask imagem --arq aarch64   # gera a imagem para gravar num cartão SD ou pendrive
```

O `xtask` é um programa Rust do próprio repositório, em `ferramentas/xtask/`. Assim ninguém precisa de scripts diferentes por sistema.
