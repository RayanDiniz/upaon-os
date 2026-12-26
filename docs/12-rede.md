# 12. Rede e o ponte shell

Desde a Etapa 6, o Upaon fala IPv4: pega endereço pelo DHCP, responde e manda `ping`, procura nomes no DNS, baixa arquivos por HTTP e aceita conexões. Com isso chegou o `ponte shell`, que abre o shell do Upaon a partir do computador de desenvolvimento, como o `adb shell` do Android. Este documento descreve o caminho da placa até o programa, a configuração, as chamadas de sistema, os comandos e o `ponte`.

## 12.1 Da placa ao programa

```
baixar / ping / cais              programas
        │  conectar, ler, escrever, ping, resolver
chamadas de sistema               conexões TCP viram descritores
        │
rede/ (smoltcp)                   IPv4, ARP, ICMP, TCP, DHCP, DNS
        │  um quadro Ethernet de cada vez
placas de rede (hal/rede.rs)      a interface rede0
        │
virtio-net (drivers/)             filas virtio de receber e de mandar
        │
PCI (drivers/pci.rs)
```

## 12.2 A placa virtio-net

- O driver (`drivers/virtio_net.rs`) usa o mesmo transporte virtio 1.0 do disco (seção 11.2). A fila 0 recebe e a fila 1 manda; cada uma tem 32 pedaços de 2 KiB, e cada quadro Ethernet vai num pedaço, com o cabeçalho do virtio-net (12 bytes) na frente.
- Os pedaços de receber ficam todos na fila desde o começo. Quando um quadro chega, o driver copia, devolve o pedaço para a fila e avisa o dispositivo.
- A camada `hal/rede.rs` é a interface de toda placa: o MAC, receber um quadro e mandar um quadro. O Wi-Fi e a Ethernet dos aparelhos reais vão entrar pela mesma porta.
- Por enquanto o Upaon usa uma placa só, a `rede0`. Uma segunda placa é anotada no diário e fica de fora.

## 12.3 A pilha TCP/IP

