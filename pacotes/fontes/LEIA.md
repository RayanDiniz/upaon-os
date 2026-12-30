# Fontes

Os arquivos do pacote `fontes` (receita em `../receitas/fontes.toml`), que vão para `/sistema/atual/dados/fontes/`. A `libtela` escreve com eles; sem eles, volta para a fonte de emergência `font8x8` ([documento 22](../../docs/22-fontes.md)).

| Arquivo | Uso | Versão | De onde veio | SHA-256 |
|---|---|---|---|---|
| `Inter-Regular.ttf` | Interface | 4.1 | `rsms/inter`, release v4.1, `extras/ttf/` | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` |
| `Inter-SemiBold.ttf` | Títulos | 4.1 | o mesmo | `78a843fade9d4612a5567302fb595b56976eb5fcebf4fea5a5912d638bafcde3` |
| `NotoSans-Regular.ttf` | Letras que a Inter não tem | 2.015 | `notofonts/latin-greek-cyrillic`, release NotoSans-v2.015, `unhinted/ttf/` | `f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8` |
| `JetBrainsMono-Regular.ttf` | Terminal | 2.304 | `JetBrains/JetBrainsMono`, release v2.304, `fonts/ttf/` | `a0bf60ef0f83c5ed4d7a75d45838548b1f6873372dfac88f71804491898d138f` |

As três famílias são da SIL Open Font License 1.1, e nenhuma declara nome reservado (conferido em 30/12/2026 nos arquivos de licença destas versões). Cada licença vai no pacote, em `LICENCA-<família>.txt`. Os arquivos estão como vieram, sem nenhuma mudança.

As fontes CJK da Noto (chinês, japonês e coreano) ficam para depois: são OpenType com contornos CFF, que a `zinidtech-desenho` ainda não lê.
