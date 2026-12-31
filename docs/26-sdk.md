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

## 26.5 O que falta

Nesta parte, o pacote do SDK ainda não é assinado pelo desenvolvedor, e o
Upaon só instala do repositório dele mesmo. O teste publica o app de
exemplo no repositório local do QEMU, assinado com as chaves de
desenvolvimento do sistema. As próximas partes da Etapa 15 trazem:

- os emuladores das edições, que ligam o Upaon no QEMU com o app instalado
  (o Desktop e o celular primeiro);
- o manifesto de permissões e o pedido de permissão na tela;
- a loja, com os apps de outros desenvolvedores e as chaves deles;
- a documentação das funções da `libtela` e da `libupaon` no kit;
- as falhas nas bibliotecas dos apps ([seção 4.7](04-pacotes.md#47-falhas-de-segurança-nas-bibliotecas-dos-apps)).

## 26.6 O teste

O `cargo xtask testar` monta o SDK, cria o `ola-sdk` com o `upaon-sdk novo`
numa pasta fora do repositório (como um desenvolvedor faria) e empacota.
Os `.upa` vão para `target/upaon/externos/<arq>/`, e o repositório local do
teste publica esses pacotes junto com os do sistema. Antes da partida 2p, o
shell instala o `ola-sdk` (`upa instalar ola-sdk`); na partida 2p, o app
aparece na tela inicial do celular, abre na tela toda, responde ao toque
no botão (`ola-sdk: toques = 1`) e fecha.
