# 1. Arquitetura do sistema

Este documento explica as decisões de base do Upaon e o motivo de cada uma.

## 1.1 Arquitetura de processador

**ARM64 (aarch64), e só ela no começo.** O Upaon é para smartphone e smart TV, e quase todos esses aparelhos usam processadores ARM de 64 bits.

| Fase | Onde roda |
|---|---|
| Desenvolvimento | QEMU `virt` aarch64, com UEFI |
| Primeira placa | Raspberry Pi 4 ou 5 ligado na TV |
| Aparelhos | TV box Amlogic e PinePhone |

Detalhes do hardware, e do que não é realista, em [Celular e smart TV](07-celular-e-tv.md).

O x86_64 não é alvo. Mesmo assim, todo código que depende do processador fica em `nucleo/src/arq/<arquitetura>/`, e o resto do núcleo só conversa com essas pastas por uma interface comum (interrupções, tabelas de páginas, troca de contexto, relógio). Assim outra arquitetura pode entrar sem reescrever o núcleo.

No ARM, o hardware é descrito por uma **árvore de dispositivos** (Device Tree) que o firmware entrega no boot, em vez da varredura de PCI e das tabelas ACPI do PC. O núcleo lê essa árvore para achar a tela, o toque, o relógio e os controladores.

## 1.2 Tipo de núcleo

**Monolítico modular.**

| Tipo | Como funciona | Vantagem | Custo |
|---|---|---|---|
| Monolítico (Linux, BSDs) | Drivers, sistema de arquivos e rede rodam dentro do núcleo | Simples de começar, rápido | Um driver com defeito derruba tudo |
| Micronúcleo (seL4, Minix, Redox) | Só o mínimo no núcleo; drivers são processos separados | Mais isolamento e segurança | Muito mais trabalho com mensagens entre processos antes de ter um terminal |
| Híbrido (Windows NT, macOS) | Meio-termo | Flexível | Complexo de projetar sozinho |

Para um projeto de uma pessoa, o micronúcleo atrasa demais o primeiro terminal. A escolha é monolítica, com duas regras para não fechar a porta:

1. Cada driver implementa uma interface (um *trait* em Rust), como `DispositivoDeBloco` ou `PlacaDeRede`. O núcleo nunca chama o driver direto.
2. O Rust já impede a maior parte dos erros de memória dentro do núcleo, o que dá parte do isolamento que o micronúcleo daria.

Se um dia valer a pena, um driver pode virar processo sem mudar quem o usa.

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
| Árvore de dispositivos | `fdt` | Ler o DTB que descreve o hardware ARM |

Nenhuma delas é Linux ou depende dele.

## 1.4 Boot

```
Firmware UEFI (EDK2 no QEMU e no Raspberry Pi, U-Boot nas TV boxes e no PinePhone)
   └── Limine  (lê /boot/limine.conf, confere o hash do núcleo)
         └── nucleo.elf  (recebe mapa de memória, tela, árvore de dispositivos e o initrd)
               └── farol  (primeiro processo, PID 1)
                     └── perfil: interface de TV ou de celular (e o shell mare para desenvolvimento)
```

- **Limine** foi escolhido porque já entrega o processador em modo 64 bits, com a MMU ligada, a tela configurada, o mapa de memória e a árvore de dispositivos. Isso pula semanas de trabalho de boot em assembly.
- A imagem de boot tem uma partição EFI em FAT32 com o Limine e o núcleo.
- No começo, os programas vêm num **initrd** em formato `tar`, carregado na memória junto com o núcleo. O armazenamento de verdade entra na Etapa 5.

## 1.5 Partes do núcleo

| Parte | Pasta em `nucleo/src/` | O que faz |
|---|---|---|
| Entrada e arquitetura | `arq/aarch64/` | Níveis de exceção (EL1 núcleo, EL0 apps), tabela de vetores, GIC, troca de contexto, chamadas de sistema (`svc`) |
| Árvore de dispositivos | `dt/` | Lê o DTB e liga cada peça ao driver certo |
| Saída de texto | `console/` | Serial PL011 (para logs e testes) e texto na tela, com fonte própria |
| Memória física | `mem/fisica.rs` | Controla quais páginas de 4 KiB da RAM estão livres |
| Memória virtual | `mem/virtual.rs` | Tabelas de páginas, espaço separado por processo, páginas não executáveis |
| Heap do núcleo | `mem/heap.rs` | `alloc` para o núcleo usar `Vec`, `Box` e `String` |
| Relógio | `tempo/` | Temporizador genérico do ARM (troca de tarefa) e RTC (data e hora) |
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

A biblioteca `libupaon` embrulha essas chamadas em funções Rust, e todo programa do sistema usa ela. Diferente do Unix, não haverá `fork`: um processo novo nasce já com o programa carregado (`criar_processo`), o que é mais simples e mais seguro.

## 1.7 Como compilar e rodar

Tudo passa por um único comando no computador de desenvolvimento (Linux, Windows com WSL ou macOS). O núcleo é compilado para aarch64 de qualquer computador, e o QEMU emula o aparelho ARM:

```
cargo xtask rodar      # compila núcleo e programas, monta a imagem e abre o QEMU
cargo xtask testar     # roda os testes dentro do QEMU sem janela
cargo xtask imagem     # gera upaon.img para gravar num cartão SD (Raspberry Pi)
```

O `xtask` é um programa Rust do próprio repositório, em `ferramentas/xtask/`. Assim ninguém precisa de scripts diferentes por sistema.
