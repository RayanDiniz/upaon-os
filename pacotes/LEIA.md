# Pacotes

Cada arquivo em `receitas/` diz como o `cargo xtask empacotar` monta um pacote `.upa`: o nome, a versão, a descrição, o programa de `sistema/<programa>` que vai para `bin/`, se o pacote é essencial (parte do sistema) e as dependências. Uma receita só de dados troca o programa por `pasta` e `destino`: todos os arquivos da pasta deste repositório vão para aquela pasta do pacote (é assim o pacote `fontes`, com os arquivos de `fontes/`). O formato está no [documento de pacotes](../docs/04-pacotes.md).

```sh
cargo xtask empacotar            # os pacotes das duas arquiteturas
cargo xtask empacotar --arq x86_64
```

O resultado fica em `target/upaon/pacotes/<arquitetura>/` (os `.upa`, `indice.toml`, `chaves.toml` e as assinaturas) e no disco `target/upaon/repositorio-<arquitetura>.img`, que o `cargo xtask rodar` e o `testar` põem no QEMU.
