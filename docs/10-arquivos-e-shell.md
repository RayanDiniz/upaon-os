# 10. Arquivos em memória, o farol e o shell

Desde a Etapa 4, quem conversa com a pessoa não é mais o núcleo: o núcleo inicia o `farol` (processo 1), o `farol` abre o shell `mare` no console, e os comandos são programas. Este documento descreve os arquivos em memória, os descritores, os canais, as chamadas de sistema novas e os programas desta etapa. Os números ficam em [`libs/abi`](../libs/abi/src/lib.rs), como as chamadas do [documento de processos](09-processos.md).

## 10.1 Do boot ao prompt

1. O Limine carrega o núcleo e o `initrd.tar` (seção 9.1).
2. O núcleo copia para os arquivos em memória o que o initrd traz em `raiz/` (por exemplo, `/config/farol/console.toml`) e cria as pastas do sistema (seção 2.2).
3. O núcleo cria o processo 1 com `/sistema/atual/bin/farol`, com a entrada, a saída e os erros apontando para `/disp/console`. A partir daí o núcleo só roda quando ninguém mais tem o que fazer (o "ocioso").
4. Desde a Etapa 8, o `farol` monta o disco de dados em `/disco`, liga as pastas dele e a geração do sistema em uso em `/sistema/atual`; num disco novo, instala antes os pacotes essenciais (seção 14.1).
5. O `farol` lê os serviços de `/config/farol/*.toml` e inicia cada um: o `console`, que desde a Etapa 7 é o `login` (que abre o `mare` da conta), e, desde a Etapa 6, o `cais`, que recebe o `ponte shell`.
6. O `mare` mostra o prompt `upaon:/$` e espera comandos.

O menu de boot tem uma entrada "Monitor do núcleo (testes)" (até a Etapa 9, a segunda entrada do menu do Limine), que passa `monitor` na linha de comando do núcleo. Com ela, o núcleo abre o monitor antigo (seção 3.5) em vez do `farol`. O monitor também aparece se o `farol` não existir no initrd. Os testes do núcleo e da tela de erro usam essa entrada.

## 10.2 Arquivos em memória

O núcleo tem um sistema de arquivos virtual (`nucleo/src/arquivos/`): um caminho é entregue ao sistema de arquivos montado na pasta mais longa que combina com ele.

| Pasta | Sistema | O que tem |
|---|---|---|
| `/` | `ramfs` | Arquivos e pastas na memória do núcleo. Tudo some ao desligar; o disco chega na Etapa 5. |
| `/sistema/atual/bin` | `tarfs` | Os programas do initrd, só para ler. Os comandos do `base` são links para ele. |
| `/info` | `infofs` | Informações geradas na hora: `nucleo` (versão), `memoria`, `tempo`, `diario` (mensagens do núcleo), `processos/<pid>/{nome,estado,pai,usuario}` e, desde a Etapa 5, `discos`, `montagens` e `console`; desde a Etapa 6, `rede` e `conexoes`. Só para ler. |
| `/disp` | dispositivos | `console` (tela, teclado e serial) e `nulo` (descarta o que se escreve e lê sempre o fim). |

Desde a Etapa 5, discos com `ext2` são montados em qualquer pasta (o `farol` monta o disco de dados em `/usuarios`), e o caminho vai para o disco montado na pasta mais longa que combina com ele. Detalhes no [documento de disco e editor](11-disco-e-editor.md).

As pastas do sistema (`/config`, `/estado`, `/temp`, `/usuarios`, `/raiz`, `/sistema` e os pontos de montagem) não podem ser removidas. Ainda não há donos nem permissões: isso é da Etapa 7.

Caminhos podem ser relativos à pasta atual do processo, e `.` e `..` funcionam. Um caminho tem no máximo 1024 bytes.

## 10.3 Descritores e canais

Cada processo tem uma tabela de descritores (até 256). Um descritor aponta para algo aberto: um arquivo do `ramfs` (com a posição de leitura e escrita), um arquivo só de leitura, uma pasta, o console, o `nulo` ou uma ponta de canal. Dois processos podem apontar para a mesma coisa aberta, e ela só fecha quando o último descritor fecha.

