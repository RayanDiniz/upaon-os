# 11. Disco, ext2 e o editor

Desde a Etapa 5, o Upaon guarda arquivos num disco: o que se grava em `/usuarios` continua lá depois de desligar. Desde a Etapa 8, o disco é montado em `/disco`, e `/usuarios` é uma pasta dele ligada no lugar de sempre, junto com `/config`, `/pacotes` e `/sistema` ([documento de pacotes e gerações](14-pacotes-e-geracoes.md)). Este documento descreve o caminho do disco até o arquivo (PCI, virtio, a camada de armazenamento e o `ext2`), como os discos são montados e o editor `editar`.

## 11.1 Do disco ao arquivo

```
editar / mostra / lista          programas
        │  abrir, ler, escrever
VFS (arquivos/mod.rs)            "/usuarios/nota.txt" → disco montado em /usuarios
        │
ext2 (arquivos/ext2.rs)          pastas, inodes, blocos
        │  ler e escrever setores
armazenamento (hal/)             disco0, disco1...
        │
virtio-blk (drivers/)            pedidos na fila virtio
        │
PCI (drivers/pci.rs, arq/*/pci.rs)
```

## 11.2 PCI e virtio

- **PCI.** No x86_64, o espaço de configuração é lido pelas portas `0xCF8` e `0xCFC`. No ARM, pelo ECAM que a árvore de dispositivos descreve (`pci-host-ecam-generic`). Por enquanto só o barramento 0, onde o QEMU põe os dispositivos, e o Upaon usa os endereços que o firmware (UEFI) já deu às janelas de memória. No ARM, o Upaon supõe que o endereço PCI de uma janela é o mesmo do processador, como no QEMU `virt`.
- **virtio 1.0.** O driver acha as capacidades virtio da função PCI (configuração comum, aviso e configuração do dispositivo), combina os recursos (exige o virtio 1.0) e prepara as filas, uma página para cada parte.
- **Sem interrupções, por enquanto.** O driver avisa o dispositivo e espera a resposta conferindo a fila. É simples e basta para um disco no QEMU. A placa de rede da Etapa 6 também ficou sem interrupções: ela é conferida a cada tique do relógio (seção 12.3).

## 11.3 Armazenamento e virtio-blk

Cada disco ganha um nome na ordem em que foi achado: `disco0`, `disco1`... No ARM, a própria imagem de boot também é um disco virtio (só leitura), então o disco de dados costuma ser o `disco1`; no x86_64, a imagem de boot é um CD, e o disco de dados é o `disco0`. Por isso o `farol` acha o disco pelo nome do volume, e não pelo número.

O driver virtio-blk lê e escreve até 64 KiB por pedido, por um espaço de troca de 16 páginas. Antes de desligar ou reiniciar, o núcleo pede a cada disco para gravar o que tiver em cache.

`discos` (ou `lsblk`) lista os discos: `/info/discos`.

## 11.4 ext2

O `ext2` (seção 2.2) é simples, bem documentado e dá para abrir a imagem no Linux para conferir. O driver do Upaon:

- lê e escreve arquivos, cria e remove pastas, renomeia e move dentro do mesmo disco;
- usa blocos diretos, indiretos e duplamente indiretos (arquivos de até uns 4 GiB com blocos de 4 KiB), e qualquer número de grupos;
- vai direto ao disco em cada operação, sem cache: o que está gravado está sempre certo, mesmo se a energia cair, só que é mais lento;
- entende as entradas de pasta com o tipo (`filetype`). Um disco com recursos que o Upaon não lê (como os do ext3 e do ext4) não monta; um com recursos que ele lê mas não sabe manter monta só para leitura;
- tira a marca de índice (`dir_index`) de uma pasta que muda, porque não mantém o índice (o Linux continua lendo a pasta normalmente).

Ainda não há datas (o Upaon não tem relógio de data), donos nem permissões: tudo fica com o dono 0 e as permissões 644 (arquivos) e 755 (pastas). Isso vem com a Etapa 7.

O `cargo xtask testar` confere o disco com o `e2fsck` do Linux depois de o Upaon criar, mover e apagar arquivos nele, quando o `e2fsck` está instalado.

## 11.5 Montar

