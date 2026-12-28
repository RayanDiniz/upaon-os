# 3. Aplicações e comandos do terminal

O Upaon começa com tudo pela linha de comando. Em qualquer edição, quem usa vê a interface gráfica; o terminal fica para desenvolvimento e manutenção, pela serial ou pelo programa `ponte` (como o `adb shell` do Android). Aqui estão os programas do sistema, o que cada um faz e em que etapa ele entra.

Regra dos nomes: tudo tem nome em português. Os comandos básicos também atendem pelo nome conhecido do Unix, como atalho: `lista` e `ls` rodam o mesmo comando (decidido em 25/12/2026; a lista está na seção 10.7). As tabelas da seção 3.3 usam os nomes do Unix para os comandos que ainda não existem; o nome em português de cada um é escolhido quando ele entrar. Todo comando aceita `--ajuda`, e `ajuda <comando>` mostra o manual dele.

## 3.1 Programas centrais

| Programa | O que é | Etapa |
|---|---|---|
| `farol` | Primeiro processo do sistema (PID 1). Monta os discos, liga os serviços de `/config/farol/`, reinicia serviço que cair e desliga tudo em ordem. | 4 |
| `login` | Pede usuário e senha e abre o shell da conta (existe desde a Etapa 7). | 7 |
| `mare` | O shell. Lê comandos, roda programas, liga a saída de um na entrada de outro e roda scripts. | 4 |
| `base` | Um binário só com os comandos básicos da seção 3.3. Cada comando é um link para ele, como no BusyBox. Isso economiza trabalho e espaço no começo. | 4 |
| `upa` | Gerenciador de pacotes (existe desde a Etapa 8). Detalhes no [documento de pacotes](04-pacotes.md). | 8 |
| `diario` | Guarda e mostra os registros de eventos do núcleo e dos serviços. | 4 |
| `vitral` | Compositor gráfico: junta as telas dos apps e manda para a tela (existe desde a Etapa 10). Desde a Etapa 12, é a área de trabalho, com janelas e barra de tarefas, e o `farol` a abre no boot com `vitral --sessao`, na tela de entrada. Detalhes no [documento de gráficos e toque](17-graficos-e-toque.md) e no [da área de trabalho](19-area-de-trabalho.md). | 10 |
| `entrada` | Transforma toque, botões e controle remoto em eventos comuns para os apps (existe desde a Etapa 10; quem roda é o `vitral`). | 10 |
| `calculadora` | A Calculadora ZinidTech, o primeiro app gráfico, com histórico das contas (existe desde a Etapa 10, como app de teste da `libtela`). | 10 |
| `som` | A saída de som: `som` mostra o controlador, `som teste` toca um tom e `som tocar` toca um WAV (existe desde a Etapa 12). Detalhes no [documento do som](20-som.md). | 12 |
| `terminal` | O shell `mare` numa janela da área de trabalho, aberto pelo menu Início (existe desde a Etapa 12). Detalhes no [documento da área de trabalho](19-area-de-trabalho.md). | 12 |
| `energia` | Bateria, suspensão, brilho e travas de acordado. | 13 |

## 3.2 O shell `mare`

O nome vem das marés de São Luís, das maiores do Brasil.

| Recurso | Exemplo |
|---|---|
| Rodar programas com argumentos | `lista -l /usuarios` |
| Canais entre programas | `ps \| grep mare` |
| Redirecionar saída e entrada | `ls > lista.txt`, `cat < lista.txt`, `diario >> log.txt` |
| Variáveis | `NOME=rayan`, `echo $NOME`, `CAMINHO` (lista de pastas de programas) |
| Rodar em segundo plano | `baixar arquivo &`, `tarefas`, `fg 1`, `bg 1` |
| Histórico e edição de linha | setas, `Ctrl+R` para buscar, `Tab` para completar nomes |
| Condições e repetição em scripts | `se`/`senao`/`fim`, `para x em ...`, `enquanto` (com `if`/`for`/`while` como sinônimos) |
| Comandos internos | `cd`, `exit`, `export`, `alias`, `historico`, `tarefas`, `fg`, `bg`, `fonte` (lê um script) |
| Configuração pessoal | `~/.marerc` |

Prompt padrão: `rayan@upaon:~$` para usuário comum e `raiz@upaon:/#` para o administrador, com cores.

Na Etapa 4 entraram os programas com argumentos e aspas, os canais, os redirecionamentos, o `&` e os internos `cd`, `exit` e `ajuda`, com o prompt `upaon:<pasta>$` (ainda não há usuários). O resto da tabela vem aos poucos; a situação de cada recurso fica na seção 10.6.

## 3.3 Comandos básicos (no binário `base`)

Os que já existem (Etapa 4) estão na seção 10.7. Os outros entram conforme forem precisando.

### Arquivos e pastas

