# mekuru for VS Code

mekuru のデッキ（Markdown）に、mekuru の記法の色付け・スニペットと、補完・ヒント・エラー表示を足します。Markdown の拡張として動くので、プレビューなど Markdown の機能はそのまま使えます。数式（`$...$`）の色付けは VS Code 組み込みの Markdown Math が行います。

## 色付けとスニペット

- `--- レイアウト {属性}`：スライドの区切り、レイアウト名、属性
- `::: 名前 {属性}`：コンポーネント。組み込み（`columns`・`callout`・`notes` など）とプラグイン（`chart.bar` など）で色を分ける
- `:: box {属性} 文字`：canvas の中の要素（`box`・`text`・`arrow`・`line`）
- `[^ラベル]`：参照
- `{#id .flag key=value}`：見出し・段落・項目・表の行末、画像の直後
- `[文字]{.mark}`：文中の一部への属性
- スニペット：`mekuru`（新しいデッキ）、`slide`、`columns`、`callout`、`notes`

コードブロック・インラインコード・数式の中は色付けしません。

mekuru の記法がどこにあるかは、`mekuru lsp` が決めます（セマンティックトークン）。mekuru のアプリと同じ判定です。このため、拡張は Markdown のセマンティックハイライトを既定で有効にします。`mekuru` が見つからないときは、拡張に含まれる文法が同じ色分けを行います。

## 補完・ヒント・エラー表示

mekuru 本体の言語サーバー（`mekuru lsp`）に接続して動きます。前書きに `mekuru:` がある Markdown だけが対象で、ほかの Markdown には何も出しません。

| 機能 | 内容 |
|:--|:--|
| エラー表示 | ビルドと同じ診断を、入力のたびに該当箇所へ波線で出します。保存していない内容が対象です |
| 補完 | 前書きの設定と値、レイアウト名、コンポーネント名（プラグインのものも含む）、canvas に置くもの、`{…}` の中のフラグ・属性・値、画像のパス |
| ヒント | レイアウト名・コンポーネント名・属性・設定にカーソルを合わせると、その説明を出します |

補完の一覧は、`--- `・`::: `・`{`・`.`・`=` などを打つと自動で出ます。前書きの設定のように行頭から打ちはじめる場所では、Ctrl+Space（macOS では ⌃Space）で出します。VS Code は Markdown では入力中に一覧を自動では出さない設定になっているためです。

候補とヒントは、ビルドのときに検査するのと同じ表から作っています。そのため、候補に出るものは手元の mekuru がそのまま受け付けます。説明の文は、mekuru の診断と同じく英語です。

`mekuru lsp` のある版の mekuru が必要です。`mekuru` が `PATH` にない場合は、設定 `mekuru.path` にコマンドのパスを書きます。Dock などから起動した VS Code は、シェルの `PATH` を引き継がないことがあります。

```json
{ "mekuru.path": "/Users/you/.cargo/bin/mekuru" }
```

### Nix と direnv で使う

Deck を置くリポジトリが `flake.nix` を持つ場合は、mekuru を devShell に加え、direnv で読み込む方法が使えます。mekuru の版がリポジトリごとに固定され、`mekuru.path` の設定は要りません。

```nix
{
  inputs.mekuru.url = "github:petitstrawberry/mekuru";

  outputs = { nixpkgs, mekuru, ... }: {
    devShells.aarch64-darwin.default =
      let pkgs = nixpkgs.legacyPackages.aarch64-darwin; in
      pkgs.mkShell { packages = [ mekuru.packages.aarch64-darwin.default ]; };
  };
}
```

リポジトリの直下に `.envrc` を置き、`direnv allow` を実行します。

```
use flake
```

VS Code には direnv の拡張機能（`mkhl.direnv`）をインストールします。フォルダを開くと devShell の `PATH` が読み込まれ、`mekuru` が見つかります。読み込みより先にサーバーの起動が失敗した場合は、「mekuru: Restart Language Server」を実行します。

mekuru を新しくするには `nix flake update mekuru` を実行します。`mekuru lsp` のない古い版が固定されていると、サーバーは起動しません。

mekuru を更新したあとは、コマンドパレットの「mekuru: Restart Language Server」でサーバーを起動し直せます。

## インストール

Node.js が必要です。このフォルダで `.vsix` を作り、VS Code にインストールします。

```sh
npm install
npm run package
code --install-extension mekuru-0.3.0.vsix
```

VS Code Insiders では `code-insiders` を使います。

開発中は、ビルドしたうえでこのフォルダを拡張機能のフォルダにリンクする方法もあります。

```sh
npm install && npm run build
ln -s "$PWD" ~/.vscode/extensions/petitstrawberry.mekuru-0.3.0
```
