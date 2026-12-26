# 15. HTTPS e atualização pela internet

Desde a primeira parte da Etapa 9, o Upaon lê a data do relógio do aparelho, sorteia números bons para criptografia, baixa arquivos por HTTPS (TLS 1.3) e atualiza os pacotes de um repositório na internet com `upa atualizar`. Este documento descreve essas peças. Na segunda parte, o GitHub Actions passou a publicar o repositório e as imagens de teste (15.6). Na terceira parte, os programas e o núcleo passaram a ir para endereços sorteados (ASLR e KASLR, na [seção 13.5](13-usuarios.md#135-proteções-do-processador)). Na última parte, o Upaon passou a ligar por um gerenciador de boot próprio, que confere a assinatura do núcleo de cada geração ([gerenciador de boot](16-gerenciador-de-boot.md)).

## 15.1 O relógio

Um certificado só vale entre duas datas, então o HTTPS precisa saber que dia é hoje.

| Arquitetura | De onde vem a data |
|---|---|
| x86_64 | O relógio CMOS do PC (portas `0x70` e `0x71`), em BCD ou binário, 12 ou 24 horas, com o século no registro `0x32` quando existe |
| aarch64 | O PL031, achado na árvore de dispositivos (`arm,pl031`); o registro 0 tem os segundos desde 1970 |

O núcleo lê o relógio uma vez no boot e escreve `Relógio: AAAA-MM-DD HH:MM:SS UTC` no diário. Depois, a hora é a do boot mais os tiques do temporizador (`tempo::agora()`). A chamada de sistema 41, `relogio()`, devolve os segundos desde 1970, e o comando `data` (atalho `date`) mostra a data em UTC. Sem relógio, `relogio()` devolve erro e o HTTPS recusa todos os certificados, com uma mensagem dizendo isso.

## 15.2 Números sorteados

A chamada 39, `aleatorio`, agora serve para chaves de criptografia:

- A fonte de entropia é o **virtio-rng** do QEMU (PCI `0x1005` ou `0x1044`), que o QEMU alimenta com o `/dev/urandom` do computador. Num aparelho real, entra o gerador do próprio chip (RDRAND/RDSEED no x86_64, RNDR ou o gerador do SoC no ARM).
- Por cima dela roda um gerador **ChaCha20** com troca de chave a cada pedido (*fast key erasure*): quem descobrir o estado atual não consegue voltar aos números já entregues. A cada 64 pedidos, mais 32 bytes do virtio-rng entram na chave, e o contador do processador entra em todo pedido.
- O teste do núcleo confere o ChaCha20 contra o vetor da RFC 8439.
- Sem virtio-rng, o núcleo avisa no boot que o sorteio não serve para chaves nem para o TLS, e usa só o contador do processador, como antes.

## 15.3 A biblioteca `libhttp`

`libs/libhttp` é o HTTP/1.0 e o HTTPS dos programas (`baixar` e `upa`):

- O TLS é o [`rustls`](https://github.com/rustls/rustls) 0.23 sem `std`, pela API "sem buffer" (o `rustls` diz o que precisa, e a `libhttp` lê e escreve na conexão TCP). Só TLS 1.3.
- A criptografia vem dos crates RustCrypto (`rustls-rustcrypto`): AES-GCM, ChaCha20-Poly1305, X25519, P-256, P-384, RSA e Ed25519, sem SIMD, porque os alvos do Upaon compilam sem SSE e sem NEON (os `--cfg ..._force_soft` em `.cargo/config.toml`).
- Os certificados raiz são os da Mozilla (`webpki-roots`), embutidos no programa, mais os `.pem` de `/config/certificados/`. Lá o administrador pode juntar uma autoridade própria.
- A validade do certificado é conferida com o relógio do aparelho (15.1), e os números do TLS vêm do `aleatorio` (15.2).
- Um redirecionamento de `https://` para `http://` é recusado.
- Os erros vêm em palavras: "o certificado de X não é de uma autoridade confiável", "o certificado de X venceu (ou a data do aparelho está errada: veja o comando data)", "o certificado não é de X".

`baixar https://...` usa a `libhttp`. No fim, diz `Baixado: arquivo (N bytes, por HTTPS)`.

As dependências de fora (a criptografia, o zstd e o Argon2) agora compilam sempre otimizadas, também no `cargo xtask testar` (`[profile.dev.package."*"]` no `Cargo.toml`). Sem isso, o aperto de mão do TLS demorava demais dentro do QEMU.

## 15.4 O repositório na internet

`/config/upa/repositorio.toml` diz de onde vêm os pacotes:

```toml
endereco = "https://rayandiniz.github.io/upaon-os/{arquitetura}"   # ou
pasta = "/repositorio/{arquitetura}"
```

`endereco` vale mais que `pasta`; sem o arquivo, é a pasta padrão, o disco `upaon-pacotes`. O comando `upa repositorio` mostra a origem, e `elevar upa repositorio <https://... ou /pasta>` troca e confere o índice na hora.

A segurança não muda com a internet: a cadeia de assinaturas, o SHA-256 de cada `.upa` e a recusa de um índice mais velho são os mesmos do repositório local ([seção 14.3](14-pacotes-e-geracoes.md#143-o-pacote-e-o-repositório)). O HTTPS esconde o que se baixa e dificulta segurar as atualizações no caminho.

`upa atualizar` baixa o índice e passa cada pacote instalado que tem versão maior no repositório para essa versão, numa geração nova (pergunta antes; `-s` não pergunta). Um repositório com versões mais velhas não faz o sistema voltar. Sem nada novo, diz "Tudo em dia".

```text
upaon:/usuarios/upaon$ elevar upa atualizar --sim
Repositório: https://10.0.2.2:42625 (índice 1798237594)
Vai instalar (18 KiB): ola 0.1.0 → 0.2.0
  ola 0.2.0
Pronto: geração 4 em uso.
```

## 15.5 Testes

Na partida 3 do `cargo xtask testar`, com o `openssl` do computador:

- O `xtask` cria em `target/upaon/tls/` (fora do git) uma autoridade de teste e um certificado de `10.0.2.2` assinado por ela. A imagem de desenvolvimento confia nessa autoridade (`/config/certificados/teste.pem`); a de lançamento (`--release`) não.
- Um `openssl s_server` com TLS 1.3 serve um arquivo, e o `baixar https://` baixa e confere o conteúdo.
- Outro servidor, com um certificado que ninguém assinou, é recusado ("não é de uma autoridade confiável").
- O `xtask` também monta `target/upaon/pacotes/<arq>-atualizado/`: o mesmo repositório, com o `ola` na versão 0.2.0 e um índice mais novo. O teste serve essa pasta por HTTPS, troca o repositório com `upa repositorio`, roda `upa atualizar` e confere a geração 4 com o `ola` 0.2.0. Um segundo `upa atualizar` diz "Tudo em dia".
- Sem o `openssl`, esses passos são pulados com um aviso.

No núcleo, os testes conferem as contas de datas (2026-12-25 22:10:05 são 1.798.236.605 segundos desde 1970, e 29 de fevereiro de 2028) e o ChaCha20.

## 15.6 Publicação pelo GitHub Actions

`.github/workflows/publicar.yml` roda `cargo xtask publicar` a cada merge na `main` e publica o resultado no GitHub Pages (https://rayandiniz.github.io/upaon-os):

- `/<arq>/`: o repositório de pacotes (`chaves.toml`, `chaves.sig`, `indice.toml`, `indice.sig` e os `.upa`), compilado em modo de lançamento e sem o pacote adulterado do teste.
- `/imagens/`: a imagem do Desktop (`upaon-desktop-x86_64.iso`, desde a Etapa 11), a de teste no QEMU aarch64 (`upaon-qemu-aarch64.iso`) e o `SHA256SUMS`, assinado com a chave de publicação.
- `/index.html`: a página de baixar, separada por edição.

As imagens publicadas levam no `upa` a chave raiz de verdade (`pacotes/chaves/raiz.publica`), não trazem a autoridade de certificados do teste e já apontam o `upa` para o repositório do site. Numa tag `v*`, as imagens e os pacotes vão também para os Releases.

As chaves de verdade são do dono do projeto: a raiz fica fora do computador e do GitHub, e a de publicação só no segredo `UPAON_CHAVE_PUBLICACAO`. O passo a passo está em `pacotes/chaves/LEIA.md`. Sem as chaves, o fluxo avisa e não publica nada. O `xtask` confere a cadeia (a raiz assina a lista, a chave de publicação está na lista) antes de compilar.

Para publicar uma versão nova de um pacote, aumenta-se a versão na receita; o `upa atualizar` só troca um pacote por uma versão maior.

## 15.7 Ficou para depois

- Revogação de certificados (OCSP e listas de revogação) e retomada de sessão do TLS.
- TLS 1.2, para servidores antigos que ainda não falam 1.3.
- Acertar o relógio pela rede (NTP) e aviso de índice vencido no `upa`.
- Criptografia no `ponte shell`.
- Na Etapa 9, ainda: o gerenciador de boot próprio.