| Comando | O que faz |
|---|---|
| `ls` | Lista arquivos de uma pasta (`-l` mostra dono, permissões e tamanho; `-a` mostra ocultos) |
| `cd` | Entra numa pasta (interno do shell) |
| `pwd` | Mostra a pasta atual |
| `mkdir` / `rmdir` | Cria / remove pasta vazia |
| `cp` / `mv` / `rm` | Copia / move ou renomeia / remove arquivos (`-r` para pastas) |
| `touch` | Cria um arquivo vazio ou atualiza a data |
| `ln` | Cria link (`-s` para link simbólico) |
| `cat` | Mostra o conteúdo de arquivos |
| `pag` | Mostra arquivos longos página por página (como o `less`) |
| `head` / `tail` | Primeiras / últimas linhas (`tail -f` acompanha um arquivo crescendo) |
| `stat` | Detalhes de um arquivo: tamanho, dono, permissões, datas |
| `find` | Procura arquivos por nome, tipo ou tamanho |
| `grep` | Procura texto dentro de arquivos |
| `wc` | Conta linhas, palavras e bytes |
| `sort` / `uniq` | Ordena linhas / remove repetidas |
| `diff` | Mostra a diferença entre dois arquivos |
| `chmod` / `chown` | Muda permissões / dono de um arquivo (já existem, como `permissoes` e `dono`, seção 13.4) |
| `du` / `df` | Espaço usado por pastas / espaço livre nos discos |
| `mount` / `umount` | Monta / desmonta um disco numa pasta (já existem, como `monta` e `desmonta`, seção 11.5) |
| `tar` | Junta e separa pacotes de arquivos |
| `sha256` | Calcula o hash de um arquivo, para conferir downloads |

### Processos

| Comando | O que faz |
|---|---|
| `ps` | Lista processos com PID, usuário, memória e estado |
| `top` | Mostra processos ao vivo, ordenados por uso de CPU |
| `kill` | Envia sinal para um processo (encerrar, parar, continuar) |
| `sleep` | Espera alguns segundos |
| `tempo` | Mede quanto tempo um comando levou |

### Sistema

| Comando | O que faz |
|---|---|
| `ver` | Versão do Upaon, do núcleo e da arquitetura (como o `uname -a`) |
| `uptime` | Há quanto tempo o sistema está ligado |
| `date` | Data e hora (e, como raiz, acerta o relógio) |
| `mem` | Memória total, usada e livre |
| `disp` | Lista os dispositivos encontrados na árvore de dispositivos e o driver de cada um |
| `echo` / `printf` | Escreve texto na saída |
| `env` | Mostra as variáveis de ambiente |
| `clear` | Limpa a tela |
| `ajuda` | Mostra a lista de comandos ou o manual de um comando |
| `desligar` / `reiniciar` / `suspender` | Desliga / reinicia / põe o aparelho para dormir (pede raiz) |

## 3.4 Ferramentas próprias do Upaon

### `upa` — pacotes (Etapa 8)

