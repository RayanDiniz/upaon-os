# 16. Gerenciador de boot

Desde a última parte da Etapa 9, quem liga o Upaon é o `arranque`, um gerenciador de boot próprio escrito em Rust. Ele faz o que o Limine fazia: carrega o núcleo num endereço sorteado, monta as tabelas de páginas e entrega a mesma informação que o Limine entregava. O que ele traz de novo:

- a tela da ZinidTech e um menu com as gerações do sistema;
- a conferência da assinatura do núcleo e do initrd de cada geração;
- a volta sozinha para a geração anterior quando uma atualização não liga três vezes seguidas.

O Limine continua na imagem, como reserva.

## 16.1 Onde fica

O `arranque` é um programa UEFI (`boot/arranque`, alvos `x86_64-unknown-uefi` e `aarch64-unknown-uefi`, Rust estável). A partição EFI da imagem tem:

| Arquivo | O que é |
|---|---|
| `EFI/BOOT/BOOTX64.EFI` ou `BOOTAA64.EFI` | O `arranque`. O firmware liga este arquivo sozinho. |
| `EFI/UPAON/LIMINE.EFI` | O Limine, a reserva, ligado pela última entrada do menu |
| `boot/arranque.toml` | A configuração (16.4) |
| `boot/nucleo.elf`, `initrd.tar`, `nucleo.sig`, `chaves.toml`, `chaves.sig` | O núcleo da imagem de boot, assinado (16.3) |
| `boot/limine/limine.conf` | A configuração do Limine |

A partição EFI é FAT16 com o rótulo `UPAON BOOT`, montada pelo `xtask` (`ferramentas/xtask/src/fat.rs`). Na ISO, ela vai como a imagem de boot UEFI do `xorriso`.

## 16.2 Do firmware ao núcleo

1. O firmware liga o `arranque`, que escreve `Upaon: gerenciador de boot 0.12.0` e mostra a tela da ZinidTech.
2. O `arranque` procura o disco de dados: a partição ext2 com o rótulo `upaon-dados`, lida pelo próprio UEFI (somente leitura, `src/ext2.rs`). Ele lê:
   - `sistema/geracao`, a geração em uso;
   - `sistema/partida-ok`, o último boot confirmado;
   - de cada `sistema/geracoes/N`, o `boot/nucleo.elf` com os outros arquivos de boot.
3. Ele lê a variável UEFI `UpaonPartida` e decide a ordem das tentativas (16.5).
4. Ele mostra o menu e espera `espera` segundos. As setas mudam a escolha, Enter liga, e qualquer tecla para a contagem.
5. Ele confere a assinatura do núcleo escolhido (16.3). Se ela falhar, escreve `Upaon: recusei a geração N: …` e passa para a próxima da ordem. A última da ordem é sempre a imagem de boot.
6. Ele grava a tentativa na variável `UpaonPartida` e monta a linha de comando do núcleo: `partida=<número sorteado> geracao=<N>`.
7. Ele carrega o núcleo:
   - copia o ELF para páginas novas, num endereço sorteado (KASLR) alinhado a 2 MiB, dentro de 1 GiB na metade alta;
   - aplica as relocações `RELATIVE`;
   - monta as tabelas de páginas, com a RAM mapeada duas vezes (endereço igual ao físico e o mapa direto em `0xffff_8000_0000_0000`) e o núcleo em páginas de 4 KiB;
   - responde aos pedidos do protocolo Limine que o núcleo faz.
8. Ele sai do UEFI (`ExitBootServices`), monta o mapa de memória final, ordenado e sem pedaços repetidos, e pula para o núcleo, por um trampolim em assembly que troca as tabelas de páginas. No ARM, o trampolim também desliga e religa a MMU, acerta o MAIR e o TCR e sincroniza o cache de instruções.