| Chamada | O que faz |
|---|---|
| 26 `montar(origem, tamanho, pasta, tamanho)` | Monta o `ext2` de um disco numa pasta que já existe. `origem` é `disco1`, `rotulo=<nome do volume>` ou, desde a Etapa 8, uma pasta de um disco montado (uma ligação, como o `mount --bind`). |
| 27 `desmontar(pasta, tamanho)` | Desmonta. |

| Comando | Atalho | O que faz |
|---|---|---|
| `monta` | `mount` | Sem nada, mostra os discos montados, com o espaço livre (`/info/montagens`). `monta rotulo=upaon-dados /usuarios` monta. |
| `desmonta` | `umount` | Desmonta o disco de uma pasta. |
| `discos` | `lsblk` | Lista os discos, com o tamanho e o rótulo do `ext2`. |

No boot, o `farol` monta os discos de `/config/montagens.toml`, uma linha por disco, pelo rótulo:

```toml
upaon-dados = "/disco"
upaon-pacotes = "/repositorio"
```

(Até a Etapa 7, `upaon-dados` era montado direto em `/usuarios`.)

Se o disco não existir, o `farol` avisa e o sistema continua, com a pasta só na memória.

Entre sistemas de arquivos diferentes (da memória para o disco, por exemplo), o núcleo não renomeia (`NAO_SUPORTADO`), e o `move` copia o arquivo e apaga o original.

## 11.6 O disco no QEMU

O `xtask` cria o disco de dados sozinho, com um `ext2` vazio de 32 MiB chamado `upaon-dados` (`ferramentas/xtask/src/ext2.rs`, sem precisar de nada do Linux):

- `cargo xtask rodar` usa `target/upaon/dados-<arq>.img`, que fica de uma vez para a outra;
- `cargo xtask disco-novo` apaga esse disco e cria outro, vazio;
- `cargo xtask testar` usa um disco novo a cada vez (`dados-teste-<arq>.img`).

Desde a Etapa 8, o QEMU recebe também o disco do repositório de pacotes, `target/upaon/repositorio-<arq>.img` (volume `upaon-pacotes`, só leitura), que o `xtask` monta com os arquivos dentro.

O disco entra no QEMU como `virtio-blk-pci` nas duas arquiteturas. Para ver o que tem nele pelo Linux: `debugfs -R "ls -l /" target/upaon/dados-x86_64.img`.

## 11.7 O editor `editar`

`editar <arquivo>` abre o arquivo em tela cheia, no estilo do nano (seção 3.4). Se o arquivo não existe, começa vazio e é criado ao salvar.

| Tecla | O que faz |
|---|---|
| Letras, Enter, Backspace, Delete | Escreve e apaga |
| Setas, Home, End | Andam pelo texto |
| Ctrl+S | Salva |
| Ctrl+F | Procura um texto, a partir do cursor |
| Ctrl+Q | Sai; se o texto mudou, pergunta se quer salvar (`s`, `n` ou Esc) |

A barra de cima mostra o arquivo e se ele mudou, e a de baixo mostra os atalhos o tempo todo.

Para isso, o núcleo ganhou:

- o **modo cru** do console (chamada 28 `modo_console`): cada tecla vai para o programa na hora, sem eco e sem esperar o Enter. O núcleo volta ao modo normal sozinho quando o programa que ligou o modo cru termina, para um editor que caiu não deixar o shell sem eco;
- as **sequências de controle** do terminal (ANSI) na tela do aparelho: mover o cursor (`ESC [ linha ; coluna H`), limpar a tela (`ESC [ 2 J`) ou o resto da linha (`ESC [ K`) e trocar as cores (`ESC [ 7 m`). Pela serial, as mesmas sequências vão direto para o terminal do computador;
- no teclado PS/2, Ctrl com uma letra e as setas, que viram as mesmas sequências que um terminal manda pela serial;
- `/info/console`, com as colunas e as linhas do console (80 por 24 quando só há serial).

A tela do aparelho não tem cursor próprio, então o editor desenha o cursor como uma letra em cores trocadas. Ele só reescreve as linhas que mudaram, o que deixa a tela rápida.

Ficou para depois: copiar e colar, desfazer, quebrar linhas longas na tela (hoje a linha rola para o lado), e letras com acento digitadas no teclado PS/2 (o mapa ABNT2 ainda não existe; pela serial, os acentos funcionam).
