---
koma: 1
title: koma ツアー
accent: #c8102e
---

--- title

# koma の機能一覧

各スライドのソースは `examples/tour.md` にあります。

---

## Markdown の基本

::: columns
::: col
```md
## 見出し

ふつうの段落。**太字**、*強調*、
`コード`、[リンク](https://example.com)。

- 箇条書き
  - 入れ子もできる
1. 番号つき
```
:::
::: col
**太字**、*強調*、`コード`、[リンク](https://example.com)。

- 箇条書き
  - 入れ子もできる
1. 番号つき
:::
:::

---

## スライドの区切りとレイアウト

`---` の後ろにレイアウト名を書きます。

| 区切り | 使いどころ |
|:--|:--|
| `---` | ふつうのスライド。上から順に積む |
| `--- title` | 表紙。見出しと段落を中央に |
| `--- section` | 章の扉。アクセント色の背景 |
| `--- two-col {ratio="3:2"}` | `::: left` と `::: right` の 2 段組 |
| `--- center` | 全体を中央に寄せる |

`--- {bg=#203040 .nonum}` で、スライドごとに背景色を変えたりページ番号を消したりできます。

---

## 属性

::: columns {gap=48}
::: col {w=1.1}
```md
重要なのは [ここ]{.mark} と
[ここ]{.accent}、
[補足]{.muted}、[任意の色]{color=#2f6fde}。

小さめの段落 {.small}

中央寄せの段落 {align=center}
```
:::
::: col
重要なのは [ここ]{.mark} と [ここ]{.accent}、[補足]{.muted}、[任意の色]{color=#2f6fde}。

小さめの段落 {.small}

中央寄せの段落 {align=center}
:::
:::

---

## ステップ表示

::: columns
::: col
```md
- まず問題 {.step}
- 次に原因 {.step}
- 最後に解決策 {.step}
```

非表示の間も領域は確保されます。
:::
::: col
- まず問題 {.step}
- 次に原因 {.step}
- 最後に解決策 {.step}
:::
:::

---

## コードの行強調

```rust {hl="1|3-4|6"}
pub fn place(&mut self, n: &Node, r: Rect) -> LNode {
    // 親が幅を提案し、子が大きさを返す
    let inner = r.inset(n.boxm.pad);
    let sizes = self.vstack_sizes(n, inner.w, Some(inner.h));
    // 隠れたステップも場所は取る → 何も動かない
    out.children.push(self.place(c, cr));
}
```

````md
```rust {hl="1|3-4|6"}
````

---

## 表

| 出力 | ステップ | 移動アニメーション | テキスト |
|:--|:-:|:-:|:--|
| PDF | ページに展開 | なし | 選択できる実テキスト |
| HTML | そのまま | あり | グリフの輪郭 |
| PNG | 1 枚ずつ | なし | ラスタ |

```md
| 出力 | ステップ |
|:--|:-:|
| PDF | ページに展開 | {.step}
```

列幅は内容から決まります。行末の `{.step}` で行ごとに表示できます。

---

--- two-col {ratio="3:2"}

## 画像

::: left
![PNG・JPEG・SVG を置ける](bench.png){.caption}
:::

::: right
```md
![説明](bench.png){.caption}
```

- 形式は PNG・JPEG・SVG
- 残りの高さに合わせて縮小
- SVG 内の文字はデッキのフォントで描画
:::

---

## callout と columns

::: columns
::: col
::: callout {kind=tip title="ヒント"}
`kind` は note・tip・warn。
:::

::: callout {kind=warn}
`title` を省くと種類名が見出しになります。
:::
:::
::: col
```md
::: callout {kind=tip title="ヒント"}
本文
:::

::: columns
::: col {w=2}
左（幅 2）
:::
::: col
右（幅 1）
:::
:::
```
:::
:::

---

## canvas

::: canvas {h=250}
:: box {#src x=0 y=60 w=220} Markdown
:: box {#ir x="#src.right + 90" y=60 w=240 .accent} Layout IR
:: box {#pdf x="#ir.right + 90" y=0 w=200 .muted} PDF
:: box {#png x="#ir.right + 90" y="#pdf.bottom + 20" w=200 .muted} HTML / PNG
:: arrow {from=#src.right to=#ir.left}
:: arrow {from=#ir.right to=#pdf.left .muted}
:: arrow {from=#ir.right to=#png.left .muted}
:: text {x="#ir.left" y="#ir.bottom + 50" w=520 .muted .step} 位置は他の要素の辺からの相対で指定
:::

```md
:: box {#ir x="#src.right + 90" y=60 w=240 .accent} Layout IR
:: arrow {from=#src.right to=#ir.left}
```

---

## 数式

文中は `$...$`：$x_{n+1} = x_n^2$、$A \rightarrow B$、$O(n \log n)$。

$$
\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}, \qquad
\text{速度} = \frac{\text{距離}}{\text{時間}}, \qquad
f(x) = \begin{cases} x & (x \ge 0) \\ -x & (x < 0) \end{cases}
$$

独立行は `$$ ... $$`。記法は LaTeX の数式モードです。

---

## 参照

::: columns
::: col
- 行分割は UAX #14[^uax14] に従う
- 数式は OpenType の MATH テーブル[^math]で組む
- 番号はデッキ全体で引用順に振られます
:::
::: col
```md
UAX #14[^uax14] に従う

[^uax14]: Unicode Line Breaking ...
```
:::
:::

[^uax14]: Unicode Line Breaking Algorithm (UAX #14), https://www.unicode.org/reports/tr14/
[^math]: OpenType MATH table, https://learn.microsoft.com/en-us/typography/opentype/spec/math

---

## fit

::: fit
- `::: fit` で包んだ部分だけが縮小されます
- 縮小率は 100%・90%・80%・70%・60% の順に試します
- 縮小した場合は診断に縮小率が出ます
- 60% でも入らない場合ははみ出し量を報告します
- `::: fit` の外は縮小されません
- 中には通常のブロックをそのまま書けます
- 文字サイズと間隔が同じ比率で縮みます
:::

---

## 診断

```text
error: math: unknown command `\fracc`
  --> talk.md:12:9
   |
12 | 速度は $\fracc{d}{t}$ で求まる
   |         ^^^^^^

warning: slide 4: 14px text is hard to read when projected
  = hint: keep text at 16px or more on a 1280px-wide slide
```

検査項目：構文、はみ出し、未知の属性、存在しない id、文字サイズ、コントラスト。

---

## 出力と発表

- `koma build talk.md` の既定の出力は PDF・HTML・JSON。`--png` `--svg` も指定可能
- HTML の操作：→ / Space で次へ、← で前へ、N でノート、F で全画面
- 連続するスライドで同じ `#id` を持つ要素は、HTML では位置が補間される
- PDF ではステップごとに 1 ページ。`--handout` で 1 スライド 1 ページ

::: notes
発表者ノート。HTML では N キーで表示。
:::

--- section

# リファレンス

`docs/reference.md`
