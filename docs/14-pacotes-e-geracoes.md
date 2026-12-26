# 14. Pacotes e gerações

Desde a Etapa 8, o Upaon fica instalado no disco, em pacotes `.upa`, e o `upa` instala, remove e volta versões a partir de um repositório local. O plano geral está no [documento de pacotes](04-pacotes.md); este documento descreve o que existe e as diferenças.

## 14.1 O disco do sistema

O disco de dados (`upaon-dados`) deixou de ser só `/usuarios`. O `farol` monta o disco em `/disco` e liga as pastas dele nos lugares de sempre:

```text
/disco                         (no disco)
├── usuarios/    → /usuarios   as pastas pessoais
├── config/      → /config     contas, senhas, serviços (agora ficam depois de desligar)
├── pacotes/     → /pacotes    <nome>/<versão>/ de cada pacote instalado
└── sistema/     → /sistema
    ├── geracao                o número da geração em uso
    ├── geracoes/<n>/          bin/... e pacotes.toml
    ├── atual/                 onde a geração em uso é ligada
    ├── inicial/               onde aparecem os programas do initrd
    └── upa/                   o número do último índice aceito
```

- **Ligar uma pasta** é o `mount --bind` do Linux: a mesma pasta do disco aparece também em outro lugar. A chamada `montar` aceita, desde a Etapa 8, uma pasta como origem (`monta /disco/usuarios /usuarios`). Ligar de novo na mesma pasta troca a ligação de uma vez.
- No primeiro boot, o `/config` do initrd é copiado para o disco. Depois, o `farol` só copia o que for novo (um serviço que uma versão nova trouxe); o que está no disco não muda. É assim que `contas` e `senha` passaram a valer depois de desligar.
- Um disco das etapas 5 a 7, com as pastas pessoais na raiz, é arrumado sozinho: o que estava na raiz vai para `usuarios/`.
- `monta` mostra os discos e as ligações:

```text
disco0 /disco ext2 upaon-dados ... KiB livres de 32768 KiB
disco1 /repositorio ext2 upaon-pacotes ... KiB livres de 8192 KiB só-leitura
/disco/usuarios /usuarios ligada (upaon-dados)
/disco/config /config ligada (upaon-dados)
/disco/pacotes /pacotes ligada (upaon-dados)
/disco/sistema /sistema ligada (upaon-dados)
/sistema/geracoes/2 /sistema/atual ligada (upaon-dados)
```

O núcleo e o `farol` ainda vêm da imagem de boot: o núcleo roda o `farol` do initrd antes de haver disco. Os outros programas (o `login`, o `mare`, os comandos) vêm da geração em uso. Os programas do initrd continuam à vista em `/sistema/inicial/bin`, para socorro. Instalar o próprio núcleo por pacote depende do gerenciador de boot (Etapa 9).

## 14.2 Gerações

Uma geração é uma pasta `/sistema/geracoes/<n>/` com:

- `bin/...`: **ligações** (o mesmo arquivo com outro nome, o `ln` sem `-s`) para os arquivos dos pacotes em `/pacotes/<nome>/<versão>/`. Nada é copiado: dez gerações com o mesmo `base` usam o espaço de um.
- `pacotes.toml`: o nome e a versão de cada pacote, gravado por último. Uma pasta sem ele (a energia caiu no meio) não conta como geração e é refeita.

Para trocar de geração, o `upa` grava o número novo em `/sistema/geracao.nova`, renomeia por cima de `/sistema/geracao` (a troca é de uma vez) e liga a pasta da geração em `/sistema/atual`. `upa voltar` faz o mesmo com uma geração antiga, sem baixar nada.

Para isso, o `ext2` do núcleo ganhou as ligações (chamada 40, `ligar`, que conta quantos nomes o arquivo tem e só apaga os dados quando o último sai) e o `renomear` por cima de um arquivo, como no Unix. O `e2fsck` do Linux confere o disco no fim da partida 2 dos testes.

## 14.3 O pacote e o repositório

