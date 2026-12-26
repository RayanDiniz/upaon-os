# 13. Usuários e permissões

Desde a Etapa 7, o Upaon tem contas com senha. Quem liga o aparelho, ou abre o `ponte shell`, entra com usuário e senha; cada arquivo tem dono, grupo e permissões; e uma conta comum só faz como raiz o que `/config/elevar.toml` deixa, pelo `elevar`. Este documento descreve as contas, as permissões no núcleo, o `login`, o `elevar` e as proteções do processador. A ideia geral está na [seção 5.3 de segurança](05-seguranca.md#53-usuários-e-permissões).

## 13.1 Contas

As contas ficam em três arquivos de `/config`, lidos pela `libcontas` (`libs/libcontas`):

```toml
# /config/contas.toml (todos leem): nome = "uid grupos pasta"
raiz = "0 raiz /raiz"
upaon = "1000 upaon,admin /usuarios/upaon"
grupo.raiz = "0"
grupo.admin = "10"
grupo.upaon = "1000"
```

- O primeiro grupo de cada conta é o principal; os outros são extras. As contas de pessoas começam no número 1000.
- `/config/senhas` só a raiz lê (permissões `rw-------`). Cada linha tem o hash **Argon2id** da senha (8 MiB de memória, 2 passadas, sal de 16 bytes sorteado), no formato PHC: `$argon2id$v=19$m=8192,t=2,p=1$<sal>$<hash>`. Uma conta com `"!"` não entra pelo `login`: é o caso da raiz, porque quem é do grupo `admin` usa o `elevar`.
- `/config/elevar.toml` diz quem pode usar o `elevar` (seção 13.4).

**A conta de teste.** As imagens de desenvolvimento vêm com a conta `upaon`, senha `upaon`, no grupo `admin`. Enquanto essa senha não muda, o `login` mostra um aviso na tela. Troque com `senha`.

**As contas ficam no disco desde a Etapa 8.** Na Etapa 7, o `/config` vinha do initrd a cada boot, e o que `contas` e `senha` mudavam valia até desligar. Agora o `farol` copia o `/config` para o disco no primeiro boot e liga a cópia em `/config` ([seção 14.1](14-pacotes-e-geracoes.md#141-o-disco-do-sistema)).

## 13.2 Permissões no núcleo

- Cada processo tem um **usuário** (quem abriu a sessão), um **usuário efetivo** (com quem as permissões são conferidas), um grupo principal e até 16 grupos extras. Um processo novo herda do pai. O núcleo, o `farol` e os serviços dele são da raiz.
- Cada arquivo e pasta tem dono, grupo e permissões, como no Unix: ler, escrever e executar, para o dono, o grupo e os outros. Na memória (`ramfs`), o núcleo guarda isso em cada nó; no `ext2`, nos campos do inode; os programas do initrd levam o que o `tar` diz; o `/info` é só para ler, e `/disp/console` e `/disp/nulo` todos usam.
- A VFS confere tudo com o usuário efetivo do processo:

| Para | Precisa de |
|---|---|
| Passar por uma pasta do caminho | executar em cada pasta |
| Ler ou escrever num arquivo | ler ou escrever no arquivo |
| Listar uma pasta | ler na pasta |
| Criar, apagar ou renomear | escrever e executar na pasta que contém |
| Rodar um programa | executar no arquivo |
| `mudar_permissoes` (chmod) | ser o dono, ou a raiz |
| `mudar_dono` (chown), `montar`, `desmontar`, `configurar_rede`, `trocar_usuario`, escutar porta abaixo de 1024 | ser a raiz |
| `desligar` e `reiniciar` | ser a raiz ou do grupo `admin` |
| `matar` | ser a raiz, ou o processo ser do mesmo usuário |

- A raiz pode tudo, menos executar um arquivo que não tem nenhum bit de execução.
- Quem cria um arquivo ou uma pasta vira o dono (arquivos `rw-r--r--`, pastas `rwxr-xr-x`). As pastas pessoais são só do dono (`rwx------`). `/sistema` é da raiz e o initrd é só leitura; `/temp` todos escrevem; `/config/senhas` só a raiz lê.
- **Rodar como dono.** Um programa da raiz com a marca `COMO_DONO` (o bit 0o4000, o "setuid" do Unix) roda com o usuário efetivo raiz, mas o usuário continua o de quem chamou. Só o `elevar` e o `senha` têm a marca. Mudar o dono de um arquivo tira a marca.
- O erro de quem não pode é `SEM_PERMISSAO` (-21): os comandos mostram "sem permissão".

## 13.3 Chamadas de sistema

| Número | Chamada | O que faz |
|---|---|---|
| 11 | `info_arquivo(caminho, tamanho, info)` | O `InfoArquivo` ganhou `modo`, `dono` e `grupo`. |
| 28 | `modo_console(modo, descritor)` | Ganhou o modo 2, sem eco (para senhas), e o descritor: fora do console (no `ponte shell`), dá `NAO_SUPORTADO` e não muda nada. |
| 35 | `quem_sou(destino)` | Escreve uma `Identidade`: usuário, usuário efetivo, grupo e grupos extras. |
| 36 | `trocar_usuario(uid, gid, grupos, quantos)` | O processo passa a ser de outro usuário. Só a raiz; quem troca não volta a ser raiz. |
| 37 | `mudar_permissoes(caminho, tamanho, modo)` | `chmod`. |
| 38 | `mudar_dono(caminho, tamanho, uid, gid)` | `chown`; `u32::MAX` deixa como está. |
| 39 | `aleatorio(endereco, tamanho)` | Bytes sorteados pelo ChaCha20 do núcleo, alimentado pelo virtio-rng; desde a Etapa 9 servem para chaves de criptografia ([seção 15.2](15-https-e-atualizacao.md#152-números-sorteados)). |

Na `libupaon`: `usuario::quem_sou`, `usuario::trocar`, `usuario::aleatorio`, `arquivos::mudar_permissoes`, `arquivos::mudar_dono`, `arquivos::sem_eco` e `ler_linha`.

## 13.4 Os programas

| Programa | O que faz |
|---|---|
| `login` | Pede usuário e senha, cria a pasta pessoal na primeira entrada, troca o usuário do processo para o da conta e roda o `mare`. Cada senha errada faz esperar o dobro da anterior (1, 2, 4... até 30 segundos), e a tela diz sempre "Usuário ou senha errados.", sem contar o que estava errado. Entradas e falhas vão para `diario -s login`. |
| `elevar <comando>` | Roda um comando como raiz, como o `sudo`. Confere `/config/elevar.toml`, pede a senha da própria pessoa e lembra por 5 minutos. Cada uso e cada recusa vão para `diario -s elevar`. |
| `senha [conta]` | Troca a própria senha (pede a atual). A de outra conta, só como raiz: `elevar senha maria`. |
| `contas` | `contas` lista; `contas criar <nome>` (pede a senha da conta nova), `contas remover <nome>` (pergunta se apaga a pasta) e `contas grupo <grupo> <nome>` precisam do `elevar`. |
| `quem` (`whoami`, `id`) | O usuário e os grupos; no `elevar`, mostra o usuário efetivo também. |
| `permissoes` (`chmod`) | `permissoes 640 arquivo`, ou `+x` e `-x`. |
| `dono` (`chown`) | `dono maria arquivo` ou `dono maria:admin arquivo`. Só a raiz. |

O `lista -l` mostra as permissões, o dono e o grupo; o `procs`, o usuário de cada processo; e o `copia` leva as permissões junto (sem a marca `COMO_DONO`), então um programa copiado continua executável.

```toml
# /config/elevar.toml
#   usuario.<conta> = "comandos"   ou   grupo.<grupo> = "comandos"
# "todos" deixa qualquer comando; senão, os nomes separados por espaço.
grupo.admin = "todos"
usuario.maria = "desligar reiniciar"
```

No console, quem roda o `login` é o `farol` (o serviço `console`); quando o shell sai, o `farol` abre outro `login`. No `ponte shell`, quem roda é o `cais`. Para a senha não aparecer, o `login`, o `elevar`, o `senha` e o `contas` usam o modo sem eco do console; fora do console, mandam ao `ponte` as marcas `ESC ] upaon;eco=0 BEL` e `ESC ] upaon;eco=1 BEL`, e o `ponte` desliga o eco do terminal do computador (seção 12.7).

## 13.5 Proteções do processador

O núcleo liga no boot o que o processador oferece e mostra o que ligou: `Proteções do núcleo: W^X (NX), SMEP, SMAP` no x86_64 e `Proteções do núcleo: W^X (UXN/PXN), PAN` no ARM64.

- **W^X**: nenhuma página é de escrita e de execução ao mesmo tempo, no núcleo e nos programas (bit NX no x86_64; UXN e PXN no ARM, com PXN em toda página de programa). Um programa com um pedaço de escrita e execução é recusado.
- **SMEP** (x86_64): o núcleo não executa código de página de programa.
- **SMAP** (x86_64) e **PAN** (ARMv8.1): o núcleo não lê nem escreve página de programa pelo endereço do programa. O Upaon já copiava os dados dos programas pelo mapa direto da memória física, então nada mudou no caminho das chamadas de sistema.

No QEMU, o `xtask` usa processadores que têm essas proteções: `qemu64,+smep,+smap` no x86_64 e o Cortex-A76 no ARM64 (o Cortex-A72 de antes não tem PAN). Num processador sem alguma delas, o núcleo liga as outras e segue.

**Endereços sorteados (ASLR e KASLR), desde a Etapa 9.** Quem quer tomar conta de um programa por um erro de memória precisa saber onde estão o código e os dados. Por isso nada fica num endereço fixo:

- **Programas (ASLR).** Os programas são compilados como PIE (`relocation-model=pie`; no aarch64 também `-pie` e `-z notext` no linker, porque a biblioteca padrão desse alvo vem sem PIC). A cada execução, o núcleo soma ao programa um deslocamento sorteado de até 64 GiB, em páginas inteiras (24 bits de sorte), e aplica as relocações `RELATIVE` de `.rela.dyn` pelo mapa direto, antes de o programa rodar. O que as relocações mudam (`.data.rel.ro`, `.got`) fica numa parte só de leitura. O topo da pilha (até 256 MiB abaixo do topo) e o começo da memória de `mapear` (até 1 TiB acima) também são sorteados. Os números vêm do sorteio do núcleo (seção 15.2).
- **Núcleo (KASLR).** O núcleo também é PIE, e o Limine (`kaslr: yes`) escolhe um endereço sorteado na metade alta a cada boot e aplica as relocações antes de pular para ele. O núcleo já usava os símbolos e o endereço que o Limine informa, então nada mais mudou. O endereço aparece no boot: `Núcleo em 0xffffffff...`.
- **Testes.** Um teste do núcleo carrega o `ola` três vezes e confere que ele vai para lugares diferentes. O `cargo xtask testar` confere que o núcleo fica em endereços diferentes na partida 1 e na partida 2.
- **Ficou para depois:** sortear o mapa direto da memória física (`randomise_hhdm_base` do Limine), que hoje precisa caber antes da janela do heap do núcleo; e o KASLR no gerenciador de boot próprio. (Feito: o `arranque` sorteia o endereço do núcleo como o Limine fazia; ver a [seção 16.2](16-gerenciador-de-boot.md#162-do-firmware-ao-núcleo).)

## 13.6 Testes

O marco da Etapa 7 está nas partidas 1 e 3 do `cargo xtask testar`:

- Na partida 1, a conta `upaon` entra pelo `login` do console. `quem` mostra os grupos; `mostra /config/senhas`, `novo /sistema/teste`, `novo /sistema/atual/bin/teste` e `fecha 1` dão "sem permissão"; a pasta pessoal aparece como `rwx------ upaon`. Com o `elevar`, a mesma conta lê `/config/senhas`; o segundo `elevar` não pede a senha, e o `diario -s elevar` mostra os dois usos. O `exit` faz o `farol` abrir outro `login`.
- Na partida 2, o dono muda as permissões de um arquivo dele no disco, e o `lista -l` mostra.
- Na partida 3, a rede só muda com o `elevar`. A conta `upaon` cria a conta `maria` com `elevar contas criar maria`, e o `ponte shell` entra como `maria`: a senha errada é recusada, `quem` mostra a conta, `/config/senhas` dá "sem permissão" e o `elevar` diz que `maria` não pode.

## 13.7 Ficou para depois

- Contas próprias para os serviços do `farol` (hoje todos são da raiz) e capacidades, para dar a um programa só o poder que ele precisa.
- O `ponte shell` sem criptografia: a senha passa aberta pela rede. Dentro do QEMU ela não sai do computador; para aparelhos de verdade, entra TLS na Etapa 9.
- O bit "sticky" do `/temp` (cada um apagar só o que é seu), permissões padrão por conta (`umask`), e o nome da conta no prompt do `mare`.
- PAC e BTI no ARM. Os endereços aleatórios (ASLR e KASLR) chegaram na Etapa 9 (seção 13.5).
