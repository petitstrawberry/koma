# koma

Slide compiler. Markdown-based source → Semantic IR → view tree → Layout IR → PDF / HTML / SVG / PNG / JSON.

```
cargo build --release
./target/release/koma build examples/deck.md -o out --pdf --html --png --json
./target/release/koma check examples/deck.md
```

With Nix: `nix run github:petitstrawberry/koma -- build deck.md --pdf`, `nix build`, or `nix develop` for a shell with the toolchain.

## Design

- Deck language is data only (no computation). Extensions: `{#id .flag key=value}`, `::: name` blocks, `--- layout` slide breaks.
- Rejected Markdown: setext headings, `---` as a thematic break, indented code, raw HTML.
- Fonts are found by family name: `font: Noto Sans CJK JP, Hiragino Sans` and `font-mono: ...` in the deck settings (defaults cover Noto/Source Han, Hiragino, Yu Gothic, Meiryo, IPA). Search order is `fonts/` next to the deck, then `KOMA_FONT_PATH`, then the system fonts, then the fonts built into the binary (Noto Sans JP, Noto Serif JP, Noto Sans Mono and New Computer Modern Math; see `fonts/README.md`. `--no-default-features` leaves them out and saves ~17 MB), so a deck builds even where no fonts are installed. A character a font lacks is drawn with the next font that has it (code → text face). Every build reports the files it used, and `layout.json` records them, so a build can be reproduced exactly. `font-regular`/`font-bold` still pin files (relative to the deck).
- Text is shaped and line-broken once (rustybuzz + UAX#14); every backend consumes positioned glyphs.
- Layout: one-way propose/answer protocol; anchor expressions only inside `::: canvas`, evaluated in dependency order.
- Steps: `.step`, `step=N`, code `hl="1|3-4"`. Hidden steps keep their space.
- Same `#id` on consecutive slides morphs in HTML; PDF reports the downgrade as a diagnostic.
- Overflow, unknown attributes/layouts/ids, anchor cycles, contrast and small text are diagnostics with source spans.
- Tables are GFM pipe tables. Columns size like CSS auto layout; `{.step}` at the end of a row reveals it; `{.wide}` on the line after the table stretches it.
- Images are PNG, JPEG or SVG, and shrink to the height left on the slide. SVGs are resolved once with usvg against the deck fonts only, so their text draws identically in every output. draw.io exports are cleaned up (`light-dark()` colours, the "Text is not SVG" footer, `[Object]` fallback labels).
- Math is LaTeX notation: `$...$` in text, `$$ ... $$` on lines of its own for a centred display formula (`{size=1.2}`, `{align=left}`). koma sets it itself, after TeX's rules, with the measurements of an OpenType MATH font (`font-math:`, default New Computer Modern Math): scripts, `\frac`/`\binom`, `\sqrt[n]`, `\left( \middle| \right)` and `\big`, stretchy glyphs, limits, accents, `\overbrace`, `\xrightarrow`, `\text{日本語}` (set in Mincho, `font-serif:`, to sit with the serif math), `\mathbb`/`\mathcal`/`\mathbf`…, `\operatorname`, `matrix`/`pmatrix`/`cases`/`aligned` and `\\` lines, `\color`. Errors point into the formula. A formula never breaks across lines; `$5 and $10` stays text (pandoc's rules). In PDF a display formula is tagged `Formula` with its source as alt text.
- Japanese: UAX#14 plus contextual punctuation spacing (`。（` and `」「` share one blank half; an opening bracket at line start is set flush). Headings break at phrase boundaries and are balanced; body text avoids a one- or two-character last line.

## Source layout

| file | role |
|---|---|
| `parse.rs` | surface syntax → `sem.rs` |
| `theme.rs` | standard layouts/components → `view.rs` |
| `text.rs` | fonts, shaping, line breaking |
| `math/` | LaTeX math: parser, TeX layout over the OpenType MATH table |
| `layout.rs` | view tree → `lir.rs` (Layout IR) |
| `out_pdf.rs` / `out_svg.rs` / `out_json.rs` | backends |
| `lint.rs` | checks over the Layout IR |

## Not yet

WASM components (WIT), equation numbers and `\tag`, line breaks inside long inline formulas, PPTX, GIF/WebP images, fallback to fonts outside the deck's four, justification, hanging punctuation, and spacing between Japanese and Latin text.