Todo processo nasce com três descritores: 0 (entrada), 1 (saída) e 2 (erros). O `criar_processo` diz quais descritores de quem cria viram esses três no processo novo; o resto não passa adiante.

Um canal (pipe) tem uma fila de 4 KiB e duas pontas:

- ler de um canal vazio espera chegar algo; se ninguém mais pode escrever, a leitura devolve 0 (o fim);
- escrever num canal cheio espera abrir espaço; se ninguém mais pode ler, a escrita dá `CANAL_FECHADO`.

O console funciona por linhas: o núcleo mostra o que se digita, apaga com Backspace (uma letra inteira, mesmo com acento) e só entrega a linha depois do Enter. Ctrl+D numa linha vazia é o fim da entrada.

Quem espera (uma linha do console, um canal ou um filho terminar) fica no estado "esperando" e não gasta processador. Um processo encerrado enquanto esperava tem os descritores fechados na hora, então quem lia do canal dele vê o fim.

## 10.4 Chamadas de sistema novas

Como chamar está na seção 9.4. Caminhos e textos vão como endereço e tamanho, em UTF-8.

| Número | Chamada | O que faz |
|---|---|---|
| 7 | `abrir(caminho, tamanho, modo)` | Abre e devolve o descritor. `modo` junta `LER`, `ESCREVER`, `CRIAR`, `TRUNCAR` e `ACRESCENTAR`. |
| 8 | `ler(descritor, endereco, tamanho)` | Lê até `tamanho` bytes. Devolve quantos leu; 0 é o fim. |
| 9 | `fechar(descritor)` | |
| 10 | `posicionar(descritor, deslocamento, de_onde)` | Muda a posição num arquivo (0 = início, 1 = atual, 2 = fim). |
| 11 | `info_arquivo(caminho, tamanho, info)` | Tipo e tamanho. |
| 12 | `listar_pasta(caminho, tamanho, endereco, tamanho)` | Cada entrada é um byte de tipo (`a` arquivo, `p` pasta, `d` dispositivo), o nome e um byte zero. |
| 13 | `criar_pasta(caminho, tamanho)` | |
| 14 | `remover(caminho, tamanho)` | Arquivo ou pasta vazia. |
| 15 | `renomear(de, tamanho, para, tamanho)` | Dentro do mesmo sistema de arquivos. |
| 16 | `criar_processo(caminho, tamanho, argumentos, tamanho, descritores)` | Roda um programa num processo filho. Os argumentos vão separados por bytes zero; `descritores` são três `i64` (-1 = o mesmo número). Devolve o pid. Desde a Etapa 12, `criar_como` (47) faz o mesmo com outro usuário, só para a raiz ([documento 19](19-area-de-trabalho.md#193-a-tela-de-entrada-e-a-sessão)). |
| 17 | `esperar(pid, resultado, sem_bloquear)` | Espera um filho terminar (0 = qualquer um) e recolhe. Devolve o pid e escreve o código de saída; um processo encerrado tem código -1. |
| 18 | `matar(pid)` | Encerra um processo. Não vale para o 0 (núcleo) nem para o 1 (`farol`). |
| 19 | `criar_canal(descritores)` | Escreve dois `i64`: a ponta de leitura e a de escrita. |
| 20 | `duplicar(de, para)` | Faz `para` apontar para o mesmo que `de`. |
| 21 | `mudar_pasta(caminho, tamanho)` | |
| 22 | `pasta_atual(endereco, tamanho)` | |
| 23 | `mapear(tamanho)` | Memória nova e zerada para o processo, de `0x1000_0000_0000` em diante. A `libupaon` usa para o heap (`Vec`, `String`). |
| 24 | `desligar()` | |
| 25 | `reiniciar()` | |
| 26 a 28 | `montar`, `desmontar` e `modo_console` | Ver a seção 11.5 e a 11.7. |
| 29 a 34 | `configurar_rede`, `conectar`, `escutar`, `aceitar`, `ping` e `resolver` | Ver a seção 12.5. |
| 35 a 39 | `quem_sou`, `trocar_usuario`, `mudar_permissoes`, `mudar_dono` e `aleatorio` | Ver a seção 13.3. |
| 40 | `ligar` (outro nome para o mesmo arquivo, no mesmo disco) | Ver a seção 14.2. |

Erros novos: `NAO_ENCONTRADO` (-4), `JA_EXISTE` (-5), `NAO_E_PASTA` (-6), `E_PASTA` (-7), `PASTA_NAO_VAZIA` (-8), `SO_LEITURA` (-9), `ESPACO_PEQUENO` (-10), `CANAL_FECHADO` (-11), `PROCESSO_INVALIDO` (-12), `NAO_EXECUTAVEL` (-13), `SEM_MEMORIA` (-14) e `ARGUMENTO_INVALIDO` (-15). Desde a Etapa 5, também `NAO_SUPORTADO` (-16) e `SEM_ESPACO` (-17, disco cheio); desde a Etapa 6, `SEM_REDE` (-18), `RECUSADO` (-19) e `TEMPO_ESGOTADO` (-20); desde a Etapa 7, `SEM_PERMISSAO` (-21).

Na entrada de um programa, o núcleo passa o endereço e o tamanho dos argumentos (`x0` e `x1` no ARM, `rdi` e `rsi` no x86_64). Os argumentos ficam no topo da pilha do programa. A `libupaon` guarda os dois e entrega com `argumentos()`.

Quando um filho termina, os filhos dele passam a ser filhos do `farol`, que os recolhe. Por que um processo foi encerrado (memória que não é dele, `fecha`) fica no diário do núcleo: `diario -s nucleo`.

## 10.5 O `farol`

O `farol` só faz o trabalho de PID 1 quando é o processo 1. Rodado pelo shell, ele mostra informações.

Um serviço é um arquivo em `/config/farol/`, num pedaço pequeno do TOML (linhas `chave = "valor"` e comentários com `#`):

```toml
descricao = "Shell mare no console"
programa = "/sistema/atual/bin/mare"
reiniciar = "sempre"   # ou "se-falhar" ou "nunca"
```

- O nome do serviço é o nome do arquivo sem `.toml`. `programa` pode ter argumentos separados por espaço.
- Um serviço que termina é reiniciado conforme `reiniciar`. Se reiniciar 5 vezes em 10 segundos, o `farol` desiste dele e avisa na tela.
- O que o `farol` faz vai para `/estado/diario/farol.log`, e o estado de cada serviço para `/estado/servicos/<serviço>`.
- `farol lista` mostra os serviços configurados; `farol estado` mostra como cada um está.

Ficou para depois: `farol iniciar`, `parar`, `ativar` e `desativar`, dependências entre serviços, o usuário de cada serviço (hoje todos são da raiz) e desligar os serviços em ordem.

## 10.6 O shell `mare`

| Recurso | Exemplo |
|---|---|
| Rodar programas com argumentos | `lista -l /sistema/atual/bin` |
| Procurar o programa no `CAMINHO` | `lista` roda `/sistema/atual/bin/lista`; um nome com `/` é o caminho direto |
| Aspas | `echo "duas palavras"`, `echo 'com "aspas" dentro'` |
| Canais | `procs \| busca mare \| conta -l` |
| Redirecionar | `lista > nomes`, `diz mais >> nomes`, `conta < nomes` |
| Rodar ao fundo | `espera 30 &` mostra `[pid] espera` e avisa quando termina |
| Internos | `cd`, `exit [código]`, `ajuda` |

Quando o `mare` sai (`exit` ou Ctrl+D), o `login` termina junto e o `farol` abre outro `login`.

Ficou para depois: variáveis e `export`, histórico e edição de linha, `Tab`, `tarefas`/`fg`/`bg`, scripts com `se`/`para`/`enquanto`, `~/.marerc`, e Ctrl+C para encerrar o programa que está rodando (precisa de sinais no núcleo).

## 10.7 Comandos

O `base` é um binário só com os comandos básicos, como o BusyBox: cada comando é um link para ele em `/sistema/atual/bin`, e o nome com que ele foi chamado diz o que fazer. Os comandos têm nome em português, e o nome do Unix de cada um também funciona, como atalho: `lista` e `ls` rodam o mesmo comando. As listas ficam nas tabelas `COMANDOS` e `ATALHOS` de [`sistema/base/src/main.rs`](../sistema/base/src/main.rs), e o `xtask` cria um link para cada nome delas.

| Comando | Atalho | O que faz |
|---|---|---|
| `lista` | `ls` | Lista uma pasta (`-l`: tipo e tamanho; `-a`: ocultos) |
| `mostra` | `cat` | Mostra arquivos (ou a entrada) |
| `onde` | `pwd` | Mostra a pasta atual |
| `pasta` | `mkdir` | Cria pastas (`-p`: com as pastas do caminho) |
| `tirapasta` | `rmdir` | Remove pastas vazias |
| `novo` | `touch` | Cria um arquivo vazio |
| `apaga` | `rm` | Remove arquivos (`-r`: pastas também) |
| `copia` | `cp` | Copia um arquivo |
| `move` | `mv` | Move ou renomeia |
| `diz` | `echo` | Escreve o texto |
| `busca` | `grep` | Linhas com um texto (`-v`: sem; `-i`: sem diferença de maiúsculas) |
| `conta` | `wc` | Linhas, palavras e bytes (`-l`, `-w`, `-c`) |
| `inicio` | `head` | Primeiras linhas (`-n N`) |
| `fim` | `tail` | Últimas linhas (`-n N`) |
| `procs` | `ps` | Lista os processos |
| `fecha` | `kill` | Encerra processos pelo número |
| `espera` | `sleep` | Espera alguns segundos |
| `ligado` | `uptime` | Há quanto tempo está ligado |
| `limpa` | `clear` | Limpa a tela |
| `monta` | `mount` | Monta um disco numa pasta; sem nada, mostra os montados (Etapa 5) |
| `desmonta` | `umount` | Desmonta o disco de uma pasta (Etapa 5) |
| `discos` | `lsblk` | Lista os discos (Etapa 5) |
| `usb` | `lsusb` | Lista os aparelhos USB, de `/info/usb` (Etapa 12c) |
| `rede` | `ifconfig` | Interfaces de rede; `rede dhcp`, `fixo` e `desliga` (Etapa 6, seção 12.6) |
| `ping` | | Testa se outra máquina responde (Etapa 6) |
| `dns` | `nslookup` | Descobre o IPv4 de um nome (Etapa 6) |
| `baixar` | `wget` | Baixa um arquivo por HTTP (Etapa 6) |
| `conexoes` | `netstat` | Conexões TCP e portas em escuta (Etapa 6) |
| `quem` | `whoami`, `id` | O usuário e os grupos (Etapa 7, seção 13.4) |
| `permissoes` | `chmod` | Muda as permissões (Etapa 7) |
| `dono` | `chown` | Muda o dono, só a raiz (Etapa 7) |
| `ver`, `mem`, `desligar`, `reiniciar`, `ajuda` | | Já em português, sem atalho |

Programas à parte: `farol`, `mare`, `editar` (seção 11.7), `cais` (o serviço do `ponte shell`, seção 12.7), `login`, `elevar`, `senha` e `contas` (seção 13.4), `upa` (seção 14.4), `diario` (`diario`, `diario -s farol`, `diario -s nucleo`, `diario -n 20`) e os da Etapa 3 (`ola`, `contar`, `provas`).

## 10.8 Testes

O `cargo xtask testar` liga cada arquitetura seis vezes (a segunda, do disco, está na seção 11.4, e a terceira, da rede, na 12.8; o que as três conferem de usuários está na 13.6). Na primeira, entra pelo `login` com a conta de teste e, com o `farol` e o `mare`, digita pela serial, misturando os nomes em português e os do Unix: `diz` com aspas, `lista`, `ps` (o `farol` como processo 1), `procs | busca mare | conta -l` e `ps | grep mare | wc -l`, gravar e acrescentar num arquivo e ler de volta com `<` e com canal, `espera 60 &` seguido de `fecha`, `farol estado`, `exit` (o `farol` precisa abrir outro `login`), `diario -s farol` e `desligar`. As três últimas usam o monitor: os testes do núcleo e os programas da Etapa 3, e as duas telas de erro.
