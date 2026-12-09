//! Layout IR: every position decided, every glyph placed, meaning still attached.
//!
//! Backends only translate this into their own format; none of them measures
//! text or makes a layout decision, which is why outputs cannot disagree.

use crate::base::{Color, Rect, Size};
use crate::source::Span;
use crate::view::{ImageData, Role, Timeline};
use std::ops::Range;
use std::sync::Arc;

pub struct LDeck {
    pub size: Size,
    pub title: String,
    pub slides: Vec<LSlide>,
}

pub struct LSlide {
    pub number: usize,
    pub layout: String,
    pub title: Option<String>,
    pub steps: u32,
    pub bg: Color,
    pub notes: String,
    pub span: Span,
    pub root: LNode,
}

pub struct LNode {
    pub key: Option<String>,
    pub role: Role,
    pub span: Option<Span>,
    pub rect: Rect,
    pub op: Timeline,
    pub prims: Vec<Prim>,
    pub children: Vec<LNode>,
    /// Plain text carried by this node (for text nodes), kept for outputs that
    /// want real text and for queries.
    pub text: Option<String>,
}

impl LNode {
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a LNode, f32)) {
        self.walk_op(1.0, u32::MAX, f)
    }
    /// Visit nodes with their effective opacity at `step` (u32::MAX = ignore steps).
    pub fn walk_op<'a>(&'a self, parent: f32, step: u32, f: &mut impl FnMut(&'a LNode, f32)) {
        let o = if step == u32::MAX { parent } else { parent * self.op.at(step) };
        f(self, o);
        for c in &self.children {
            c.walk_op(o, step, f);
        }
    }
}

#[derive(Clone)]
pub enum Prim {
    Rect { r: Rect, fill: Option<Color>, stroke: Option<(Color, f32)>, radius: f32 },
    Ellipse { r: Rect, fill: Option<Color>, stroke: Option<(Color, f32)> },
    Glyphs(GlyphRun),
    Image { r: Rect, img: Arc<ImageData> },
    Line { a: (f32, f32), b: (f32, f32), color: Color, width: f32 },
    Poly { pts: Vec<(f32, f32)>, fill: Color },
}

#[derive(Clone)]
pub struct GlyphRun {
    pub font: usize,
    pub size: f32,
    pub color: Color,
    /// Pen origin on the baseline.
    pub x: f32,
    pub y: f32,
    pub glyphs: Vec<PGlyph>,
    pub text: String,
    /// Part of a formula: scripts are small by design.
    pub math: bool,
}

#[derive(Clone)]
pub struct PGlyph {
    pub id: u16,
    /// Pen position relative to the run origin, before offsets.
    pub pen: f32,
    pub adv: f32,
    pub dx: f32,
    pub dy: f32,
    /// Byte range of the cluster in `GlyphRun::text`.
    pub range: Range<usize>,
}