O núcleo não percebeu a troca: ele continua lendo os mesmos pedidos do protocolo Limine (memória, tela, mapa direto, ACPI ou árvore de dispositivos, módulos e linha de comando). Só a linha `Carregado por` mudou: agora diz `Upaon (gerenciador de boot próprio)`. A linha de comando aparece em `/info/partida`.

## 16.3 Assinatura do núcleo

Cada geração leva o seu núcleo, porque o núcleo virou um pacote: `pacotes/receitas/nucleo.toml`, essencial, com `boot/nucleo.elf`, `initrd.tar`, `nucleo.sig`, `chaves.toml` e `chaves.sig`. Um `upa atualizar` que traz um núcleo novo monta uma geração nova com ele, como faz com qualquer outro pacote.

A conferência usa a mesma cadeia de chaves dos pacotes ([seção 14.3](14-pacotes-e-geracoes.md)):

1. A chave raiz da ZinidTech vem embutida no `arranque` na hora de compilar (`UPAON_CHAVE_RAIZ`).
2. A raiz assina o `chaves.toml` (o `chaves.sig`), que lista as chaves de publicação.
3. Uma chave de publicação assina o `nucleo.sig`, sobre a mensagem `upaon-nucleo\n<SHA-256 do núcleo>\n<SHA-256 do initrd>\n`.

O `arranque` só liga um núcleo e um initrd com assinatura válida. Assim, quem trocar o núcleo no disco de dados não consegue fazer o Upaon ligar com ele. A imagem de boot também é conferida.

Na imagem de teste, as chaves são as de desenvolvimento, criadas pelo `xtask`. Nas imagens publicadas pelo GitHub Actions, são as chaves reais ([seção 15.6](15-https-e-atualizacao.md)).

Ainda não é o *Secure Boot* do UEFI: o firmware não confere o próprio `arranque`. Assinar o `arranque` com uma chave que o firmware aceite fica para a etapa dos aparelhos reais.

## 16.4 Configuração

`boot/arranque.toml`, na partição EFI:

```toml
# Segundos com o menu na tela antes de ligar a entrada padrão.
espera = 3
# upaon (o sistema), monitor (o prompt do núcleo, para testes) ou limine.
padrao = "upaon"
```

A imagem de teste do monitor (`upaon-<arq>-monitor.iso`) vem com `padrao = "monitor"`.

A imagem de instalação (o pendrive ou a ISO) tem também `imagem = true` (Etapa 12d). O instalador grava no disco a versão sem essa linha (`boot/instalacao/arranque.toml`), e o mesmo vale para o `limine.conf` (`boot/instalacao/limine.conf`).

O menu mostra só o que uma pessoa usa (Etapa 12d). À vista, nesta ordem:

| Entrada | O que liga |
|---|---|
| `Testar o Upaon` (só na imagem, com `imagem = true`) | O núcleo da imagem com `modo=teste`: a área de trabalho abre sem senha, e o `farol` não monta os discos do computador. É a entrada padrão quando o computador não tem um disco do Upaon. |
| `Instalar o Upaon` (só na imagem) | O mesmo, com `modo=instalar`: o `vitral` abre só o instalador, na tela inteira. |
| `Upaon` (no sistema instalado, ou na imagem quando o computador tem um disco do Upaon) | A geração em uso. No primeiro boot, sem geração, o núcleo da partição de boot, que instala a geração 1. É a entrada padrão quando há um disco do Upaon. |
| `Opções avançadas` | Abre o submenu, que termina em `Voltar`. |

Em `Opções avançadas`:

| Entrada | O que liga |
|---|---|
| `Upaon, geração N`, uma por geração no disco, da mais nova para a mais velha | O núcleo dessa geração, para voltar a uma anterior depois de uma atualização. A em uso diz `(em uso)`; uma que não ligou da última vez diz `(não ligou)`. |
| `Upaon, com um processador só` | O mesmo núcleo da entrada `Upaon`, com `processadores=1` na linha de comando: o núcleo não acorda os outros processadores. Serve para máquinas virtuais em que isso derruba a máquina. |
| `Monitor do núcleo (testes)` | O núcleo da imagem de boot com o prompt `upaon>` |
| `Limine (reserva)` | O Limine, que liga o núcleo da imagem de boot como antes |

