---
title: koma
accent: #c8102e
---

--- title

# koma

コードで書くスライドコンパイラ

---

## なぜ既存ツールは崩れるのか

- Marp は配置をブラウザの CSS に任せていて、**はみ出しが実行時まで分からない** {.step}
- Typst は組版が強いが、ステップや morph を*ページの複製*で表している {.step}
- Pandoc の AST には「どこに置かれたか」の段がない {.step}

::: notes
3つを順に出す。Pandoc の思想自体は正しい、という話につなげる。
:::

---

## パイプライン {#pipe}

::: canvas {h=360}
:: box {#src x=0 y=40 w=200} ソース
:: box {#sem x="#src.right + 70" y=40 w=220} Semantic IR
:: box {#lay x="#sem.right + 70" y=40 w=220 .accent} Layout IR
:: box {#pdf x="#lay.right + 80" y=0 w=180 .muted} PDF
:: box {#html x="#lay.right + 80" y="#pdf.bottom + 16" w=180 .muted} HTML
:: box {#svg x="#lay.right + 80" y="#html.bottom + 16" w=180 .muted} SVG / PNG
:: arrow {from=#src.right to=#sem.left}
:: arrow {from=#sem.right to=#lay.left}
:: arrow {from=#lay.right to=#pdf.left .muted}
:: arrow {from=#lay.right to=#html.left .muted}
:: arrow {from=#lay.right to=#svg.left .muted}
:: text {x="#sem.left" y="#sem.bottom + 40" w=520 .muted .step} レイアウトは一度だけ。出力先は**確定した配置**を受け取るだけ
:::

---

## Layout IR が持つもの

::: canvas {h=420}
:: box {#lay x=0 y=150 w=260 h=110 .accent size=1.3} Layout IR
:: box {#a x=420 y=0 w=520 .ghost} 確定した矩形と、整形済みのグリフ列
:: box {#b x=420 y=110 w=520 .ghost} ロール（見出し・リスト・コード…）
:: box {#c x=420 y=220 w=520 .ghost} ステップごとの不透明度
:: box {#d x=420 y=330 w=520 .ghost} 元のソース位置
:: line {from=#lay.right to=#a.left .muted}
:: line {from=#lay.right to=#b.left .muted}
:: line {from=#lay.right to=#c.left .muted}
:: line {from=#lay.right to=#d.left .muted}
:::

---

## コードも段階的に

```rust {hl="1|3-4|6"}
pub fn place(&mut self, n: &Node, r: Rect) -> LNode {
    // 親が幅を提案し、子が大きさを返す
    let inner = r.inset(n.boxm.pad);
    let sizes = self.vstack_sizes(n, inner.w, Some(inner.h));
    // 隠れたステップも場所は取る → 何も動かない
    out.children.push(self.place(c, cr));
}
```

---

--- two-col {ratio="3:2"}

## 評価

::: left
![コア数とスピードアップ](bench.png){.caption}
:::

::: right
::: callout {kind=tip title="結果"}
16コアで **12.1倍**。ベースラインの約2倍。
:::

- 出力間の差分は [0px]{.mark}
- PDF・HTML・PNG すべて同じ Layout IR から
:::

---

## 出力ごとの違い

| 出力 | ステップ | morph | テキスト |
|:--|:-:|:-:|:--|
| PDF | ページに展開 | なし | 選択できる実テキスト |
| HTML | そのまま | あり | グリフの輪郭 | {.step}
| PNG | 1枚ずつ | なし | ラスタ | {.step}

---

## 図は SVG のまま

![SVG の図もフォントはデッキのものを使う](stack.svg){.caption}

---

## 数式は LaTeX で書く

文中は `$...$`：VM exit$_{[1]}$ のたびにゲスト $\rightarrow$ ホストへ移り、コストは $O(n \log n)$ になる。

$$
\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}, \qquad
A = \begin{pmatrix} a_{11} & a_{12} \\ a_{21} & a_{22} \end{pmatrix}
$$

---

## 量が多いときは明示的に

::: fit
- `::: fit` で包んだときだけ縮む。勝手には縮まない
- 縮めた場合は診断に「80% にした」と出る
- 収まらなければ、どこが何 px はみ出したかをソース位置つきで返す
- 標準のスライドは、書いた順に上から積むだけ
- 何かを足しても、無関係な要素は動かない
- タイトルかどうかは `--- title` の1語で決める
- 拡張は `{}`・`:::`・`--- name` の3形式だけ
:::

--- section

# まとめ
