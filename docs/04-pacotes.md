# 4. Gerenciador de pacotes `upa`

> Desde a Etapa 8, o formato, as assinaturas, as gerações e o repositório local deste documento existem. O que ficou diferente e o que falta estão no [documento de pacotes e gerações](14-pacotes-e-geracoes.md).

O `upa` instala, atualiza e remove programas. O próprio sistema (núcleo, shell, comandos básicos) também é distribuído em pacotes, então atualizar o Upaon é o mesmo que atualizar qualquer programa.

## 4.1 O pacote `.upa`

Um arquivo `.upa` é um `tar` comprimido com zstd:

```
editar-0.2.0-aarch64.upa
├── MANIFESTO.toml
└── arquivos/
    ├── bin/editar
    └── dados/ajuda/editar.txt
```

Exemplo de `MANIFESTO.toml`:

```toml
nome = "editar"
versao = "0.2.0"
arquitetura = "aarch64"
descricao = "Editor de texto de tela cheia"
licenca = "MIT"

[dependencias]
libterminal = ">=0.3, <0.4"

[conflitos]
# pacotes que não podem estar instalados junto

[arquivos]
"bin/editar" = { sha256 = "9f2c...", modo = "0755" }
"dados/ajuda/editar.txt" = { sha256 = "41ab...", modo = "0644" }

[acoes]
# ações declaradas, nunca scripts livres
servicos = []          # serviços do farol que o pacote traz
contas = []            # contas de sistema que o pacote precisa
```

Decisões:
- **Sem scripts de instalação.** No Linux, pacotes podem rodar scripts como raiz na instalação, e isso é uma porta de entrada para ataques. No Upaon, o pacote só pode declarar ações de uma lista fechada (registrar serviço, criar conta de sistema), e o `upa` executa.
- **Versões no formato semver** (`maior.menor.correção`) e intervalos de versão nas dependências.
- **Hash de cada arquivo no manifesto**, para o `upa verificar` achar arquivos alterados depois de instalados.

## 4.2 Como uma instalação acontece

1. Lê o índice local do repositório (baixado no último `upa atualizar`) e confere a assinatura dele.
2. Resolve as dependências e mostra o que vai ser instalado, com o tamanho, e pede confirmação.
3. Baixa os `.upa` para `/estado/upa/cache/` e confere o SHA-256 de cada um contra o índice assinado.
4. Descompacta cada pacote em `/pacotes/<nome>/<versão>/`.
5. Monta uma geração nova em `/sistema/geracoes/<n+1>/`, com links para as versões escolhidas.
6. Troca o link `/sistema/atual` para a geração nova de uma vez só.
7. Executa as ações declaradas e grava a mudança no diário.

Se qualquer passo antes do 6 falhar, nada mudou no sistema em uso.

## 4.3 Resolução de dependências

- Uma versão de cada pacote por geração. Isso mantém tudo previsível.
- No começo, um resolvedor simples que tenta a maior versão compatível e volta atrás quando dá conflito.
- Quando a lista de pacotes crescer, troca para o algoritmo PubGrub (crate `pubgrub`, o mesmo usado pelo gerenciador do Dart e por ferramentas Python), que explica em português claro por que uma combinação não funciona.

## 4.4 Assinatura e confiança

| Chave | Onde fica | O que assina | Validade |
|---|---|---|---|
| **Chave raiz** | Fora da internet: pendrive ou cofre de senhas do Rayan | Só a lista de chaves de publicação | Longa; troca é rara |
| **Chave de publicação** | Segredo do GitHub Actions | O índice do repositório | 1 ano, renovada com a chave raiz |

- Algoritmo **Ed25519**: chaves pequenas, assinatura rápida e boa biblioteca em Rust sem sistema operacional.
- A chave raiz pública vem gravada no pacote `upa` e em `/config/upa/chaves/`.
- O índice assinado traz o SHA-256 de cada `.upa`. Assim basta assinar o índice, não cada pacote.
- O índice tem **número de versão e data de validade**. O `upa` recusa um índice mais velho que o que já tem (impede alguém de servir uma versão antiga com falha conhecida) e avisa quando o índice venceu (impede alguém de congelar as atualizações).
- Se a chave de publicação vazar, a chave raiz assina uma lista nova que a revoga, e o próximo `upa atualizar` deixa de confiar nela.

