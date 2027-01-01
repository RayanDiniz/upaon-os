# SDK do Upaon

O kit para criar apps do Upaon fora do repositório do sistema. Ele traz o
programa `upaon-sdk` e as bibliotecas do Upaon já compiladas (a `libupaon`,
a `libtela` e as que elas usam), para os dois processadores do Upaon:
aarch64 (celulares, tablets, Raspberry Pi) e x86_64 (PCs).

## O que instalar antes

- O Rust, pelo [rustup](https://rustup.rs). O `rust-toolchain.toml` que o
  `upaon-sdk novo` cria pede a mesma versão do Rust das bibliotecas do SDK,
  com os alvos do Upaon, e o rustup baixa tudo na primeira compilação.
- O `upaon-sdk` no caminho dos programas: coloque a pasta `bin/` do SDK no
  `PATH`, ou chame o programa pelo caminho inteiro.

## O primeiro app

```sh
upaon-sdk novo meu-app --titulo "Meu App"
cd meu-app
upaon-sdk compilar
upaon-sdk empacotar
```

O `novo` cria a pasta com um app que abre uma janela com um botão. O
`empacotar` gera `target/upaon/meu-app-0.1.0-aarch64.upa` e
`target/upaon/meu-app-0.1.0-x86_64.upa`, com o programa e a entrada do app
no Início (e na tela inicial do celular).

## O emulador

```sh
upaon-sdk emular                    # o celular
upaon-sdk emular --edicao desktop   # o Desktop
```

O emulador é o QEMU, que você instala à parte (o `upaon-sdk` diz como, se
não achar). Ele liga o Upaon com o modo desenvolvedor ligado e o seu app
instalado: o app aparece na tela inicial do celular ou no Início do
Desktop. Entre com o usuário `upaon` e a senha `upaon`.

## Testar num aparelho de verdade

Ligue o modo desenvolvedor nas Configurações do aparelho, na seção
Desenvolvedor, e confie na sua chave, que o `upaon-sdk chave` mostra:

```sh
elevar upa desenvolvedor confiar <nome> <chave>
elevar upa desenvolvedor instalar <pasta com o repositorio/<arquitetura>>
```

O `empacotar` monta esse repositório em `target/upaon/repositorio/`, assinado
pela sua chave (`~/.upaon-sdk/desenvolvedor.chave`; guarde e não compartilhe).

## O `upaon.toml`

```toml
nome = "meu-app"        # o nome do pacote e do programa
versao = "0.1.0"
descricao = "O que o app faz"

[app]
titulo = "Meu App"      # o nome no Início
largura = 480           # o tamanho da janela ao abrir, em pontos
altura = 360
permissoes = ["rede"]   # o que o app pode pedir à pessoa
```

O nome do `[[bin]]` do `Cargo.toml` é o mesmo do `upaon.toml`.

## As permissões

Um app só usa a internet com o sim da pessoa. Ponha `permissoes = ["rede"]`
no `[app]` e, quando o app precisar, peça:

```rust
janela.pedir_permissao(libtela::Permissao::Rede);
// ...
Evento::Permissao { permissao, dada } => { /* dada: já pode usar */ }
```

Na primeira vez, o Upaon pergunta à pessoa; depois, responde com o que ela
decidiu, e ela muda nas Configurações, na seção Apps. Sem o sim, as
chamadas de rede da `libupaon` voltam com `Erro::SemPermissao`.

## Publicar na loja

A loja do Upaon aceita apps de qualquer desenvolvedor com conta, grátis, e
aprova sozinha, depois de uma conferência automática. Mande o
`target/upaon/repositorio/` do seu app, com as duas arquiteturas, e a chave
pública que o `upaon-sdk chave` mostra. Cada nova versão precisa de um
número maior no `upaon.toml`.

## As bibliotecas

As bibliotecas vêm compiladas, sem o código. O `upaon-sdk compilar` passa
ao Rust onde elas ficam; por isso elas não aparecem em `[dependencies]`, e
o `cargo build` sozinho não compila o app. A documentação das funções da
`libtela` e da `libupaon` acompanha o SDK nas próximas versões.