O formato é o do [documento de pacotes](04-pacotes.md#41-o-pacote-upa): um `tar` comprimido com zstd, com o `MANIFESTO.toml` e os arquivos em `arquivos/`. Os comandos do `base` são ligações no manifesto (`"bin/ls" = { ligado_a = "bin/base" }`). Não há scripts de instalação.

O repositório local é o disco `upaon-pacotes`, montado pelo `farol` em `/repositorio` (só leitura), com uma pasta por arquitetura:

```text
/repositorio/x86_64/
├── chaves.toml   chaves.sig     a lista de chaves de publicação, assinada pela chave raiz
├── indice.toml   indice.sig     o índice, assinado por uma chave de publicação
└── base-0.1.0-x86_64.upa ...
```

A pasta vem de `/config/upa/repositorio.toml` (`pasta = "/repositorio/{arquitetura}"`; sem o arquivo, é essa mesma).

Antes de usar o repositório, o `upa` confere, nesta ordem:

1. `chaves.sig`: a lista de chaves foi assinada pela **chave raiz**, cuja parte pública vem gravada no próprio `upa`;
2. `indice.sig`: o índice foi assinado por uma chave da lista (a raiz não vale para o índice);
3. o número do índice não é menor que o último aceito (`/sistema/upa/indice-versao`), para ninguém servir uma versão antiga com falhas conhecidas;
4. para cada `.upa`, o tamanho e o SHA-256 contra o índice;
5. dentro do pacote, o SHA-256 de cada arquivo contra o manifesto, sem arquivo a mais, sem caminho com `..`, e o nome, a versão e a arquitetura iguais aos do índice.

Tudo é conferido e desembrulhado em `/pacotes/<nome>/<versão>.parcial/`, renomeado para o lugar só no fim, antes de mexer na geração. Um pacote que não passa é recusado e nada muda no sistema.

As assinaturas são **Ed25519** e os hashes, **SHA-256**, das bibliotecas `ed25519-dalek` e `sha2`; o zstd é o `ruzstd`. Tudo isso está na `libs/libupa`, que não depende do Upaon e é usada também pelo `xtask` e pelo `upa-assinar`, no computador. A validade com data (avisar quando o índice venceu) espera um relógio de verdade no Upaon.

## 14.4 O `upa`

| Comando | O que faz |
|---|---|
| `upa lista` | Os pacotes da geração em uso |
| `upa disponiveis` | Os pacotes do repositório, com o tamanho e se estão instalados |
| `upa instalar <pacote>...` | Instala ou atualiza, com as dependências; pergunta antes (`-s` não pergunta) |
| `upa remover <pacote>...` | Remove; não remove um pacote essencial nem um de que outro depende |
| `upa geracoes` | As gerações, a em uso marcada com `*`, e o que entrou (`+`) e saiu (`-`) em cada uma |
| `upa voltar [n]` | Volta para a geração anterior, ou para a `n` |
| `upa verificar` | Confere o SHA-256 e as permissões dos arquivos instalados contra os manifestos |
| `upa atualizar` | Atualiza os pacotes que têm versão nova no repositório (Etapa 9) |
| `upa repositorio [origem]` | Mostra ou troca o repositório: `https://...` ou uma pasta (Etapa 9) |

Instalar, remover e voltar mudam o sistema, então precisam da raiz: `elevar upa instalar ola`. O que o `upa` faz vai para `diario -s upa`.

As dependências seguem o [resolvedor simples](04-pacotes.md#43-resolução-de-dependências): a maior versão que serve, uma versão de cada pacote por geração, e uma explicação quando duas exigências não combinam ("editar 0.1.0 precisa de base >=0.1, <0.2, mas a geração ficaria com base 0.2.0").

**Primeiro boot.** Sem geração instalada e com o repositório montado, o `farol` roda `upa instalar --essenciais --sim` do initrd. O `upa` instala os pacotes marcados `essencial` e liga a geração 1. No QEMU, leva uns 7 segundos. Sem repositório, o sistema continua com os programas do initrd, como antes.

Um exemplo:

```text
upaon:/usuarios/upaon$ elevar upa instalar ola
Vai instalar (17 KiB): ola 0.1.0
Continuar? [s/N] s
  ola 0.1.0
Pronto: geração 2 em uso.
upaon:/usuarios/upaon$ elevar upa instalar exemplo-adulterado
Vai instalar (18 KiB): exemplo-adulterado 0.1.0
Continuar? [s/N] s
upa: recusei exemplo-adulterado-0.1.0-x86_64.upa: o arquivo foi alterado (o SHA-256 não bate com o índice assinado). Nada mudou no sistema
```

## 14.5 No computador: receitas, chaves e o disco do repositório

- `pacotes/receitas/<nome>.toml` diz como montar cada pacote: nome, versão, descrição, o programa do workspace (em `sistema/`, ou `apps/` para os apps) que vai para `bin/`, se é essencial e as dependências. O `base` leva `comandos_do_base = true` (os comandos dele viram ligações). O `exemplo-adulterado` leva `adulterado = true`: o `xtask` troca um byte do `.upa` depois de assinar o índice, para o `upa` ter o que recusar.
- `cargo xtask empacotar` compila os programas, monta os `.upa`, o índice e as assinaturas em `target/upaon/pacotes/<arq>/` e grava o disco `target/upaon/repositorio-<arq>.img`. O `compilar`, o `rodar` e o `testar` já fazem isso. O número do índice são os segundos desde 1970, então cresce a cada vez.
- As chaves de desenvolvimento ficam em `target/upaon/chaves/` (`raiz.chave` e `publicacao.chave`, fora do git) e são criadas na primeira vez. A chave raiz pública vai para o `upa` na compilação (`UPAON_CHAVE_RAIZ`). Se as chaves forem apagadas, o `upa` de um disco antigo não confia mais no repositório novo: `cargo xtask disco-novo` resolve.
- `upa-assinar` (`ferramentas/upa-assinar`) faz o mesmo à mão: `chave nova`, `chave publica`, `assinar` e `conferir`. As chaves de verdade (a raiz fora do computador, a de publicação no GitHub Actions) estão descritas em `pacotes/chaves/LEIA.md` e na [seção 15.6](15-https-e-atualizacao.md#156-publicação-pelo-github-actions). O comando `lista` grava a lista de chaves (`chaves.toml`).
- Os programas agora compilam sem as informações de depuração (`CARGO_PROFILE_*_STRIP`), o que deixou o `base` com meio MiB em vez de 4,7 MiB e a imagem de boot com 17 MiB em vez de 52.

## 14.6 Testes

- **Na partida 1:** o primeiro boot instala a geração 1 e o `upa lista` mostra os pacotes. Depois, o teste confere cada passo:
  - `ola` não existe;
  - `upa instalar ola` sem a raiz é recusado;
  - `elevar upa instalar ola` cria a geração 2, e o `ola` roda;
  - `elevar upa remover ola` cria a geração 3, e o `ola` some;
  - `upa remover base` é recusado;
  - `elevar upa voltar` volta para a geração 2, e o `ola` roda de novo;
  - o `exemplo-adulterado` é recusado, e a geração 2 continua em uso;
  - `upa verificar` confere tudo.
- **Na partida 2:** depois de desligar, a geração 2 continua em uso, e o `e2fsck` aceita o disco com as ligações.
- **No computador:** a `libupa` tem testes do formato, da cadeia de assinaturas (índice alterado, raiz errada, índice assinado pela raiz), do pacote com um byte trocado e do resolvedor. Rodam no `cargo xtask testar` junto com os do `xtask` (que confere o disco do repositório com o `e2fsck`) e os do `upa-assinar`.

## 14.7 Ficou para depois

- A validade do índice com data e as chaves de verdade (Etapa 9). O repositório pela internet já existe: [documento de HTTPS e atualização](15-https-e-atualizacao.md).
- Instalar o núcleo e o `farol` por pacote, e as gerações no menu de boot. (Feito na Etapa 9: ver o [gerenciador de boot](16-gerenciador-de-boot.md).)
- `upa limpar` (apagar gerações e pacotes antigos), `upa buscar` e `upa info`.
- As ações declaradas dos pacotes (registrar um serviço, criar uma conta de sistema).
- O resolvedor PubGrub, quando houver muitos pacotes com dependências.