Desde a Etapa 8 existem `upa lista`, `disponiveis`, `instalar`, `remover`, `geracoes`, `voltar` e `verificar`, com um repositório local. Desde a Etapa 9 existem `upa atualizar` e `upa repositorio`, com o repositório também na internet, por HTTPS. Detalhes na [seção 14.4](14-pacotes-e-geracoes.md#144-o-upa) e no [documento de HTTPS e atualização](15-https-e-atualizacao.md).

| Comando | O que faz |
|---|---|
| `upa buscar <texto>` | Procura pacotes no índice dos repositórios |
| `upa info <pacote>` | Mostra versão, descrição, tamanho e dependências |
| `upa instalar <pacote>` | Baixa, confere a assinatura e instala com as dependências |
| `upa remover <pacote>` | Remove o pacote (e dependências que ninguém mais usa) |
| `upa atualizar` | Baixa o índice novo e atualiza tudo que tiver versão nova |
| `upa lista` | Lista os pacotes instalados |
| `upa geracoes` | Lista as gerações do sistema com data e o que mudou |
| `upa voltar [n]` | Volta para a geração anterior, ou para a geração `n` |
| `upa verificar` | Confere se os arquivos instalados batem com os hashes dos pacotes |
| `upa limpar` | Apaga gerações antigas e o cache de downloads |

### `farol` — serviços (Etapa 4)

| Comando | O que faz |
|---|---|
| `farol lista` | Serviços configurados (já existe) |
| `farol estado` | Estado de cada serviço (já existe); com um serviço, PID, há quanto tempo roda e as últimas linhas do diário |
| `farol iniciar <serviço>` / `farol parar <serviço>` | Liga / desliga um serviço agora |
| `farol ativar <serviço>` / `farol desativar <serviço>` | Liga / não liga o serviço quando o sistema inicia |

Cada serviço é um arquivo TOML simples em `/config/farol/`. Na Etapa 4 ele tem `descricao`, `programa` e `reiniciar` (seção 10.5); o usuário que roda e as dependências vêm depois.

### `diario` — registros (Etapa 4)

| Comando | O que faz |
|---|---|
| `diario` | Mostra os registros do núcleo e de cada serviço (já existe) |
| `diario -s <serviço>` | Só de um serviço; `diario -s nucleo` é só o do núcleo, como o `dmesg` (já existe) |
| `diario -n <linhas>` | Só as últimas linhas de cada um (já existe) |
| `diario -f` | Acompanha ao vivo |

### `contas` — usuários e grupos (Etapa 7)

Existem desde a Etapa 7; `quem` está no `base`, com os atalhos `whoami` e `id`. Detalhes na [seção 13.4](13-usuarios.md#134-os-programas).

| Comando | O que faz |
|---|---|
| `contas criar <nome>` | Cria usuário com pasta pessoal |
| `contas remover <nome>` | Remove o usuário (pergunta se apaga a pasta) |
| `contas grupo <grupo> <nome>` | Põe o usuário num grupo |
| `contas lista` | Lista usuários e grupos |
| `senha` | Troca a própria senha (ou de outro usuário, como raiz) |
| `quem` | Mostra o usuário atual e os grupos (como `whoami` e `id`) |
| `elevar <comando>` | Roda um comando como raiz, se `/config/elevar.toml` permitir (como o `sudo`) |

### `rede` e companhia (Etapa 6)

Existem desde a Etapa 6, no `base`, menos a `muralha`. Detalhes na [seção 12.6](12-rede.md#126-comandos).

| Comando | O que faz |
|---|---|
| `rede` | Mostra interfaces, endereços IP e rota padrão |
| `rede dhcp <interface>` | Pede endereço automático |
| `rede fixo <interface> <ip/máscara> <gateway> [dns]` | Define endereço fixo |
| `rede desliga <interface>` | Tira o endereço |
| `ping [-c vezes] <endereço>` | Testa se outra máquina responde |
| `dns <nome>` | Descobre o IP de um nome |
| `baixar <url> [arquivo]` | Baixa um arquivo por HTTP ou HTTPS (desde a Etapa 9) |
| `conexoes` | Lista conexões abertas e portas em escuta |
| `muralha` | Firewall: regras de entrada e saída por porta e endereço (depois da Etapa 9) |

### `editar` — editor de texto (Etapa 5)

Editor de tela cheia simples, no estilo do nano: abre, edita, salva (`Ctrl+S`), procura (`Ctrl+F`) e sai (`Ctrl+Q`). Com a barra de atalhos sempre visível embaixo. Já existe desde a Etapa 5 (seção 11.7).

### Aparelho (Etapas 10 a 13)

| Comando | O que faz |
|---|---|
| `tela` | Mostra resolução e brilho; `tela brilho 70` ajusta |
| `bateria` | Carga, estado do carregador e temperatura (celular) |
| `eventos` | Mostra ao vivo os eventos de toque, botões e controle remoto, para testar drivers |
| `apps` | Lista os apps instalados e as permissões de cada um; `apps permissao <app> camera nao` tira uma permissão |
| `edicao` | Mostra a edição em uso (movel, tv, desktop, tablet ou relogio) |
| `usb` (`lsusb`) | Lista os aparelhos USB ligados: a porta (a do controlador e a de cada hub, como `2.1`), a velocidade, o id (fabricante:produto) e o que cada um é. Já existe (Etapa 12c) |

### `ponte` (no computador de desenvolvimento)

O `ponte shell` existe desde a Etapa 6 (`cargo ponte shell`; no aparelho, quem atende é o serviço `cais`). Os outros vêm depois. Detalhes na [seção 12.7](12-rede.md#127-o-ponte-shell-e-o-cais).

| Comando | O que faz |
|---|---|
| `ponte shell [endereço]` | Abre o shell `mare` do aparelho |
| `ponte enviar <arquivo> <destino>` / `ponte receber` | Copia arquivos para o aparelho e de volta |
| `ponte instalar <pacote.upa>` | Instala um pacote no aparelho |
| `ponte diario` | Mostra o diário do aparelho ao vivo |

## 3.5 Monitor do núcleo (Etapas 1 a 3)

Antes do shell, o próprio núcleo mostrava um prompt `upaon>` com poucos comandos: `ajuda`, `ver`, `mem`, `testes`, `tempo`, `eco`, `limpar`, `reiniciar`, `desligar` e `erro`. Ele serve para provar que tela, teclado, interrupções e memória funcionam. Desde a Etapa 3 ele também roda programas em modo usuário:

| Comando | O que faz |
|---|---|
| `programas` | Lista os programas do initrd |
| `rodar <programa>...` | Roda os programas ao mesmo tempo e espera todos terminarem; Ctrl+C encerra |
| `processos` | Lista os processos e o estado de cada um |

Desde a Etapa 4 quem abre o prompt é o `mare`. O monitor só aparece na entrada "Monitor do núcleo (testes)" do menu de boot, ou se o sistema não achar o `farol`. Os testes automáticos do núcleo usam essa entrada.
