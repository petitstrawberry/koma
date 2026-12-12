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
    pub meta: Meta,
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
    /// A text node's paragraph as text and styles, line by line, for outputs
    /// that set the text themselves (PPTX). Its drawing is `prims[para.prims..]`.
    pub para: Option<Arc<LPara>>,
}

/// A paragraph as the layout broke it: what an output that sets its own text
/// needs to keep the lines mekuru chose.
#[derive(Clone, Debug)]
pub struct LPara {
    pub align: crate::text::TextAlign,
    /// Wraps at all (code does not).
    pub wrap: bool,
    /// Where in the node's `prims` the paragraph's own drawing starts: what
    /// is before it (the box's fill) is the node's.
    pub prims: usize,
    pub lines: Vec<LLine>,
}

#[derive(Clone, Debug)]
pub struct LLine {
    /// The line's box, in slide coordinates.
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    /// Where its ink starts and how wide it is.
    pub x: f32,
    pub width: f32,
    pub pieces: Vec<Piece>,
}

/// Text of one style, or one formula.
#[derive(Clone, Debug)]
pub struct Piece {
    /// The text; for a formula, its LaTeX source.
    pub text: String,
    pub style: crate::text::Style,
    /// A formula: displayed (`$$`) or not.
    pub math: Option<bool>,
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
    /// Where a link may be followed: draws nothing; outputs that can follow
    /// links put one over it. One per line the link takes.
    Link { r: Rect, url: Arc<str> },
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

/// What the front matter says about the deck, beyond its title.
#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub author: String,
    pub description: String,
    /// Where it was given.
    pub event: String,
    pub date: Option<Date>,
    /// Not ready to be published: for whatever publishes decks to decide on.
    pub draft: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl Date {
    /// `YYYY-MM-DD`.
    pub fn parse(s: &str) -> Option<Date> {
        let mut it = s.trim().splitn(3, '-');
        let (y, m, d) = (it.next()?, it.next()?, it.next()?);
        if y.len() != 4 || m.len() != 2 || d.len() != 2 {
            return None;
        }
        let (year, month, day) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        (1..=12).contains(&month).then_some(())?;
        (1..=days[month as usize - 1]).contains(&day).then_some(())?;
        Some(Date { year, month, day })
    }

    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[cfg(test)]
mod tests {
    use super::Date;

    #[test]
    fn dates_are_checked() {
        assert_eq!(Date::parse("2026-12-05").map(|d| d.iso()).as_deref(), Some("2026-12-05"));
        assert!(Date::parse("2024-02-29").is_some());
        for bad in ["2026-02-29", "2026-13-01", "2026-1-05", "12/05/2026", "2026-12-00"] {
            assert!(Date::parse(bad).is_none(), "{bad}");
        }
    }
}
