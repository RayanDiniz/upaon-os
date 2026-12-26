# 9. Processos e chamadas de sistema

Desde a Etapa 3, programas rodam fora do núcleo, em modo usuário: EL0 no ARM e anel 3 no x86_64. Este documento descreve como um processo nasce, como o núcleo reveza os processos, a memória de cada um e as chamadas de sistema. Os números e códigos ficam no pacote [`libs/abi`](../libs/abi/src/lib.rs), usado pelo núcleo e pela `libupaon`, então os dois lados nunca discordam.

## 9.1 Como um programa chega a rodar

1. O `cargo xtask compilar` compila os programas de `sistema/` para cada arquitetura e junta todos num `initrd.tar`, na pasta `bin/` (que o núcleo mostra em `/sistema/atual/bin`).
2. O Limine carrega o `initrd.tar` na memória junto com o núcleo (é um módulo, em `imagem/limine.conf`).
3. Um processo (o `mare`, por exemplo) pede `criar_processo` com o caminho do programa, e o núcleo cria um processo: um espaço de endereços novo, as partes do ELF copiadas para páginas novas, uma pilha para o programa (com os argumentos no topo) e uma pilha no núcleo.
4. O agendador põe o processo na fila. Na vez dele, o núcleo troca o espaço de endereços e entra no programa em modo usuário.
5. Quando o programa chama `sair`, ou faz algo proibido, o processo termina. O pai recolhe o código de saída com `esperar` e o núcleo devolve toda a memória dele.

Desde a Etapa 4, o núcleo cria só o primeiro processo, o `farol`; os outros são criados pelo `farol` e pelo shell `mare` (ver o [documento de arquivos e shell](10-arquivos-e-shell.md)). O monitor do núcleo (o prompt `upaon>`) continua existindo na segunda entrada do menu de boot, para os testes.

## 9.2 Memória de um processo

A metade baixa do espaço de endereços é do processo, e a metade alta é do núcleo, igual em todos (seção 8.6). No ARM, as duas metades usam tabelas separadas (TTBR0 e TTBR1), e trocar de processo é só trocar o TTBR0. No x86_64 é uma tabela só: cada processo leva uma cópia das 256 entradas do topo que apontam para o núcleo, e essas entradas nunca mudam, porque as tabelas de baixo delas já são criadas quando o núcleo liga.

| Região | Endereço | Permissão do programa |
|---|---|---|
| Página zero | `0x0` a `0xfff` | Nenhuma (pega ponteiro nulo) |
| Código do programa | a partir de `0x40_0000` | Ler e executar |
| Constantes | logo depois, em página nova | Só ler |
| Dados | logo depois, em página nova | Ler e escrever |
| Memória do `mapear` (heap) | a partir de `0x1000_0000_0000` | Ler e escrever, sem execução |
| Pilha (64 KiB) | até `0x7fff_ffff_0000` | Ler e escrever, sem execução |
| Metade alta (núcleo) | de `0xffff_0000_0000_0000` em diante | Nenhuma |

O núcleo nunca executa código de programa (PXN no ARM; no x86_64 isso vem com o SMEP, na Etapa 7). Nenhuma página é gravável e executável ao mesmo tempo.

## 9.3 Agendador

- Revezamento simples e preemptivo: a cada tique do relógio (100 por segundo) o processo que está rodando vai para o fim da fila e o próximo pronto roda.
- O processo 0 é o próprio núcleo. Com o `farol` rodando, ele é só o "ocioso": roda quando ninguém mais está pronto e espera a próxima interrupção. No monitor de testes, é ele quem mostra o prompt.
- Estados: pronto, rodando, dormindo (até um tique), esperando (uma linha do console, um canal ou um filho terminar) e terminado (esperando ser recolhido).
- Cada processo tem uma pilha de 32 KiB dentro do núcleo, com uma área sem mapa embaixo. Interrupções e chamadas de sistema do processo rodam nela, e o estado dele fica guardado nela enquanto ele não roda.
- Trocar de processo é trocar de pilha no núcleo (`arq/*/contexto.rs`). No x86_64, a TSS e a área do `syscall` passam a apontar para a pilha do processo novo; no ARM, a pilha do processo já é o SP_EL1.
- As travas do núcleo desligam as interrupções enquanto estão pegas, então o relógio nunca tira a vez de quem segura uma trava. Com vários processadores, a trava também espera o outro processador soltar (o bit dela é atômico).
- Vários processadores (Etapa 11, por enquanto no x86_64): a fila é uma só, e cada processador tem o próprio processo atual e um ocioso só dele (o 0 no primeiro). O primeiro recebe o relógio e as interrupções dos dispositivos e, a cada tique, repassa o tique aos outros pelo APIC. Um processo marca em que processador está desde que é escolhido até a troca seguinte terminar de guardar o contexto dele (`terminar_troca`); antes disso, nenhum outro processador o escolhe e o pai não o recolhe. Como um aviso de outro processador pode chegar entre a conferência e o `bloquear`, quem bloqueia acorda sozinho depois de dois tiques e confere de novo.

## 9.4 Chamadas de sistema

