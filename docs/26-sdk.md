# 26. O SDK do Upaon

O SDK é o kit para criar apps do Upaon fora deste repositório, como o
Android Studio e o SDK do Android fazem para o Android. Ele é a primeira
parte da Etapa 15, a dos apps de terceiros ([etapas](06-etapas.md)).

## 26.1 O que vem no kit

```
upaon-sdk-0.12.0/
├── sdk.toml                 a versão do SDK e a do Rust
├── LEIA.md                  o guia rápido para quem baixa o kit
├── bin/upaon-sdk
├── imagens/
│   ├── aarch64/             a imagem do Upaon (upaon.iso) e o repositório do
│   └── x86_64/              sistema (repositorio.img), para o emulador
└── bibliotecas/
    ├── aarch64/             as bibliotecas compiladas (.rlib) e o
    └── x86_64/              roteiro do ligador dos programas (programa.ld)
```

O `cargo xtask sdk` monta a pasta em `target/upaon/sdk/` e um
`upaon-sdk-0.12.0-<sistema>.tar.gz` ao lado, para baixar.

## 26.2 As bibliotecas vão compiladas

O Rayan decidiu em 31/12/2026: o SDK entrega as bibliotecas do Upaon
compiladas, com a documentação, e o código fica com a ZinidTech. A `libtela`
e tudo o que ela usa (a `libupaon`, a `upaon-abi`, a `zinidtech-desenho`,
que é privada, e as bibliotecas abertas de que elas dependem) vão como
`.rlib`, sem as informações de depuração. Os caminhos do computador que
compilou viram `upaon/` e `cargo/` nas mensagens de pânico.

Duas consequências:

- **A versão do Rust fica presa.** Um `.rlib` só serve para o mesmo
  compilador que o gerou. O `sdk.toml` diz a versão (hoje a 1.97.0, a do
  `rust-toolchain.toml` do sistema), o `upaon-sdk novo` grava a mesma no
  `rust-toolchain.toml` do app, e o `upaon-sdk compilar` confere antes de
  compilar. Cada SDK novo sai com a versão do Rust do sistema daquela época.
- **O `cargo build` sozinho não compila o app.** As bibliotecas não aparecem
  em `[dependencies]`: o `upaon-sdk compilar` chama o `cargo` com as opções
  que apontam para elas (`--extern libupaon=...`, `--extern libtela=...`,
  `-L dependency=...`) e com o roteiro do ligador e as opções de programa
  PIE do Upaon. Bibliotecas abertas sem `std`, do crates.io, entram em
  `[dependencies]` como em qualquer projeto.

Uma parte do código das funções genéricas e das marcadas `#[inline]` vai
dentro do `.rlib`, numa forma intermediária do compilador: é assim que o
Rust compila essas funções no programa de quem as usa. Não é o código-fonte,
mas também não é segredo absoluto.

## 26.3 O app

```sh
upaon-sdk novo meu-app --titulo "Meu App"
cd meu-app
upaon-sdk compilar          # as duas arquiteturas; --arq x86_64 para uma
upaon-sdk empacotar         # gera os .upa em target/upaon/
```

O `novo` cria:

| Arquivo | O que é |
|---|---|
| `Cargo.toml` | o pacote do Rust, com o `[[bin]]` do nome do app e `panic = "abort"` |
| `upaon.toml` | o app no Upaon: nome, versão, descrição e a entrada do Início |
| `rust-toolchain.toml` | a versão do Rust das bibliotecas e os dois alvos do Upaon |
| `src/main.rs` | uma janela com o título "Olá, Upaon!" e um botão que conta os toques |

O `upaon.toml`:

```toml
nome = "meu-app"        # o nome do pacote e do programa
versao = "0.1.0"
descricao = "O que o app faz"

[app]
titulo = "Meu App"      # o nome no Início
largura = 480           # o tamanho da janela ao abrir, em pontos
altura = 360
permissoes = ["rede"]   # o que o app pode pedir à pessoa (seção 26.8)
```

## 26.4 O pacote

