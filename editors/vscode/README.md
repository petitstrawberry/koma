# koma for VS Code

koma のデッキ（Markdown）に、koma の記法の色付け・スニペット・補完を足します。Markdown の拡張として動くので、プレビューなど Markdown の機能はそのまま使えます。数式（`$...$`）の色付けは VS Code 組み込みの Markdown Math が行います。

- `--- レイアウト {属性}`：スライドの区切り、レイアウト名、属性
- `::: 名前 {属性}`：コンポーネント。組み込み（`columns`・`callout`・`notes` など）とプラグイン（`chart.bar` など）で色を分ける
- `{#id .flag key=value}`：見出し・段落・項目・表の行末、画像の直後
- `[文字]{.mark}`：文中の一部への属性
- スニペット：`koma`（新しいデッキ）、`slide`、`columns`、`callout`、`notes`

コードブロック・インラインコード・数式の中は色付けしません。

## 補完

前書きに `koma:` がある Markdown で働きます。

| 場所 | 候補 |
|:--|:--|
| 前書き | 設定のキー、`theme`・`aspect`・`paginate`・`draft` の値 |
| `--- ` の後ろ | レイアウト名 |
| `::: ` の後ろ | コンポーネント名。`koma.toml` から見つかるプラグインのもの（`chart.bar` など）も出ます |
| `:: ` の後ろ | canvas に置くもの（`box`・`text`・`arrow`・`line`） |
| `{` の中 | その要素が受け取るフラグと属性、`kind=`・`align=` の値 |
| `![…](` の後ろ | デッキのフォルダにある画像 |

候補は `koma` コマンドに問い合わせて得ています（`koma complete`）。そのため、候補に出るものは手元の koma がそのまま受け付けるものです。`koma complete` のある版の koma が必要です。`koma` が見つからない場合や古い場合は、候補が出ないだけでエラーにはなりません。

`koma` が `PATH` にない場合は、設定 `koma.path` にコマンドのパスを書きます。Dock などから起動した VS Code は、シェルの `PATH` を引き継がないことがあります。

```json
{ "koma.path": "/Users/you/.cargo/bin/koma" }
```

## インストール

このフォルダを拡張機能のフォルダにリンクして、VS Code を再読み込みします。

```sh
ln -s "$PWD" ~/.vscode/extensions/petitstrawberry.koma-0.2.0
```

VS Code Insiders なら `~/.vscode-insiders/extensions` です。`.vsix` にするなら `npx @vscode/vsce package`。
