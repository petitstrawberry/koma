//! View tree: the closed set of primitives that components produce.
//!
//! Geometry (how a node is sized and drawn) is kept apart from meaning (its
//! `Role`). Backends that have a native counterpart for a role (a PPTX table,
//! a PDF heading tag) can use it without the primitive set growing.

use crate::base::{Color, Edges};
use crate::source::Span;
use crate::text::Para;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Slide,
    Title,
    Subtitle,
    Heading(u8),
    Paragraph,
    List,
    ListItem,
    Marker,
    Code,
    CodeLine,
    Figure,
    Caption,
    Quote,
    Callout,
    Columns,
    Table,
    TableHead,
    TableRow,
    TableHeaderCell,
    TableCell,
    Diagram,
    DiagramNode,
    Connector,
    Label,
    /// A reference at the foot of a slide.
    Footnote,
    /// A display formula.
    Formula,
    Decoration,
    /// The slide's number, in its corner.
    PageNumber,
    Group,
}

impl Role {
    pub fn name(&self) -> String {
        match self {
            Role::Heading(l) => format!("heading{l}"),
            r => format!("{r:?}").to_lowercase(),
        }
    }
}

/// Opacity over steps: `(step, value)` pairs, each value holding from its step on.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline(pub Vec<(u32, f32)>);

impl Timeline {
    pub fn constant() -> Timeline {
        Timeline(vec![(0, 1.0)])
    }
    pub fn appear_at(step: u32) -> Timeline {
        if step == 0 { Timeline::constant() } else { Timeline(vec![(0, 0.0), (step, 1.0)]) }
    }
    pub fn at(&self, step: u32) -> f32 {
        let mut v = 1.0;
        for &(s, x) in &self.0 {
            if s <= step {
                v = x;
            }
        }
        v
    }
    pub fn is_constant(&self) -> bool {
        self.0.iter().all(|&(_, v)| v == 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    V,
    H,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
    Cx,
    Cy,
}

impl Edge {
    pub fn parse(s: &str) -> Option<Edge> {
        Some(match s {
            "left" => Edge::Left,
            "right" => Edge::Right,
            "top" => Edge::Top,
            "bottom" => Edge::Bottom,
            "cx" | "center" => Edge::Cx,
            "cy" | "middle" => Edge::Cy,
            _ => return None,
        })
    }
    pub fn horizontal(&self) -> bool {
        matches!(self, Edge::Left | Edge::Right | Edge::Cx)
    }
}

/// A linear anchor expression: a sum of numbers and `#id.edge` terms.
#[derive(Clone, Debug)]
pub struct Expr {
    pub terms: Vec<(f32, Term)>,
    pub span: Option<Span>,
}

#[derive(Clone, Debug)]
pub enum Term {
    Num(f32),
    Anchor(String, Edge),
}

impl Expr {
    pub fn num(v: f32) -> Expr {
        Expr { terms: vec![(1.0, Term::Num(v))], span: None }
    }
    pub fn deps(&self) -> impl Iterator<Item = &str> {
        self.terms.iter().filter_map(|(_, t)| match t {
            Term::Anchor(k, _) => Some(k.as_str()),
            _ => None,
        })
    }
}

/// Position of a freely placed node inside a `Canvas`.
#[derive(Clone, Debug)]
pub struct Place {
    pub x: Expr,
    pub y: Expr,
    /// Which point of the node `x`/`y` refer to.
    pub origin: (Edge, Edge),
}

#[derive(Clone, Debug)]
pub struct PointRef {
    pub key: String,
    pub edge: Edge,
    pub span: Option<Span>,
}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub w: Option<f32>,
    pub h: Option<f32>,
    pub max_w: Option<f32>,
    /// Sized after its fixed siblings, from the height they leave (figures).
    pub flex: bool,
    /// In a vertical stack, also stretch to all the height left over.
    pub grow: bool,
    /// Floated to one side of its vertical stack; what follows flows beside it.
    pub float: Option<Float>,
    /// As wide as the room it is offered: where a plugin's component goes,
    /// laid out once to learn its width before the plugin draws it.
    pub wide: bool,
    /// How far below its own box a vertical stack's content may run before
    /// that is an error: the slide's content may use part of the margin
    /// under it.
    pub spill: f32,
}

/// A figure floated to one side: it takes no height of its own, and the
/// blocks that start beside it are set in the room it leaves.
#[derive(Clone, Copy, Debug)]
pub struct Float {
    pub side: Side,
    /// Up to 1: a fraction of the stack's width; above: pixels.
    pub width: f32,
    /// Space kept between the figure and the text beside and below it.
    pub margin: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Debug, Default)]
