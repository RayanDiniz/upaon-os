# 27. A loja de apps

A loja traz os apps de outros desenvolvedores para o Upaon (Etapa 15,
parte 4). As regras foram decididas pelo Rayan em 01/01/2027:

- **Quem publica:** qualquer desenvolvedor com conta. A conta é grátis.
- **Aprovação:** automática, por uma curadoria automática (seção 27.3). O
  Rayan pode tirar um app do ar.
- **Preço:** todos os apps são grátis por enquanto; os pagamentos ficam para
  depois.
- **Onde fica:** no mesmo lugar das atualizações do sistema, numa pasta
  `loja/` ao lado da do sistema.

A conta grátis e o lugar da loja foram o padrão sugerido, e dá para mudar
depois.

## 27.1 A loja é um repositório assinado

A loja tem o mesmo formato do repositório do sistema (seção 4.3), com uma
pasta por arquitetura:

```text
.../upaon/x86_64/          o sistema
.../upaon/loja/x86_64/     a loja: chaves.toml, chaves.sig, indice.toml,
                           indice.sig e os .upa
```

- A **chave raiz** do Upaon, a mesma do sistema, assina a lista de chaves da
  loja. Essa lista traz `uso = "loja"` no começo.
- A **chave da loja** assina o índice da loja. Ela aprova os apps sozinha,
  então não pode assinar o sistema: o `upa` recusa uma lista de chaves com
  `uso = "loja"` no repositório do sistema, e a lista do sistema na loja.
- O índice da loja traz, para cada app, também o título, a conta que
  publicou e as permissões que ele pode pedir, para a loja mostrar sem
  baixar o pacote.
- O `upa` guarda o último número de índice da loja à parte
  (`/sistema/upa/loja-versao`) e recusa um índice mais velho.

Sem configuração, a loja fica ao lado do sistema: `/repositorio/x86_64`
vira `/repositorio/loja/x86_64`, e `https://.../upaon/x86_64` vira
`https://.../upaon/loja/x86_64`. `loja = "..."` em
`/config/upa/repositorio.toml` escolhe outro lugar.

## 27.2 Publicar: a ferramenta `upaon-loja`

A `upaon-loja` roda no computador de quem mantém a loja:

```sh
upaon-loja conta <loja> <nome> <chave-pública>    # cria a conta (grátis)
upaon-loja publicar <loja> <envio> --sistema <indice.toml> \
    --chave <loja.chave> --chaves <chaves.toml> --chaves-sig <chaves.sig>
upaon-loja tirar <loja> <app> [motivo] --chave ... --chaves ... --chaves-sig ...
upaon-loja lista-de-chaves <loja.chave>            # a lista para a raiz assinar
```

- A **conta** é um nome e a chave pública do desenvolvedor (a que o
  `upaon-sdk chave` mostra). Uma chave tem uma conta só.
- O **envio** é o repositório que o `upaon-sdk empacotar` monta em
  `target/upaon/repositorio/`, com as duas arquiteturas, assinado pela chave
  do desenvolvedor.
- O primeiro envio de um app faz dele o dono do nome: outra conta não
  publica com o mesmo nome.
- **Tirar do ar** tira o app do índice das duas arquiteturas e guarda o
  nome, para ninguém publicar de novo com ele. Quem já instalou continua com
  o app.
- A pasta da loja guarda também `contas.toml`, `donos.toml` e
  `tirados.toml`; o que os aparelhos baixam são as pastas das arquiteturas.

Por enquanto, quem mantém a loja cria as contas e publica pela
`upaon-loja`. O cadastro e o envio pela internet, com a aprovação na hora,
são a próxima parte: precisam de um lugar público para receber os envios e
da chave da loja guardada com segurança, e o passo a passo vai para o
Rayan antes.

## 27.3 A curadoria automática

Antes de publicar, a `upaon-loja` confere cada app do envio. Se algo não
passa, nada entra, e o erro diz o motivo.

- **Assinatura:** o envio tem de estar assinado pela chave de uma conta da
  loja, e cada `.upa` tem de bater com o SHA-256 e o tamanho do índice do
  envio.
- **Nome:** não pode ser de um pacote do sistema, de um app de outra conta,
  nem de um app tirado do ar.
- **Pacote:** o manifesto tem o mesmo nome, versão e arquitetura; no máximo
  64 MiB.
- **Regras de um app de fora** (`libupa::apps`, as mesmas do modo
  desenvolvedor): só o programa `bin/<nome>`, com a marca de app de fora
  (seção 26.8), a entrada do Início `dados/apps/<nome>.toml` e arquivos em
  `dados/<nome>/`; nada que rode como o dono, nenhuma ligação, nenhuma
  dependência.
- **Entrada do Início:** abre o próprio programa e só pede permissões que o
  Upaon conhece (hoje, `rede`).
- **Bibliotecas:** as do manifesto (seção 26.4) contra a lista de falhas
  conhecidas da loja (`falhas.toml`, a mesma do repositório do sistema,
  seção 4.7). Uma falha grave ou crítica recusa o app, com o nome da
  biblioteca, a versão e a falha; a correção é recompilar com a versão
  corrigida. Uma falha leve passa.
- **Versão:** maior que a publicada.

## 27.4 No aparelho: `upa loja` e o app Loja

```sh
upa loja                  # os apps da loja
upa loja instalar <app>   # precisa da raiz
upa loja remover <app>
```

O app **Loja** (no Início e na tela inicial do celular) lista os apps, com
a conta que publicou e as permissões que cada um pode pedir. Um toque em
Instalar pede ao `vitral`, que roda `upa loja instalar` como a raiz (só o
app Loja do sistema pode pedir). O app novo aparece no Início assim que
termina, e pede as permissões quando precisar (seção 26.8).

O `upa` instala um app da loja com as mesmas regras do modo desenvolvedor:
confere de novo os arquivos e a entrada do Início, e nenhum app toma o nome
de um pacote do sistema.

## 27.5 O teste

O `cargo xtask testar` cria o `ola-loja` com o SDK, assinado pela chave de
uma conta de teste (`teste-da-loja`), e publica com a `upaon-loja` numa loja
assinada pelas chaves de desenvolvimento (`target/upaon/loja/`). A loja vai
para o disco do repositório, em `loja/<arquitetura>/`.

Na partida 2p, no celular, a Loja abre pela tela inicial e mostra o
`ola-loja` ainda não instalado. Um toque em Instalar roda o `upa`
(`upa: loja: instalei ola-loja`), a Loja mostra o app instalado, e ele
aparece na tela inicial, abre e responde ao toque.

O `ola-loja` usa a `biblioteca-de-teste` 0.1.0. Uma segunda loja
(`target/upaon/loja-corrigida/`) já tem a lista de falhas que marca essa
versão como grave: a curadoria recusa o `ola-loja` 0.1.0 e aceita o 0.2.0,
recompilado com a 0.1.1. Essa loja vai ao lado do repositório atualizado
da partida 3 (seção 4.7).