O `empacotar` compila em release e monta um `.upa` por arquitetura, no
formato dos pacotes do sistema ([seção 4.1](04-pacotes.md#41-o-pacote-upa)):

```
meu-app-0.1.0-x86_64.upa
├── MANIFESTO.toml
└── arquivos/
    ├── bin/meu-app
    └── dados/apps/meu-app.toml
```

O `dados/apps/meu-app.toml` é a entrada do app no Início, no formato do
catálogo do `vitral` ([documento 19](19-area-de-trabalho.md)). O `vitral`
lê, além do `/config/vitral/apps.toml`, cada arquivo de
`/sistema/atual/dados/apps/`: um app instalado pelo `upa` aparece no Início
do Desktop e na tela inicial do celular, e some quando é removido, sem o
`upa` mexer no catálogo.

O `MANIFESTO.toml` leva também a seção `[bibliotecas]`: as do `Cargo.lock`
do app (menos o próprio app) e as do SDK (`libupaon` e `libtela`, com a
versão do SDK), cada uma com a versão compilada dentro do programa. O
`upa` e a loja as cruzam com a lista de falhas conhecidas ([seção
4.7](04-pacotes.md#47-falhas-de-segurança-nas-bibliotecas-dos-apps)): um app
com uma biblioteca de falha grave perde a internet até ser recompilado com
a versão corrigida.

## 26.5 A chave do desenvolvedor

O `empacotar` também monta um repositório pequeno em
`target/upaon/repositorio/<arq>/`, no formato do repositório do sistema
([seção 4.4](04-pacotes.md#44-assinatura-e-confiança)): o `.upa`, o
`indice.toml` e a lista de chaves, assinados pela chave do desenvolvedor.
A chave fica em `~/.upaon-sdk/desenvolvedor.chave`, criada na primeira vez
(ou no arquivo da variável `UPAON_SDK_CHAVE`), e o nome que vai junto é o
do usuário do computador (ou o da variável `UPAON_SDK_NOME`). O
`upaon-sdk chave` mostra a chave pública.

## 26.6 O modo desenvolvedor

O Rayan decidiu em 31/12/2026: um app de teste entra no Upaon pelo modo
desenvolvedor, que vem desligado. Ligado, o Upaon aceita apps assinados
pelas chaves de desenvolvedor em que ele confia, no emulador e num aparelho
de verdade. A loja vem depois.

- **Ligar:** em Configurações, na seção Desenvolvedor, ou com
  `elevar upa desenvolvedor ligar`. Só o app Configurações do sistema pode
  pedir ao `vitral` para ligar; o `vitral` grava a linha `ligado` de
  `/config/desenvolvedor.toml`.
- **Confiar numa chave:** `elevar upa desenvolvedor confiar <nome> <chave>`,
  com a chave que o `upaon-sdk chave` mostra. O `upa desenvolvedor
  instalar <pasta>` também pergunta, mostrando a chave, se ela ainda não é
  confiável.
- **Instalar:** `elevar upa desenvolvedor instalar <pasta>` confere a
  assinatura e instala os apps numa geração nova, como qualquer pacote (e
  o `upa voltar` desfaz). No boot, se o disco do desenvolvedor
  (`upaon-dev`) estiver ligado e o modo, ligado, o `farol` faz o mesmo
  sozinho, antes da área de trabalho abrir.

Um app de desenvolvedor tem limites que um pacote do sistema não tem: só
traz `bin/<nome>`, `dados/apps/<nome>.toml` e arquivos em `dados/<nome>/`,
sem ligações e sem a marca de rodar como dono; não tem dependências, não é
essencial e não pode ter o nome de um pacote do sistema. Assim, ele não
troca um programa do sistema, nem com o modo ligado.

```toml
# /config/desenvolvedor.toml
ligado = true

[[chave]]
nome = "maria"
publica = "3b6a27bc..."
```

## 26.7 O emulador

```sh
upaon-sdk emular                       # o celular, em x86_64
upaon-sdk emular --edicao desktop      # o Desktop
upaon-sdk emular --arq aarch64         # o ARM (mais lento num PC)
upaon-sdk emular --novo                # começa com o disco de dados vazio
```

O emulador é o QEMU (instalado à parte), com a imagem do Upaon e o
repositório do sistema que o SDK traz em `imagens/<arq>/`. Ele empacota o
app e junta dois discos, na pasta `target/upaon/emulador/<edição>-<arq>/`
do app: o de dados, criado na primeira vez com o modo desenvolvedor ligado,
a chave do desenvolvedor confiável e, no celular, a Edição Móvel; e o do
desenvolvedor (`upaon-dev`), refeito a cada vez com o repositório do app. No
boot, o `farol` instala o app, e ele aparece no Início do Desktop ou na tela
inicial do celular. A conta é a da imagem de desenvolvimento: `upaon`, senha
`upaon`.

O celular tem a tela em pé do PinePhone (720x1440) e o toque de vários
dedos; o Desktop, 1280x800 e o tablet do QEMU como mouse. A porta 5555 do
computador leva ao `cais` do Upaon, para o `ponte shell`. O tablet, a TV e
o relógio entram no emulador quando as edições existirem (Etapas 14, 16 e
17).

## 26.8 As permissões

Um app de fora só usa o que a pessoa deu. Hoje o Upaon conhece uma
permissão, a internet (`rede`); as outras (câmera, microfone, localização,
arquivos da pessoa) entram com os drivers e as pastas de cada app.

1. O app declara no `upaon.toml` o que pode pedir: `permissoes = ["rede"]`.
   O `upaon-sdk empacotar` leva a lista para a entrada do Início do app e
   recusa um nome que o Upaon não conhece.
2. Quando precisa, o app chama `janela.pedir_permissao(Permissao::Rede)`.
   Na primeira vez, o `vitral` mostra a pergunta presa à janela ("Olá SDK
   (ola-sdk) quer usar a internet. Permitir?"), com os botões Não permitir
   e Permitir. A resposta chega ao app como `Evento::Permissao { permissao,
   dada }`. Depois, o `vitral` responde sozinho com o que a pessoa decidiu.
   Um pedido que não está no manifesto volta com não, sem perguntar.
3. A pessoa muda a resposta nas Configurações, na seção Apps, que tem um
   interruptor para cada permissão de cada app. A mudança vale na hora,
   também para o app aberto.

Quem garante é o núcleo, não o app. O `upaon-sdk empacotar` põe no
programa a marca de app de fora (`APP`, `0o2000`; o `lista -l` mostra um
`a` no lugar do `x` do grupo), e o `upa` recusa um app de desenvolvedor sem
ela. Um processo desse programa só tem os acessos que o `vitral` pede ao
criá-lo, os que a pessoa deu; aberto pelo shell, não tem nenhum. Sem a
internet, as chamadas `conectar`, `escutar`, `ping` e `resolver` voltam com
"sem permissão". Os processos que o app cria herdam os acessos dele, e nenhum
processo ganha mais do que tem quem o criou (nem pelo `elevar`). Só a raiz
muda os acessos de um processo, e só os de um filho (a chamada
`dar_acessos`, que o `vitral` usa).

As respostas ficam em `/config/permissoes.toml`, que o `vitral` grava:

```toml
[ola-sdk]
rede = true
```

Uma conexão que o app já tinha aberta continua aberta depois que a pessoa
tira a internet; as novas são recusadas.

## 26.9 O que falta

As próximas partes da Etapa 15 trazem:

- o cadastro e o envio para a loja pela internet (a loja já existe: [documento 27](27-loja.md));
- a documentação das funções da `libtela` e da `libupaon` no kit;
- o `ponte instalar`, para mandar um app ao aparelho pela rede.

## 26.10 O teste

O `cargo xtask testar` monta o SDK (sem as imagens), cria o `ola-sdk` com o
`upaon-sdk novo` numa pasta fora do repositório, como um desenvolvedor faria,
e empacota com uma chave de desenvolvedor do teste. O repositório do app vai
para o disco do desenvolvedor (`target/upaon/desenvolvedor.img`), que o
QEMU liga como o emulador do SDK liga.

- Na partida 2b, o shell liga o modo desenvolvedor e confia na chave do
  teste (`upa desenvolvedor ligar` e `confiar`).
- Na partida 2p, o `farol` instala o app no boot
  (`upa: modo desenvolvedor: instalei ola-sdk`), o app aparece na tela
  inicial do celular, abre na tela toda e responde ao toque no botão
  (`ola-sdk: toques = 1`). O botão da internet faz um `ping` no
  computador: o núcleo recusa (`ola-sdk: internet = sem permissão`), o app
  pede, a pergunta aparece, o teste toca em Permitir, e o `ping` responde.
  Na seção Apps das Configurações, a internet do `ola-sdk` aparece dada, e o
  interruptor a tira. Depois, a seção Desenvolvedor mostra o modo ligado, e o
  interruptor desliga e liga de novo.