pub struct BoxModel {
    pub fill: Option<Color>,
    pub stroke: Option<(Color, f32)>,
    pub radius: f32,
    pub pad: Edges,
}

#[derive(Clone, Debug)]
pub struct ImageData {
    pub bytes: Arc<Vec<u8>>,
    pub format: ImageFormat,
    /// Intrinsic size in px (for SVG, its viewport size).
    pub px: (u32, u32),
    /// A parsed SVG with every font, `use` and style already resolved. All
    /// backends draw this tree, never the original file, so a browser's own
    /// fonts cannot change the picture.
    pub svg: Option<Arc<usvg::Tree>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Svg,
}

#[derive(Clone, Debug)]
pub enum Kind {
    /// Width in, height out.
    Text(Para),
    /// Draws only its box model; takes the proposed size or its frame.
    Shape { ellipse: bool },
    Image(Arc<ImageData>),
    Stack { axis: Axis, gap: f32, cross: Align, main: Align },
    Layer { h: Align, v: Align },
    Grid { cols: Vec<f32>, gap: f32 },
    /// Children are rows; each row's children are its cells. Column widths
    /// come from the cells' intrinsic widths. `rule` is drawn under each row
    /// (the header's is `head_rule`), so a row hidden by a step hides its rule.
    Table { cols: usize, stretch: bool, rule: Option<(Color, f32)>, head_rule: Option<(Color, f32)> },
    /// Local coordinate system; children are placed by anchor expressions.
    Canvas { h: f32 },
    /// Candidates tried in order; the first that fits the proposed height wins.
    /// `labels` describe each candidate for diagnostics.
    Fit { labels: Vec<String> },
    /// A connector between two anchors inside a canvas.
    Connector { from: PointRef, to: PointRef, color: Color, width: f32, head: bool },
}

#[derive(Clone, Debug)]
pub struct Node {
    pub key: Option<String>,
    pub role: Role,
    pub span: Option<Span>,
    pub frame: Frame,
    pub boxm: BoxModel,
    pub op: Timeline,
    pub place: Option<Place>,
    pub kind: Kind,
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(role: Role, kind: Kind) -> Node {
        Node {
            key: None,
            role,
            span: None,
            frame: Frame::default(),
            boxm: BoxModel::default(),
            op: Timeline::constant(),
            place: None,
            kind,
            children: Vec::new(),
        }
    }
    pub fn vstack(role: Role, gap: f32, children: Vec<Node>) -> Node {
        let mut n = Node::new(role, Kind::Stack { axis: Axis::V, gap, cross: Align::Stretch, main: Align::Start });
        n.children = children;
        n
    }
    pub fn hstack(role: Role, gap: f32, cross: Align, children: Vec<Node>) -> Node {
        let mut n = Node::new(role, Kind::Stack { axis: Axis::H, gap, cross, main: Align::Start });
        n.children = children;
        n
    }
    pub fn span(mut self, s: impl Into<Option<Span>>) -> Node {
        self.span = s.into();
        self
    }
    pub fn key(mut self, k: Option<String>) -> Node {
        self.key = k;
        self
    }
    pub fn pad(mut self, e: Edges) -> Node {
        self.boxm.pad = e;
        self
    }
    pub fn fill(mut self, c: Color) -> Node {
        self.boxm.fill = Some(c);
        self
    }
    pub fn radius(mut self, r: f32) -> Node {
        self.boxm.radius = r;
        self
    }
    pub fn op(mut self, t: Timeline) -> Node {
        self.op = t;
        self
    }
}