Como chamar:

| | ARM (aarch64) | x86_64 |
|---|---|---|
| Instrução | `svc #0` | `syscall` |
| Número | `x8` | `rax` |
| Argumentos | `x0` a `x5` | `rdi`, `rsi`, `rdx`, `r10`, `r8`, `r9` |
| Resposta | `x0` | `rax` |

A resposta é zero ou mais quando dá certo e negativa quando dá erro. No x86_64, o `syscall` estraga o `rcx` e o `r11`.

| Número | Chamada | O que faz |
|---|---|---|
| 0 | `sair(codigo)` | Termina o processo. Não volta. |
| 1 | `escrever(descritor, endereco, tamanho)` | Escreve na saída (1) ou nos erros (2). Por enquanto os dois vão para a serial e a tela. Devolve quantos bytes escreveu. |
| 2 | `meu_pid()` | Número do processo. |
| 3 | `dormir(milissegundos)` | Para o processo por pelo menos esse tempo. |
| 4 | `tempo()` | Milissegundos desde que o aparelho ligou (de 10 em 10, a cada tique). |
| 5 | `info_sistema(endereco, tamanho)` | Escreve "Upaon <versão> (<arquitetura>)". Devolve quantos bytes escreveu. |
| 6 | `ceder()` | Passa a vez para o próximo processo. |
| 7 a 25 | arquivos, processos e canais | Ver a seção 10.4. |
| 26 a 28 | discos e console | Ver as seções 11.5 e 11.7. |
| 29 a 34 | rede | Ver a seção 12.5. |
| 35 a 39 | usuários | Ver a seção 13.3. |
| 40 | `ligar` | Ver a seção 14.2. |
| 41 | `relogio()` | Segundos desde 1970 (UTC), do relógio do aparelho. Ver a seção 15.1. |
| 42 a 45 | tela, eventos e memória compartilhada | `abrir_tela`, `trocar_quadro`, `ler_eventos` e `compartilhar`. Ver a seção 17.1. |

| Erro | Código | Quando |
|---|---|---|
| Chamada desconhecida | -1 | O número não existe. |
| Endereço inválido | -2 | O endereço não é do programa, passa do fim da metade baixa, ou o núcleo precisa escrever numa página que o programa só pode ler. |
| Descritor inválido | -3 | O descritor não existe. |

Os erros a partir de -4 estão na seção 10.4. Todo endereço que vem de um programa é conferido antes de ser usado: precisa estar na metade baixa, inteiro mapeado para o programa e, se o núcleo for escrever, gravável pelo programa. O núcleo copia os bytes pelo mapa direto da memória física, nunca pelo endereço que o programa passou. As outras chamadas da seção 1.6 entram nas etapas que precisam delas.

## 9.5 Quando um programa erra

Se um programa acessa memória que não é dele, executa uma instrução proibida ou causa outra exceção, só ele é encerrado, com código -1. O `mare` avisa que o programa foi encerrado, e o motivo fica no diário do núcleo (`diario -s nucleo`). No monitor, o motivo aparece direto, por exemplo:

```
Processo 3 (provas) foi encerrado pelo núcleo: falha de página no endereço 0xffffffff80000000 (rip 0x40086c)
```

O sistema continua funcionando. Um erro dentro do próprio núcleo ainda mostra a tela de erro, como na Etapa 2. No monitor, Ctrl+C encerra os programas que o `rodar` está esperando.

## 9.6 Escrevendo um programa

Todo programa usa a [`libupaon`](../libs/libupaon/src/lib.rs). O mínimo é:

```rust
#![no_std]
#![no_main]

libupaon::programa!(principal);

fn principal() -> i32 {
    libupaon::imprimirln!("Olá!");
    0
}
```

O pacote fica em `sistema/<nome>/`, com um `build.rs` que passa ao linker o script `libs/libupaon/programa-<arquitetura>.ld` (copie o de `sistema/ola`). Depois é só pôr o nome na lista `PROGRAMAS` de `ferramentas/xtask/src/programas.rs` e no `Cargo.toml` do workspace. O programa aparece em `/sistema/atual/bin` e o `mare` acha pelo nome. Para usar `Vec` e `String`, ponha `extern crate alloc;`: a `libupaon` traz o alocador.

Os programas usam os mesmos alvos do núcleo (`aarch64-unknown-none-softfloat` e `x86_64-unknown-none`), sem ponto flutuante por hardware. Por isso o núcleo ainda não guarda os registros de ponto flutuante na troca de processo. Isso muda quando um programa precisar de contas com vírgula rápidas, como a calculadora da Etapa 10.

## 9.7 Programas da Etapa 3

| Programa | O que faz |
|---|---|
| `ola` | Diz olá do modo usuário, com o número do processo e o sistema, e termina. |
| `contar` | Conta de 1 a 5 ocupando o processador entre um número e outro. Dois `contar` ao mesmo tempo alternam as linhas: é o agendador revezando. |
| `provas` | Testa as chamadas de sistema e a recusa de endereços inválidos, e no fim lê a memória do núcleo para conferir que é encerrado. |
