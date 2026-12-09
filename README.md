# koma

Slide compiler.

Markdown で書いたスライドを PDF・HTML・PNG などに出力します。

[![koma で作ったスライドの例](docs/images/tour.png)](docs/tour.pdf)

機能の紹介スライド: [PDF](docs/tour.pdf)（ソースは [`examples/tour.md`](examples/tour.md)）

- 実行ファイル 1 つで動きます。ビルドにも発表にも Node.js やブラウザのエンジン（Chromium）は要りません
- PDF は koma が直接書き出します。HTML は外部ファイルを読まない 1 ファイルで、ブラウザで開けばそのまま発表できます
- 書くのは Markdown です。koma を持っていない人にも、ソースがそのまま読めます
- 数式は LaTeX 記法で書き、koma が OpenType MATH フォントで組みます
- はみ出し・図の要素の重なり・未知の属性・文字のコントラスト不足などを、ソースの位置を示して報告します
- 参照にラベルを付けると番号が自動で振られ、スライドの下に内容が並びます
- コードの行強調、段階表示（ステップ）、図（canvas）、callout、段組み、日本語の行分割と約物の詰め
- フォントを内蔵しているので、どの環境でも同じ見た目になります

## ほかのツールとの違い

| | koma | Marp | Slidev | Typst |
|:--|:--|:--|:--|:--|
| 書き方 | Markdown と属性 | Markdown と CSS | Markdown と Vue | Typst の言語 |
| ビルドに必要なもの | koma だけ | Node.js（同梱した単体版もある） | Node.js | Typst だけ |
| PDF の作り方 | 直接書き出す | インストール済みのブラウザで印刷 | Chromium（Playwright）で印刷 | 直接書き出す |
| 発表の形式 | HTML 1 ファイル（サーバー不要）、PDF | HTML、PDF | Node.js のサーバー、またはビルドした Web アプリ | PDF |
| ステップ表示 | HTML ではアニメーション、PDF ではページに展開 | HTML のみ | あり | パッケージ（Touying など）でページに展開 |
| 数式 | LaTeX 記法、koma が組む | LaTeX 記法、ブラウザで MathJax・KaTeX | LaTeX 記法、ブラウザで KaTeX | Typst 独自の記法 |
| はみ出し | ソースの位置つきで報告 | 報告しない | 報告しない | 次のページに送られる |
| ソースでの計算 | なし（データだけ） | なし | JavaScript・Vue | Typst の言語で書ける |

Typst はスライドに限らない組版システムで、koma はスライドだけを扱います。koma のソースには計算を書けません。その代わりに、どのスライドがどう配置されたかを koma がすべて把握していて、はみ出し、図の要素の重なり、文字の大きさ・コントラストを検査できます。

## インストール

Nix を使う場合:

```sh
nix run github:petitstrawberry/koma -- build deck.md
```

Cargo を使う場合:

```sh
git clone https://github.com/petitstrawberry/koma
cd koma
cargo install --path .
```

PNG を書き出すには `rsvg-convert`（librsvg）が必要です。Nix 版には同梱されています。

## Quick Start

`deck.md` を作ります。

````md
---
koma: 1
title: はじめてのスライド
---

--- title

# はじめてのスライド

名前

---

## 今日の話

- Markdown で書く
- 数式も書ける: $e^{i\pi} + 1 = 0$
- 出典は UAX #14[^uax14] のように付ける

[^uax14]: Unicode Line Breaking Algorithm (UAX #14), https://www.unicode.org/reports/tr14/

---

## コード

```rust {hl="2"}
fn main() {
    println!("hello");
}
```
````

ビルドします。

```sh
koma build deck.md          # out/deck.pdf, out/deck.html, out/deck.layout.json
koma build deck.md --png    # out/png/deck-01-0.png, ...
koma check deck.md          # 診断だけを表示
koma watch deck.md          # 保存するたびにビルドし、http://127.0.0.1:8000/ で表示
```

HTML は 1 ファイルで完結する発表用のページです。→ キーやクリックで進み、N キーで発表者ノートを表示します。

## ドキュメント

- [`docs/tour.pdf`](docs/tour.pdf): 機能を 1 スライドずつ紹介するサンプルです。ソースは [`examples/tour.md`](examples/tour.md) です。
- [`docs/reference.md`](docs/reference.md): 書き方と設定の一覧です。

## 構成

ソースは次の順に変換されます。

```
Markdown → Semantic IR (sem.rs) → view tree (view.rs) → Layout IR (lir.rs) → PDF / SVG / HTML / PNG / JSON
```

| ファイル | 役割 |
|:--|:--|
| `parse.rs` | Markdown の解析、ステップと参照番号の割り当て |
| `theme.rs` | レイアウトとコンポーネント |
| `text.rs` | フォント、シェーピング、行分割 |
| `math/` | 数式の解析と組版 |
| `layout.rs` | 大きさと位置の決定 |
| `out_pdf.rs` / `out_svg.rs` / `out_json.rs` | 出力 |
| `lint.rs` | 配置結果の検査 |

- 文字のシェーピングと行分割は一度だけ行い、すべての出力が同じグリフ位置を使います。
- PDF はタグ付き PDF です。数式ブロックには LaTeX のソースが代替テキストとして入ります。
- 使ったフォントのファイルはビルドのたびに表示され、`layout.json` にも記録されます。

## 未対応

WASM コンポーネント、数式番号と `\tag`、長いインライン数式の途中での改行、PPTX、GIF・WebP 画像、両端揃え、ぶら下げ組み、和欧間のアキ。

## ライセンス

MIT と Apache-2.0 のデュアルライセンスです（[`LICENSE-MIT`](LICENSE-MIT)、[`LICENSE-APACHE`](LICENSE-APACHE)）。どちらかを選んで利用できます。

内蔵フォントはそれぞれのライセンスに従います（[`fonts/README.md`](fonts/README.md)）。
