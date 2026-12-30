# 22. Fontes

Até a Etapa 12e, o Upaon tinha uma fonte só, a `font8x8`, de 8 por 8 pontos e de domínio público, ampliada na tela. Este documento diz como o Upaon passou a ter fontes de verdade, com curvas, decidido pelo Rayan em 26/12/2026 e feito em 30/12/2026.

## O pacote de fontes

As fontes chegam num pacote `.upa` próprio, o `fontes`, junto com o texto TrueType da `zinidtech-desenho` 0.2, na Etapa 12e, o visual do Upaon ([documento 6](06-etapas.md)). Os arquivos ficam em `/sistema/atual/dados/fontes/`, e a `libtela` desenha o texto com eles.

- **O pacote:** a receita `pacotes/receitas/fontes.toml` é a primeira só de dados: em vez de um programa, ela leva todos os arquivos de `pacotes/fontes/` para `dados/fontes/`. A imagem também leva os mesmos arquivos em `/sistema/atual/dados/fontes/`, para a sessão de teste e o instalador terem as fontes antes de instalar. Os arquivos, as versões, de onde vieram e o SHA-256 de cada um estão em `pacotes/fontes/LEIA.md`.
- **O que entra:** Inter Regular e SemiBold, Noto Sans Regular e JetBrains Mono Regular, uns 1,5 MiB. As fontes CJK da Noto ficam para depois, porque são OpenType com contornos CFF, que a `zinidtech-desenho` ainda não lê.
- **Na `libtela`:** o módulo `letras` lê cada fonte na primeira vez que um programa escreve com ela e guarda as letras já desenhadas por tamanho. `Superficie::texto` continua com a mesma conta de antes (a linha de `8 × escala` pontos), agora com a Inter; `texto_mono` escreve o Terminal com a JetBrains Mono; e `escrever` escreve em qualquer tamanho e estilo (normal, título ou mono). A Noto Sans entra sozinha para as letras que a Inter não tem.
- **Sem o pacote:** se as fontes não estiverem lá (um disco antigo, um arquivo estragado), o texto volta para a `font8x8`, e o `vitral` avisa no registro.
- **A biblioteca:** a `zinidtech-desenho` é um repositório privado, presa na tag `v0.2.0`. O CI baixa com uma chave só de leitura (uma "deploy key" no repositório dela, com a outra metade no segredo `DESENHO_CHAVE_SSH` do `upaon-os`), preparada por `ferramentas/chave-desenho.sh`. Para compilar no seu computador, o git precisa ter acesso a ela (`.cargo/config.toml` manda o Cargo usar o git do sistema).

| Uso | Fonte | Licença |
|---|---|---|
| Interface (barra, menus, janelas, apps) | Inter | SIL Open Font License 1.1 |
| Acentos raros e outras línguas e escritas | Noto (Noto Sans e as famílias de cada escrita, como a Noto Sans CJK) | SIL Open Font License 1.1 |
| Terminal e editor de código | JetBrains Mono | SIL Open Font License 1.1 |

As licenças foram conferidas nos repositórios oficiais em 26/12/2026: `rsms/inter`, `notofonts` e `JetBrains/JetBrainsMono`. Nenhuma das três declara nome reservado, mas isso deve ser conferido de novo na versão que entrar no pacote.

A `font8x8` continua como fonte de emergência: o núcleo, o `arranque`, a tela de erro e o monitor do núcleo seguem com ela, porque precisam escrever antes de existir disco ou pacote.

## Um sistema fechado com fontes OFL

A OFL deixa usar as fontes num sistema fechado (proprietário) sem abrir o código do Upaon. A regra vale para as fontes, não para os programas que as usam. As condições ficam assim no Upaon:

- **Aviso:** a licença e os créditos de cada fonte vão dentro do pacote `fontes` (um arquivo `LICENCA-<fonte>.txt` por família) e aparecem numa tela de licenças, nas Configurações ou no "Sobre o Upaon".
- **Venda:** a fonte nunca é vendida sozinha. Vender o sistema, ou um aparelho, com ela dentro pode.
- **Mudanças:** uma fonte alterada continua OFL. Se a fonte original declarar um nome reservado, a versão alterada precisa ganhar outro nome. O mais simples é não alterar as fontes e só escolher os pesos e as escritas que entram no pacote.
- **Conferência:** antes de vender o Upaon, um advogado deve conferir a lista completa de componentes e licenças, não só as fontes.

## Depois

Uma fonte própria da ZinidTech, para dar cara à marca, fica como ideia para depois. Ela entraria no mesmo pacote, ao lado das fontes abertas.