Esse modelo é uma versão simplificada do TUF (The Update Framework), usado em grandes repositórios de pacotes.

## 4.5 Onde ficam os pacotes: a estratégia de repositório

Três opções avaliadas:

| Opção | Custo | Vantagem | Problema |
|---|---|---|---|
| Binários dentro do próprio git | Zero | Simples | O repositório fica pesado para sempre; o git não foi feito para isso |
| **GitHub Releases + GitHub Pages** | Zero | CDN do GitHub, sem servidor para manter, tudo ao lado do código | Depende do GitHub; o Upaon precisa falar HTTPS |
| Servidor próprio (VPS da ZinidTech) | O da VPS | Controle total; pode servir HTTP simples | Manutenção, banda e segurança da máquina |

**Recomendação: usar o próprio repositório `upaon-os`, sem colocar binário no git.**

```
upaon-os (este repositório)
├── pacotes/receitas/editar.toml    → receita: como compilar e empacotar
├── GitHub Actions                   → compila as receitas que mudaram, gera os .upa de aarch64 e x86_64
├── Releases (tag pacotes-AAAA.MM.DD) → guarda os arquivos .upa
└── GitHub Pages (branch gh-pages)    → indice.toml + indice.sig, assinados
```

O endereço do repositório fica em `/config/upa/repositorio.toml` (desde a Etapa 9; o comando `upa repositorio` mostra e troca):

```toml
endereco = "https://rayandiniz.github.io/upaon-os/{arquitetura}"   # aarch64 ou x86_64
```

Por que é seguro trocar de servidor depois: o `upa` confia na **assinatura**, não no endereço. Um espelho na VPS da ZinidTech (por exemplo, um subdomínio `pacotes.` do site) pode servir exatamente os mesmos arquivos, e o `upa` aceita porque a assinatura bate. Se o GitHub sair do ar ou mudar as regras, basta apontar para o espelho.

O GitHub só entrega arquivos por HTTPS, e o Upaon tem TLS desde a Etapa 9 ([documento de HTTPS e atualização](15-https-e-atualizacao.md)). O repositório local, uma pasta num segundo disco montada no QEMU com os mesmos `indice.toml` e `.upa`, continua sendo o padrão nos testes. O formato é o mesmo, só muda de onde vem.

## 4.6 Receita de pacote

```toml
# pacotes/receitas/editar.toml
nome = "editar"
versao = "0.2.0"
fonte = { caminho = "sistema/editar" }     # código deste repositório
compilar = "cargo"                          # o xtask sabe compilar crates Rust para o Upaon
instalar = [
  { de = "editar", para = "bin/editar", modo = "0755" },
  { de = "ajuda.txt", para = "dados/ajuda/editar.txt" },
]
dependencias = { libterminal = ">=0.3, <0.4" }
```

`cargo xtask empacotar editar` gera o `.upa` localmente, igual ao que o GitHub Actions gera.

## 4.7 Falhas de segurança nas bibliotecas dos apps

Um app do Upaon leva dentro, já compiladas, as bibliotecas que usa (as dependências do Cargo, com a versão presa no `Cargo.lock`). Por isso, uma correção numa biblioteca só chega ao aparelho quando o app é compilado de novo. Em vez de só bloquear o app, o que travaria o trabalho de alguém por causa de uma falha pequena, o Upaon trata isso em quatro camadas (decidido em 26/12/2026):

1. **A lista do que vai dentro.** Cada `.upa` traz no `MANIFESTO.toml` a lista das bibliotecas e versões com que foi compilado, tirada do `Cargo.lock` pelo `xtask`. Ela entra no hash do pacote, que o índice assinado cobre, então ninguém consegue trocá-la sem quebrar a assinatura.

   ```toml
   [bibliotecas]
   rustls = "0.23.31"
   ed25519-dalek = "2.2.0"
   ```

2. **A lista de falhas conhecidas.** O repositório publica `falhas.toml`, assinado pela chave de publicação como o índice, com as versões que têm falha de segurança, a gravidade (leve, grave ou crítica) e se a falha já está sendo explorada. A base é o banco do RustSec, o mesmo do `cargo audit`, mais as falhas achadas nas bibliotecas da própria ZinidTech.