A pilha é o [`smoltcp`](https://github.com/smoltcp-rs/smoltcp), feito para sistemas sem sistema operacional por baixo (como diz a seção 1.3 da [arquitetura](01-arquitetura.md), implementar TCP corretamente leva anos). O módulo `rede/` do núcleo liga o `smoltcp` à placa e ao relógio, e cuida do resto:

- **Sem interrupções da placa, por enquanto.** A cada tique do relógio (100 por segundo), `rede::sondar` entrega ao `smoltcp` o que chegou, manda o que ficou para mandar e cuida do DHCP. As chamadas de sistema também sondam logo depois de mexer numa conexão, para o pacote sair na hora. A resposta de um `ping` no QEMU leva de 0 a 10 ms, a precisão do tique.
- **Quem espera a rede** (uma conexão sem dados, um `aceitar`, um `ping`) dorme no evento `Rede`. Ele é acordado quando algo muda e, por garantia, a cada 50 ms, para conferir os prazos.
- **Conexões TCP são descritores.** `ler`, `escrever` e `fechar` funcionam como num arquivo, e um programa pode passar a conexão para um filho como entrada e saída (é o que o `cais` faz com o `mare`). `ler` devolve 0 quando o outro lado fecha. Fechar o descritor fecha a conexão com calma (o outro lado recebe o fim), e o núcleo espera até 30 segundos a conversa terminar.
- Cada conexão tem 16 KiB para receber e 16 KiB para mandar. Uma conexão sem resposta por 60 segundos cai.
- Uma porta em escuta tem dois sockets: chegam até duas conexões antes de o programa aceitar a primeira. Quando o programa aceita uma, outro socket passa a escutar no lugar dela.
- O DNS usa o servidor que o DHCP deu (ou o da configuração fixa), com até quatro consultas ao mesmo tempo.

## 12.4 Configuração

No boot, o `farol` lê `/config/rede.toml`:

```toml
rede0 = "dhcp"
# rede0 = "fixo 192.168.0.20/24 192.168.0.1"          # endereço e rota
# rede0 = "fixo 192.168.0.20/24 192.168.0.1 1.1.1.1"  # ... e o DNS
# rede0 = "desligada"
```

O DHCP responde depois: o shell pode aparecer antes de a interface ter endereço. O endereço que chega vai para o diário do núcleo (`diario -s nucleo`). No modo fixo sem DNS, o servidor de DNS é a rota, que em casa costuma ser o roteador.

O estado fica em dois arquivos do `/info`:

```
upaon:/$ mostra /info/rede
rede0 mac=52:54:00:12:34:56 modo=dhcp ip=10.0.2.15/24 rota=10.0.2.2 dns=10.0.2.3 recebidos=7 enviados=7
upaon:/$ mostra /info/conexoes
tcp *:5555 - escutando
tcp 10.0.2.15:5555 10.0.2.2:53562 estabelecida
```

## 12.5 Chamadas de sistema

Os endereços IPv4 vão como número, com o primeiro byte no mais alto: `10.0.2.15` é `0x0a00020f`.

| Número | Chamada | O que faz |
|---|---|---|
| 29 | `configurar_rede(interface, tamanho, modo, endereco, rota_e_dns)` | Muda como a interface pega o endereço. `modo`: 0 = desligada, 1 = DHCP, 2 = fixo. No modo fixo, `endereco` tem o IPv4 nos 32 bits de baixo e o tamanho da máscara nos 8 seguintes; `rota_e_dns`, a rota nos 32 de baixo e o DNS nos 32 de cima (0 = nenhum). |
| 30 | `conectar(ip, porta)` | Abre uma conexão TCP e espera ela ficar pronta (até 10 segundos). Devolve o descritor. |
| 31 | `escutar(porta)` | Espera conexões na porta. Devolve um descritor para `aceitar`. |
| 32 | `aceitar(descritor, origem)` | Espera uma conexão chegar e devolve o descritor dela. Se `origem` não for zero, escreve ali o IPv4 e a porta de quem conectou (dois `u32`). |
| 33 | `ping(ip, espera_ms)` | Manda um eco ICMP e devolve em quantos milissegundos a resposta chegou. |
| 34 | `resolver(nome, tamanho)` | Procura o IPv4 de um nome no DNS (até 5 segundos). Um IPv4 escrito volta direto. |

Erros novos: `SEM_REDE` (-18: sem placa, sem endereço ou sem DNS), `RECUSADO` (-19: o outro lado recusou a conexão) e `TEMPO_ESGOTADO` (-20). A `libupaon` embrulha tudo em `libupaon::rede`, com o tipo `Ipv4` e `interfaces()`, que lê o `/info/rede`.

## 12.6 Comandos

Os comandos de rede estão no `base`, com atalhos dos nomes do Unix.

| Comando | Atalho | O que faz |
|---|---|---|
| `rede` | `ifconfig` | Mostra as interfaces: endereço, modo, rota, DNS, MAC e quadros |
| `rede dhcp rede0` | | Pede endereço ao DHCP e espera a resposta (até 10 segundos) |
| `rede fixo rede0 <ip/máscara> <rota> [dns]` | | Endereço fixo |
| `rede desliga rede0` | | Tira o endereço |
| `ping [-c vezes] <endereço ou nome>` | | Testa se outra máquina responde (4 vezes, sem `-c`) |
| `dns <nome>` | `nslookup` | Descobre o IPv4 de um nome |
| `baixar <http(s)://...> [arquivo]` | `wget` | Baixa um arquivo por HTTP ou HTTPS. Sem o nome do arquivo, usa o fim do caminho. Segue até 4 redirecionamentos |
| `conexoes` | `netstat` | Conexões TCP e portas em escuta |

O `baixar` fala HTTP/1.0, e HTTPS com TLS 1.3 desde a Etapa 9 ([documento de HTTPS e atualização](15-https-e-atualizacao.md)).

## 12.7 O `ponte shell` e o `cais`

```
computador                          Upaon (no QEMU ou num aparelho)
cargo ponte shell ──── TCP 5555 ───▶ cais ──▶ mare (entrada e saída na conexão)
```

- **`cais`** é o lado do aparelho, um serviço do `farol` (`/config/farol/cais.toml`). Escuta a porta 5555 e, a cada conexão, roda um `login` com a entrada, a saída e os erros ligados na conexão (desde a Etapa 7; antes, era direto o `mare`). Quando o shell termina (`exit`), a conexão fecha. O nome segue a ideia da ponte: o cais é onde ela chega.
- **`ponte`** é o lado do computador, em `ferramentas/ponte`. `cargo ponte shell` conecta em `127.0.0.1:5555`, o Upaon do `cargo xtask rodar`; `cargo ponte shell 192.168.0.20` conecta num aparelho na rede. O terminal do computador mostra o que se digita e manda a linha no Enter; `exit` ou Ctrl+D fecham.
- **Segurança.** Na Etapa 6, sem senhas, o `cais` só aceitava conexões da rede interna do QEMU. Desde a Etapa 7, quem conecta entra com usuário e senha, e o `cais` aceita qualquer rede; cada conexão fica anotada em `/estado/diario/cais.log` (`diario -s cais`). Para a senha não aparecer, o `login` manda ao `ponte` as marcas `ESC ] upaon;eco=0 BEL` e `ESC ] upaon;eco=1 BEL`, e o `ponte` desliga e liga o eco do terminal (com o `stty`, no Linux e no macOS). A senha ainda passa aberta pela rede: a criptografia vem na Etapa 9.
- O `editar` ainda não funciona pelo `ponte`: o modo cru é do console do aparelho. `enviar`, `receber`, `instalar` e `diario` vêm depois.

## 12.8 No QEMU e nos testes

O `xtask` liga o QEMU com a rede "user": o Upaon fica em 10.0.2.15 (pelo DHCP do QEMU), o computador aparece como 10.0.2.2 e o DNS do QEMU, que pergunta ao DNS do computador, é 10.0.2.3. Um servidor no computador em `127.0.0.1:8000` aparece para o Upaon em `10.0.2.2:8000`. A porta 5555 do computador (só em `127.0.0.1`) leva à 5555 do Upaon.

```
cargo xtask rodar --arq x86_64      # num terminal
cargo ponte shell                   # em outro, depois que o shell aparecer
```

O `cargo xtask testar` ganhou a partida 3, da rede: `rede dhcp rede0` precisa dar 10.0.2.15, `ping -c 2 10.0.2.2` precisa de duas respostas, o `baixar` busca dois arquivos (28 bytes e 100 000 bytes) e um 404 de um servidor HTTP que o próprio teste abre no computador, e o `conexoes` precisa mostrar o `cais` escutando. No fim, o teste roda o `ponte` de verdade e entra com uma conta comum criada na hora (seção 13.6). Os testes usam uma porta livre qualquer em vez da 5555, que pode estar ocupada por um `cargo xtask rodar`. O `dns` fica fora dos testes, porque depende da internet do computador.

## 12.9 Ficou para depois

- Interrupções das placas virtio (rede e disco). Hoje a rede é conferida a cada tique.
- IPv6, UDP para os programas, várias placas e várias interfaces.
- A `muralha` (firewall), depois da Etapa 9.
- Criptografia no `ponte shell` (Etapa 9); `ponte enviar`, `receber`, `instalar` e `diario`.
- O `editar` e o Ctrl+C pelo `ponte`, que precisam de um terminal virtual (pty).
- Wi-Fi e a Ethernet dos aparelhos reais.
