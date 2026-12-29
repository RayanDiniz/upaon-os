# 22. Fontes

Hoje o Upaon tem uma fonte só, a `font8x8`, de 8 por 8 pontos e de domínio público. Ela vive dentro do núcleo, do `arranque` e da `libtela`, e na tela é só ampliada. Este documento diz como o Upaon passa a ter fontes de verdade, com curvas, decidido pelo Rayan em 26/12/2026.

## O pacote de fontes

As fontes chegam num pacote `.upa` próprio, o `fontes`, junto com o texto TrueType da `zinidtech-desenho` 0.2, na Etapa 12e, o visual do Upaon ([documento 6](06-etapas.md)). Os arquivos ficam em `/sistema/atual/dados/fontes/`, e a `libtela` desenha o texto com eles.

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
