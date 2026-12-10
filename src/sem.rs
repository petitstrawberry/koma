//! Semantic IR: what the author wrote, as typed data.
//!
//! Nothing here knows about positions on the canvas. The deck language does no
//! computation, so this tree is a direct, inspectable image of the source.

use crate::source::{Diags, Span};

#[derive(Debug, Default)]
pub struct Deck {
    pub config: Vec<ConfigEntry>,
    pub slides: Vec<Slide>,
}

#[derive(Debug)]
pub struct ConfigEntry {
    pub key: String,
    pub value: String,
    pub span: Span,
}

#[derive(Debug)]
pub struct Slide {
    pub layout: Option<(String, Span)>,
    pub attrs: Attrs,
    pub blocks: Vec<Block>,
    pub notes: String,
    pub span: Span,
    /// Number of steps after the initial state; the slide has `steps + 1` frames.
    pub steps: u32,
    /// References cited on this slide, by number: shown at its foot.
    pub refs: Vec<(usize, Inlines)>,
}

#[derive(Debug, Default, Clone)]
pub struct Attrs {
    pub id: Option<String>,
    pub flags: Vec<String>,
    pub kv: Vec<(String, String)>,
    pub span: Option<Span>,
}

impl Attrs {
    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.kv.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    pub fn num(&self, key: &str, span: Span, diags: &mut Diags) -> Option<f32> {
        let v = self.get(key)?;
        match v.parse::<f32>() {
            Ok(n) if n.is_finite() => Some(n),
            _ => {
                diags.error(self.span.unwrap_or(span), format!("`{key}` expects a number, got `{v}`"));
                None
            }
        }
    }
}

#[derive(Debug)]
pub struct Block {
    pub kind: BlockKind,
    pub attrs: Attrs,
    pub span: Span,
    /// Step at which this block appears (`None` = from the start).
    pub step: Option<u32>,
}

#[derive(Debug)]
pub enum BlockKind {
    Heading { level: u8, text: Inlines },
    Paragraph(Inlines),
    List { ordered: bool, items: Vec<ListItem> },
    Code { lang: Option<String>, lines: Vec<String>, line_spans: Vec<Span>, highlights: Vec<Highlight> },
    Figure { path: String, alt: String },
    /// A pipe table. `rows[0]` is the header row.
    Table { aligns: Vec<ColAlign>, rows: Vec<TableRow> },
    Quote(Vec<Block>),
    Rule,
    /// `::: name {attrs}` ... `:::`
    Container { name: String, name_span: Span, children: Vec<Block> },
    /// `$$ ... $$` on lines of its own.
    Math { tex: String },
    /// `:: name {attrs} text`
    Leaf { name: String, name_span: Span, text: Inlines },
}

impl BlockKind {
    pub fn describe(&self) -> &'static str {
        match self {
            BlockKind::Heading { .. } => "heading",
            BlockKind::Paragraph(_) => "paragraph",
            BlockKind::List { .. } => "list",
            BlockKind::Code { .. } => "code block",
            BlockKind::Figure { .. } => "figure",
            BlockKind::Table { .. } => "table",
            BlockKind::Quote(_) => "quote",
            BlockKind::Rule => "rule",
            BlockKind::Math { .. } => "formula",
            BlockKind::Container { .. } => "block",
            BlockKind::Leaf { .. } => "element",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColAlign {
    Default,
    Left,
    Center,
    Right,
}

#[derive(Debug)]
pub struct TableRow {
    pub cells: Vec<Inlines>,
    pub attrs: Attrs,
    pub span: Span,
    pub step: Option<u32>,
}

/// From `step` onward, only `lines` (1-based) are emphasised.
#[derive(Debug, Clone)]
pub struct Highlight {
    pub step: u32,
    pub lines: Vec<usize>,
}

#[derive(Debug)]
pub struct ListItem {
    pub content: Inlines,
    pub children: Vec<Block>,
    pub attrs: Attrs,
    pub span: Span,
    pub step: Option<u32>,
}

pub type Inlines = Vec<Inline>;

#[derive(Debug, Clone)]
pub enum Inline {
    Text(String),
    Strong(Inlines),
    Emph(Inlines),
    /// `~~...~~`: struck through.
    Strike(Inlines),
    Code(String),
    Span(Inlines, Attrs),
    Link(Inlines, String),
    /// `$...$`, or `$$...$$` for display style.
    Math { tex: String, display: bool },
    /// `[^label]`; `num` is its deck-wide number (0 if undefined).
    Ref { label: String, span: Span, num: usize },
    /// The end of a source line inside a paragraph. It breaks the line
    /// there unless the deck says `breaks: false`; then it is this text
    /// instead (a space, or nothing between Japanese).
    SoftBreak(String),
    /// A line that ends in two spaces: always a break.
    HardBreak,
}

pub fn plain_text(inl: &Inlines) -> String {
    let mut s = String::new();
    fn go(inl: &Inlines, s: &mut String) {
        for i in inl {
            match i {
                Inline::Text(t) | Inline::Code(t) => s.push_str(t),
                Inline::Math { tex, .. } => s.push_str(tex),
                Inline::Ref { num, .. } => s.push_str(&format!("[{num}]")),
                Inline::SoftBreak(joined) => s.push_str(joined),
                Inline::HardBreak => s.push(' '),
                Inline::Strong(c) | Inline::Emph(c) | Inline::Strike(c) | Inline::Span(c, _) | Inline::Link(c, _) => go(c, s),
            }
        }
    }
    go(inl, &mut s);
    s
}