Quando a entrada padrão é avançada (o monitor, na imagem de teste do monitor), o menu já abre no submenu, e a contagem liga essa entrada sozinha. No console, o menu aparece inteiro, com as entradas avançadas embaixo de `Opções avançadas:`. A entrada antiga `Upaon, da imagem de boot` saiu: na imagem, ela repetia `Testar o Upaon`, e no sistema instalado ela é a `Upaon` do primeiro boot.

## 16.5 A volta sozinha

A variável UEFI `UpaonPartida` (fabricante `6f75a1e2-7a1b-4d3c-9e5f-5550414f4e01`, 20 bytes) guarda a última geração tentada, quantas vezes seguidas ela foi tentada sem confirmar, o número sorteado da última partida e a geração para onde voltar.

Uma partida só conta como confirmada quando o sistema chega ao fim do boot:

1. O `arranque` sorteia um número para cada partida e passa `partida=<número> geracao=<N>` para o núcleo.
2. O `farol` lê `/info/partida`. Se o `arranque` ligou outra geração que não a em uso, o `farol` passa a usar essa (escreve `sistema/geracao`) e avisa no diário: `o gerenciador de boot ligou a geração 4 (em uso era a 5); passei a usar a 4`.
3. Depois de ligar a geração, o `farol` escreve o número da partida em `/sistema/partida-ok` (um arquivo `.nova` e depois a troca de nome, para não ficar pela metade).
4. No boot seguinte, o `arranque` compara `partida-ok` com o número da variável. Se forem iguais, o boot anterior deu certo e as tentativas voltam a zero.

Se a geração em uso falhar três vezes seguidas (`MAXIMO_TENTATIVAS`), seja porque travou, deu pânico ou não montou o disco, o `arranque` escreve `Upaon: a geração N não ligou 3 vezes seguidas; voltando para a anterior` e liga a geração anterior. O `farol` então passa a usar essa. A geração quebrada continua no menu, marcada `(não ligou)`, para quem quiser tentar de novo pela mão.

## 16.6 Testes

O `cargo xtask testar` liga o Upaon sempre pelo `arranque`, nas duas arquiteturas. As variáveis UEFI agora continuam de uma partida para outra, como num aparelho de verdade (são copiadas do firmware uma vez por execução do `xtask`). O teste confere:

- o KASLR: o endereço do núcleo muda entre a partida 1 e a 2;
- que a geração 1, instalada no primeiro boot, leva o próprio núcleo (`upa geracoes` mostra um pacote a mais, o `nucleo`);
- a volta sozinha (partidas 3b e 3c). Na partida 3, o `upa atualizar` instala de um repositório de teste um núcleo 0.9.0 cuja primeira instrução foi trocada por um laço sem fim e assinada de novo, o que monta a geração 5. Nas três partidas seguintes, o `arranque` aceita a assinatura, liga a geração 5, e o Upaon nunca chega a `Upaon iniciado`. Na quarta, o `arranque` volta para a geração 4, o diário do `farol` mostra `passei a usar a 4`, e `upa geracoes` mostra a 4 em uso.

Para ver na mão, rode `cargo xtask rodar`. O menu aparece na tela e no console por três segundos.

## 16.7 Ficou para depois

- *Secure Boot*: assinar o próprio `arranque` (16.3).
- Sortear também o mapa direto da memória física (hoje fixo em `0xffff_8000_0000_0000`).
- Ler o disco de dados em outros sistemas de arquivos, quando o Upaon tiver um próprio.
- Mostrar o menu só quando uma tecla for apertada durante o boot, para ligar mais rápido. Hoje ele espera `espera` segundos.
- Nos aparelhos ARM sem UEFI completo, o `arranque` vai rodar por cima do U-Boot, que oferece UEFI.
