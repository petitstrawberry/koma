# koma

Slide compiler. Markdown-based source → Semantic IR → view tree → Layout IR → PDF / HTML / SVG / PNG / JSON.

```
cargo build --release
./target/release/koma build examples/deck.md -o out --pdf --html --png --json
./target/release/koma check examples/deck.md
```

## Design

- Deck language is data only (no computation). Extensions: `{#id .flag key=value}`, `::: name` blocks, `--- layout` slide breaks.
- Rejected Markdown: setext headings, `---` as a thematic break, indented code, raw HTML.
- Text is shaped and line-broken once (rustybuzz + UAX#14); every backend consumes positioned glyphs.
- Layout: one-way propose/answer protocol; anchor expressions only inside `::: canvas`, evaluated in dependency order.
- Steps: `.step`, `step=N`, code `hl="1|3-4"`. Hidden steps keep their space.
- Same `#id` on consecutive slides morphs in HTML; PDF reports the downgrade as a diagnostic.
- Overflow, unknown attributes/layouts/ids, anchor cycles, contrast and small text are diagnostics with source spans.

## Source layout

| file | role |
|---|---|
| `parse.rs` | surface syntax → `sem.rs` |
| `theme.rs` | standard layouts/components → `view.rs` |
| `text.rs` | fonts, shaping, line breaking |
| `layout.rs` | view tree → `lir.rs` (Layout IR) |
| `out_pdf.rs` / `out_svg.rs` / `out_json.rs` | backends |
| `lint.rs` | checks over the Layout IR |

## Not yet

WASM components (WIT), math, tables, SVG images, PPTX, font fallback, paragraph-level line breaking and Japanese typesetting rules.
