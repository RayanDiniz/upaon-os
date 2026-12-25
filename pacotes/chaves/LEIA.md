# Chaves de verdade do repositório

Esta pasta guarda só a parte **pública** das chaves do repositório publicado
(https://rayandiniz.github.io/upaon-os). O `cargo xtask publicar`, rodado
pelo GitHub Actions (`.github/workflows/publicar.yml`), usa estes arquivos:

| Arquivo | O que é |
|---|---|
| `raiz.publica` | A chave raiz pública, em hexadecimal. Vai gravada no `upa` das imagens publicadas. |
| `chaves.toml` | A lista de chaves de publicação (as que podem assinar o índice). |
| `chaves.toml.sig` | A assinatura de `chaves.toml` pela chave raiz. |

As chaves **secretas** nunca entram no git:

- `raiz.chave` fica fora do computador do dia a dia (um pendrive guardado e
  uma cópia de segurança). Só é usada para assinar `chaves.toml`, o que é
  raro: quando entra ou sai uma chave de publicação.
- `publicacao.chave` fica só no segredo `UPAON_CHAVE_PUBLICACAO` do GitHub
  Actions (e numa cópia de segurança guardada com a raiz).

Se a chave de publicação vazar: crie outra, troque a lista (`chaves.toml`)
sem a antiga, assine com a raiz e troque o segredo. Os aparelhos passam a
recusar índices assinados pela antiga. Se a raiz vazar, só uma imagem nova
(com outra raiz) resolve; por isso ela fica guardada fora do computador.

## Criar as chaves (uma vez)

No computador, dentro do repositório clonado:

```sh
mkdir -p ~/upaon-chaves
cargo run -p upa-assinar -- chave nova ~/upaon-chaves/raiz.chave
cargo run -p upa-assinar -- chave nova ~/upaon-chaves/publicacao.chave
cargo run -p upa-assinar -- chave publica ~/upaon-chaves/raiz.chave > pacotes/chaves/raiz.publica
cargo run -p upa-assinar -- lista pacotes/chaves/chaves.toml publicacao-1 ~/upaon-chaves/publicacao.chave
cargo run -p upa-assinar -- assinar ~/upaon-chaves/raiz.chave pacotes/chaves/chaves.toml
```

Depois, `git add pacotes/chaves` (só os três arquivos públicos), e no GitHub:
**Settings → Secrets and variables → Actions → New repository secret**, com
o nome `UPAON_CHAVE_PUBLICACAO` e o conteúdo de `~/upaon-chaves/publicacao.chave`.

## Publicar uma versão nova de um pacote

Aumente a versão na receita (`pacotes/receitas/<nome>.toml`), faça o merge
na `main`, e o GitHub Actions publica. O `upa atualizar` dos aparelhos só
troca um pacote por uma versão maior.