3. **A conferência no `upa atualizar`.** O `upa` cruza as bibliotecas de cada app instalado com a lista de falhas e age de acordo com a gravidade:

   | Gravidade | O que acontece até o app ser atualizado |
   |---|---|
   | Leve | Um aviso no `upa atualizar` e nas configurações do app |
   | Grave | O app perde as permissões que a falha alcança, como a internet ou o acesso aos arquivos da pessoa, e ela é avisada |
   | Crítica e já explorada | O app fica bloqueado, e a pessoa vê o motivo |

   Quando sai uma versão corrigida, o `upa atualizar` instala e o app volta ao normal sozinho.

4. **A recompilação automática.** Nos apps da ZinidTech, quando uma biblioteca recebe correção, o GitHub Actions recompila e publica uma versão nova de cada app que a usa. Assim a correção chega rápido, e o bloqueio quase nunca precisa acontecer.

Por baixo de tudo, cada app roda com permissões limitadas ([seção 5.4](05-seguranca.md#54-apps)), então mesmo uma falha que ainda não foi corrigida tem pouco alcance. Entra na [Etapa 15](06-etapas.md#etapa-15--apps-de-terceiros), junto com as permissões dos apps e a loja.

### Como funciona (Etapa 15, parte 5)

- **A lista.** O `falhas.toml` tem um `versao` (que só cresce: o `upa` recusa uma lista mais velha que a última que usou) e uma seção `[[falha]]` por falha: `id`, `biblioteca`, `titulo`, `gravidade` (`leve`, `grave` ou `critica`), `explorada`, `corrigidas` e `sem_falha` (as versões sem a falha, como no RustSec) e `alcanca` (as permissões que a falha alcança; vazia quer dizer todas). Vai assinado em `falhas.sig` pela chave de publicação, com a mesma lista de chaves do índice.
- **Do RustSec.** `upaon-loja falhas-do-rustsec <advisory-db> <falhas.toml>` lê uma cópia do banco do RustSec: a nota CVSS 3 dá a gravidade (9 ou mais, crítica; de 7 a 9, grave; abaixo, leve; sem nota, grave), os avisos só informativos de código inseguro (`unsound`) entram como leves, e os de biblioteca sem manutenção e os retirados ficam de fora. O RustSec não diz se a falha já é explorada: isso a ZinidTech marca à mão. O `cargo xtask publicar` leva `pacotes/falhas.toml`, se existe, para o repositório de verdade.
- **No aparelho.** O `upa atualizar` baixa a lista do repositório do sistema, confere a assinatura e guarda em `/sistema/upa/falhas.toml`. A cada geração nova (instalar, atualizar, remover, a loja, o modo desenvolvedor ou voltar), o `upa` cruza a lista com as `[bibliotecas]` do manifesto de cada pacote e escreve o que cada app perde em `restricoes.toml`, na pasta da geração (`/sistema/atual/restricoes.toml`), e avisa: `Aviso: ola-loja: sem internet até ser atualizado (biblioteca-de-teste 0.1.0, falha grave ...)`. Quando a versão corrigida entra, avisa que o app voltou ao normal. Como o arquivo fica na geração, voltar para uma geração antiga traz as restrições dela. `upa falhas` mostra a lista e o que vale agora.
- **O `vitral`.** Um app com a internet tirada recebe não quando pede, sem a pergunta, e a pessoa vê uma notificação de Segurança com o motivo; os acessos do núcleo saem sem a rede. Um app bloqueado (falha crítica já explorada) não abre, e a notificação diz por quê. Nas Configurações, na seção Apps, a permissão aparece desligada, com o motivo, e não dá para ligar até o app ser atualizado.
- **A loja.** A curadoria recusa um app com uma biblioteca de falha grave ou crítica ([seção 27.3](27-loja.md#273-a-curadoria-automática)).
- **O teste.** O repositório atualizado da partida 3 traz uma lista que marca a `biblioteca-de-teste` 0.1.0 do `ola-loja` (instalado pela Loja na partida 2p) como grave. O `upa atualizar` avisa e tira a internet; o `upa loja instalar ola-loja` instala o 0.2.0, recompilado com a 0.1.1, e a internet volta.
