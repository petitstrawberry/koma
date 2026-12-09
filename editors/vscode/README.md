# koma for VS Code

koma のデッキ（Markdown）に、koma の記法の色付けとスニペットを足します。Markdown の拡張として動くので、プレビューなど Markdown の機能はそのまま使えます。数式（`$...$`）の色付けは VS Code 組み込みの Markdown Math が行います。

- `--- レイアウト {属性}`：スライドの区切り、レイアウト名、属性
- `::: 名前 {属性}`：コンポーネント。組み込み（`columns`・`callout`・`notes` など）とプラグイン（`chart.bar` など）で色を分ける
- `{#id .flag key=value}`：見出し・段落・項目・表の行末、画像の直後
- `[文字]{.mark}`：文中の一部への属性
- スニペット：`koma`（新しいデッキ）、`slide`、`columns`、`callout`、`notes`

コードブロック・インラインコード・数式の中は色付けしません。

## インストール

このフォルダを拡張機能のフォルダにリンクして、VS Code を再読み込みします。

```sh
ln -s "$PWD" ~/.vscode/extensions/petitstrawberry.koma-0.1.0
```

VS Code Insiders なら `~/.vscode-insiders/extensions` です。`.vsix` にするなら `npx @vscode/vsce package`。
