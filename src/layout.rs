//! Layout engine: view tree → Layout IR.
//!
//! One-way protocol: a parent proposes a width (and, for flexible children, a
//! height), the child answers with its size, the parent places it. Anchor
//! expressions exist only inside a `Canvas` and are evaluated in dependency
//! order, so there is no solver and every layout has exactly one answer.
//!
//! Hidden steps still take their space, so revealing a step never moves
//! anything else. Layout runs once per slide, not once per step.

use crate::base::{Edges, Rect, Size};
use crate::lir::{LNode, Prim};
use crate::source::{hint_for, Diags, Span};
use crate::text::{self, clear_span, Excl, Fonts};
use crate::view::*;
use std::collections::HashMap;

pub struct Engine<'a> {
    pub fonts: &'a Fonts,
    pub diags: &'a mut Diags,
    pub slide: usize,
    /// The deck's text, to say which of a paragraph's lines is the one.
    pub src: &'a str,
    fit: HashMap<*const Node, usize>,
}

const EPS: f32 = 0.5;

/// What of a stack reaches below its bottom: where the first such child
/// starts in the source, and the pieces of all of them.
#[derive(Default)]
struct Over {
    first: Option<Option<Span>>,
    pieces: Vec<(Span, bool)>,
}

impl Over {
    fn add(&mut self, e: &Engine, c: &Node, placed: &LNode, limit: f32) {
        self.first.get_or_insert(c.span);
        // In a child that draws nothing, as a slide's body under its header
        // band, the padding is a margin: what is in it is past where that
        // begins. A box that draws (code, a callout) is seen to its edge.
        let pad = if placed.prims.is_empty() { c.boxm.pad.bottom } else { 0.0 };
        e.pieces(placed, limit - pad, &mut self.pieces);
    }
}

impl<'a> Engine<'a> {
    pub fn new(fonts: &'a Fonts, diags: &'a mut Diags, slide: usize) -> Engine<'a> {
        Engine { fonts, diags, slide, src: "", fit: HashMap::new() }
    }

    /// Says that a stack's content is too tall, at what does not fit: each
    /// run of lines, items or blocks, in reading order, that passes `limit`.
    /// What fits between them (a column that is short enough, the fences
    /// that close a block) is not marked.
    fn too_tall(&mut self, stack: &Node, over: Over, by: f32) {
        fn end_of(n: &Node) -> Option<usize> {
            n.children.iter().filter_map(end_of).chain(n.span.map(|s| s.end)).max()
        }
        let Some(child) = over.first else { return };
        let mut runs: Vec<Span> = Vec::new();
        let mut last_past = false;
        for (s, past) in over.pieces {
            match runs.last_mut() {
                Some(r) if past && last_past => r.end = r.end.max(s.end),
                _ if past => runs.push(s),
                _ => {}
            }
            last_past = past;
        }
        let mut runs: Vec<Option<Span>> = runs.into_iter().map(Some).collect();
        if runs.is_empty() {
            // Said all the same, if at no place.
            let from = child.or(stack.span);
            runs.push(from.map(|s| Span::new(s.start, end_of(stack).unwrap_or(s.end).max(s.end))));
        }
        let message = format!("slide {}: from here on the content does not fit; it is {:.0}px too tall", self.slide, by);
        for span in runs {
            self.diags.error(span, message.clone()).hint("split the slide or shorten it; wrapping the content in `::: fit` lets it shrink");
        }
    }

    /// The pieces of a placed node, in reading order, and whether each
    /// reaches below `limit`: the smallest that have a place in the source,
    /// a paragraph that breaks where its source does by its lines. A node
    /// that draws, below `limit` where none of its pieces is (a box whose
    /// text fits but whose frame does not), is a piece itself.
    fn pieces(&self, n: &LNode, limit: f32, out: &mut Vec<(Span, bool)>) {
        let past = n.rect.bottom() > limit + EPS;
        let mut inner = Vec::new();
        for c in &n.children {
            self.pieces(c, limit, &mut inner);
        }
        // A block that draws nothing of its own, as a column stretched to the
        // height of the row, is no more than what is in it.
        if !inner.is_empty() && (!past || n.prims.is_empty() || inner.iter().any(|(_, p)| *p)) {
            out.extend(inner);
            return;
        }
        let Some(s) = n.span else { return out.extend(inner) };
        match self.past_line(n, s, limit) {
            Some(at) if past && at > s.start => out.extend([(Span::new(s.start, at), false), (Span::new(at, s.end), true)]),
            _ => out.push((s, past)),
        }
    }

    /// Where, in a paragraph that breaks where its source does, the first
    /// source line that reaches below `limit` starts.
    fn past_line(&self, n: &LNode, s: Span, limit: f32) -> Option<usize> {
        let (text, source) = (n.text.as_deref()?, self.src.get(s.start..s.end)?);
        let breaks = text.matches('\n').count();
        if breaks == 0 || breaks != source.matches('\n').count() {
            return None;
        }
        let runs = n.prims.iter().filter_map(|p| if let Prim::Glyphs(g) = p { Some(g) } else { None });
        if runs.clone().map(|g| g.text.matches('\n').count()).sum::<usize>() != breaks {
            return None;
        }
        let above: usize = runs.filter(|g| g.y + g.size * 0.25 <= limit + EPS).map(|g| g.text.matches('\n').count()).sum();
        let at = source.match_indices('\n').nth(above.wrapping_sub(1)).map_or(0, |(i, _)| i + 1);
        let at = at + (source[at..].len() - source[at..].trim_start().len());
        Some(s.start + at)
    }

    // ------------------------------------------------------------------ measure

    pub fn measure(&mut self, n: &Node, w: f32, h: Option<f32>) -> Size {
        let mut w = n.frame.w.map_or(w, |fw| fw.min(w.max(fw)));
        if let Some(m) = n.frame.max_w {
            w = w.min(m);
        }
        let pad = n.boxm.pad;
        let iw = (w - pad.h()).max(0.0);
        let ih = n.frame.h.or(h).map(|h| (h - pad.v()).max(0.0));
        let c = match &n.kind {
            Kind::Text(p) => {
                let (tw, th) = text::measure(self.fonts, p, iw);
                Size { w: tw, h: th }
            }
            Kind::Shape { .. } if n.frame.wide => Size { w: iw, h: 0.0 },
            Kind::Shape { .. } | Kind::Connector { .. } => Size::default(),
            Kind::Image(img) => {
                let (pw, ph) = (img.px.0 as f32, img.px.1 as f32);
                match (n.frame.w, n.frame.h) {
                    (Some(fw), None) => Size { w: fw, h: fw * ph / pw },
                    (None, Some(fh)) => Size { w: fh * pw / ph, h: fh },
                    (Some(fw), Some(fh)) => Size { w: fw, h: fh },
                    (None, None) => {
                        // Raster images never grow past their pixels; vectors may.
                        let mut s = iw / pw;
                        if let Some(h) = ih {
                            s = s.min(h / ph);
                        }
                        if img.svg.is_none() {
                            s = s.min(1.0);
                        }
                        Size { w: pw * s, h: ph * s }
                    }
                }
            }
            Kind::Stack { axis: Axis::V, gap, .. } if has_float(n) => {
                let plan = self.vstack_plan(n, iw, ih, *gap, &[]);
                Size { w: iw, h: plan.total }
            }
            Kind::Stack { axis: Axis::V, gap, .. } => {
                let sizes = self.vstack_sizes(n, iw, ih, *gap);
                let total = sizes.iter().map(|s| s.h).sum::<f32>() + gap * (sizes.len().saturating_sub(1)) as f32;
                Size { w: sizes.iter().map(|s| s.w).fold(0.0, f32::max), h: total }
            }
            Kind::Stack { axis: Axis::H, gap, .. } => {
                let sizes = self.hstack_sizes(n, iw, *gap);
                Size {
                    w: sizes.iter().map(|s| s.w).sum::<f32>() + gap * (sizes.len().saturating_sub(1)) as f32,
                    h: sizes.iter().map(|s| s.h).fold(0.0, f32::max),
                }
            }
            Kind::Layer { .. } => {
                let mut s = Size::default();
                for c in &n.children {
                    let cs = self.measure(c, iw, ih);
                    s.w = s.w.max(cs.w);
                    s.h = s.h.max(cs.h);
                }
                s
            }
            Kind::Grid { cols, gap } => {
                let widths = grid_widths(cols, iw, *gap);
                let mut h = 0.0;
                for row in n.children.chunks(cols.len()) {
                    let mut rh: f32 = 0.0;
                    for (c, cw) in row.iter().zip(&widths) {
                        rh = rh.max(self.measure(c, *cw, None).h);
                    }
                    h += rh;
                }
                let rows = n.children.len().div_ceil(cols.len().max(1));
                Size { w: iw, h: h + gap * rows.saturating_sub(1) as f32 }
            }
            Kind::Table { cols, stretch, .. } => {
                let widths = self.table_widths(n, *cols, iw, *stretch);
                let rows = self.table_rows(n, &widths);
                Size { w: widths.iter().sum(), h: rows.iter().map(|(_, h)| h).sum() }
            }
            Kind::Canvas { h } => Size { w: iw, h: *h },
            Kind::Fit { labels } => {
                let k = self.choose_fit(n, iw, ih, labels);
                self.measure(&n.children[k], iw, ih)
            }
        };
        Size {
            w: n.frame.w.unwrap_or(c.w + pad.h()),
            h: n.frame.h.unwrap_or(c.h + pad.v()),
        }
    }

    fn choose_fit(&mut self, n: &Node, iw: f32, ih: Option<f32>, labels: &[String]) -> usize {
        let key = n as *const Node;
        if let Some(&k) = self.fit.get(&key) {
            return k;
        }
        let mut chosen = n.children.len() - 1;
        if let Some(limit) = ih {
            for (k, c) in n.children.iter().enumerate() {
                if self.measure(c, iw, None).h <= limit + EPS {
                    chosen = k;
                    break;
                }
            }
            if chosen > 0 {
                let label = labels.get(chosen).cloned().unwrap_or_default();
                self.diags.note(n.span, format!("slide {}: `fit` used {label} to make this content fit", self.slide));
            }
        } else {
            chosen = 0;
        }
        self.fit.insert(key, chosen);
        chosen
    }

    fn is_flexible(n: &Node) -> bool {
        matches!(n.kind, Kind::Fit { .. }) || n.frame.flex
    }

    fn vstack_sizes(&mut self, n: &Node, iw: f32, ih: Option<f32>, gap: f32) -> Vec<Size> {
        let mut sizes = vec![Size::default(); n.children.len()];
        // Floats are placed by `vstack_plan` and take no height here.
        let in_flow = n.children.iter().filter(|c| c.frame.float.is_none()).count();
        let mut used = gap * (in_flow.saturating_sub(1)) as f32;
        for (i, c) in n.children.iter().enumerate() {
            if c.frame.float.is_some() {
                continue;
            }
            if !Self::is_flexible(c) {
                sizes[i] = self.measure(c, iw, None);
                used += sizes[i].h;
            }
        }
        // Flexible children share what the fixed ones leave.
        let flex = n.children.iter().filter(|c| Self::is_flexible(c) && c.frame.float.is_none()).count().max(1) as f32;
        for (i, c) in n.children.iter().enumerate() {
            if Self::is_flexible(c) && c.frame.float.is_none() {
                let avail = ih.map(|h| ((h - used) / flex).max(0.0));
                sizes[i] = self.measure(c, iw, avail);
                if c.frame.grow {
                    sizes[i].h = sizes[i].h.max(avail.unwrap_or(0.0));
                }
            }
        }
        sizes
    }

    /// All children but the last take their natural width; the last takes the rest.
    fn hstack_sizes(&mut self, n: &Node, iw: f32, gap: f32) -> Vec<Size> {
        let mut sizes = Vec::new();
        let mut used = 0.0;
        let last = n.children.len().saturating_sub(1);
        for (i, c) in n.children.iter().enumerate() {
            let avail = if i == last { (iw - used).max(0.0) } else { iw };
            let s = self.measure(c, avail, None);
            used += s.w + gap;
            sizes.push(s);
        }
        sizes
    }

    // -------------------------------------------------------------------- place

    pub fn place(&mut self, n: &Node, r: Rect) -> LNode {
        let mut out = LNode {
            key: n.key.clone(),
            role: n.role,
            span: n.span,
            rect: r,
            op: n.op.clone(),
            prims: Vec::new(),
            children: Vec::new(),
            text: None,
            para: None,
        };
        let b = &n.boxm;
        // An image's border is drawn over the image (below, the image would hide it).
        if (b.fill.is_some() || b.stroke.is_some()) && !matches!(n.kind, Kind::Image(_)) {
            out.prims.push(match n.kind {
                Kind::Shape { ellipse: true } => Prim::Ellipse { r, fill: b.fill, stroke: b.stroke },
                _ => Prim::Rect { r, fill: b.fill, stroke: b.stroke, radius: b.radius },
            });
        }
        let inner = r.inset(b.pad);
        match &n.kind {
            Kind::Text(p) => {
                let (prims, lay, mut para) = text::paint(self.fonts, p, inner);
                para.prims = out.prims.len();
                out.para = Some(std::sync::Arc::new(para));
                out.prims.extend(prims);
                out.text = Some(p.runs.iter().map(|r| r.text.as_str()).collect());
                if lay.overflow > EPS {
                    let d = self.diags.error(
                        n.span,
                        if n.role == Role::CodeLine {
                            format!("slide {}: this code line is {:.0}px wider than the code block", self.slide, lay.overflow)
                        } else {
                            format!("slide {}: a word here is {:.0}px wider than its box and had to be broken", self.slide, lay.overflow)
                        },
                    );
                    if n.role == Role::CodeLine {
                        d.hint("code is never wrapped; shorten the line, or lower the size with `size=0.8` on the code block");
                    }
                }
                if !lay.missing.is_empty() {
                    let chars: String = lay.missing.iter().collect();
                    self.diags.warn(n.span, format!("slide {}: no glyph for `{chars}` in the deck fonts", self.slide));
                }
            }
            Kind::Shape { .. } => {}
            Kind::Image(img) => {
                out.prims.push(Prim::Image { r: inner, img: img.clone() });
                if let Some((c, w)) = b.stroke {
                    // Inside the image's box, so the border takes no room from what is around it.
                    out.prims.push(Prim::Rect { r: r.inset(Edges::all(w / 2.0)), fill: None, stroke: Some((c, w)), radius: b.radius });
                }
            }
            Kind::Stack { axis: Axis::V, gap, .. } if has_float(n) => self.place_flow_vstack(n, inner, *gap, &[], &mut out),
            Kind::Stack { axis: Axis::V, gap, cross, main } => {
                let sizes = self.vstack_sizes(n, inner.w, Some(inner.h), *gap);
                let total = sizes.iter().map(|s| s.h).sum::<f32>() + gap * (sizes.len().saturating_sub(1)) as f32;
                let mut y = match main {
                    Align::Center => inner.y + ((inner.h - total) / 2.0).max(0.0),
                    Align::End => inner.y + (inner.h - total).max(0.0),
                    _ => inner.y,
                };
                let limit = inner.bottom() + n.frame.spill;
                let mut over = Over::default();
                for (c, s) in n.children.iter().zip(&sizes) {
                    let (x, w) = cross_place(*cross, inner.x, inner.w, s.w);
                    let cr = Rect::new(x, y, w, s.h);
                    let placed = self.place(c, cr);
                    if cr.bottom() > limit + EPS {
                        over.add(self, c, &placed, limit);
                    }
                    out.children.push(placed);
                    y += s.h + gap;
                }
                self.too_tall(n, over, total - inner.h - n.frame.spill);
            }
            Kind::Stack { axis: Axis::H, gap, cross, .. } => {
                let sizes = self.hstack_sizes(n, inner.w, *gap);
                let mut x = inner.x;
                let row_h = sizes.iter().map(|s| s.h).fold(0.0, f32::max);
                let last = sizes.len().saturating_sub(1);
                for (i, (c, s)) in n.children.iter().zip(&sizes).enumerate() {
                    let (y, h) = cross_place(*cross, inner.y, row_h, s.h);
                    let w = if i == last { (inner.right() - x).max(s.w) } else { s.w };
                    out.children.push(self.place(c, Rect::new(x, y, w, h)));
                    x += s.w + gap;
                }
            }
            Kind::Layer { h, v } => {
                for c in &n.children {
                    let s = self.measure(c, inner.w, Some(inner.h));
                    let (x, w) = cross_place(*h, inner.x, inner.w, s.w);
                    let (y, hh) = cross_place(*v, inner.y, inner.h, s.h);
                    out.children.push(self.place(c, Rect::new(x, y, w, hh)));
                }
            }
            Kind::Grid { cols, gap } => {
                let widths = grid_widths(cols, inner.w, *gap);
                let mut y = inner.y;
                for row in n.children.chunks(cols.len()) {
                    let mut rh: f32 = 0.0;
                    for (c, cw) in row.iter().zip(&widths) {
                        rh = rh.max(self.measure(c, *cw, None).h);
                    }
                    let mut x = inner.x;
                    for (c, cw) in row.iter().zip(&widths) {
                        out.children.push(self.place(c, Rect::new(x, y, *cw, rh)));
                        x += cw + gap;
                    }
                    y += rh + gap;
                }
            }
            Kind::Table { cols, stretch, rule, head_rule } => {
                let widths = self.table_widths(n, *cols, inner.w, *stretch);
                let total: f32 = widths.iter().sum();
                let mut y = inner.y;
                for (i, (row, h)) in self.table_rows(n, &widths).into_iter().enumerate() {
                    let mut ln = self.place(&row, Rect::new(inner.x, y, total, h));
                    let line = if i == 0 && row.role == Role::TableHead { head_rule } else { rule };
                    if let Some((color, width)) = line {
                        let ly = y + h - width / 2.0;
                        ln.prims.push(Prim::Line { a: (inner.x, ly), b: (inner.x + total, ly), color: *color, width: *width });
                    }
                    out.children.push(ln);
                    y += h;
                }
            }
            Kind::Canvas { .. } => self.place_canvas(n, inner, &mut out),
            Kind::Fit { labels } => {
                let k = self.choose_fit(n, inner.w, Some(inner.h), labels);
                out.children.push(self.place(&n.children[k], inner));
            }
            Kind::Connector { .. } => {}
        }
        out
    }

    // ------------------------------------------------------------------ floats

    /// Where each child of a vertical stack goes when floats are involved,
    /// in the coordinates of its inner box, and what each must keep clear of.
    ///
    /// A float takes no height: it stands at the top of where the next block
    /// would go, and keeps an exclusion. Text and stacks of text flow beside it
    /// line by line; any other block goes beside it if it fits the room left
    /// at its natural width, and below it if not.
    fn vstack_plan(&mut self, n: &Node, iw: f32, ih: Option<f32>, gap: f32, ex_in: &[Excl]) -> Plan {
        // Flexible children get their share as if nothing floated.
        let base = self.vstack_sizes(n, iw, ih, gap);
        let mut ex: Vec<Excl> = ex_in.to_vec();
        let mut plan = Plan { rects: Vec::new(), ex: Vec::new(), total: 0.0 };
        let mut y = 0.0;
        let mut first = true;
        for (i, c) in n.children.iter().enumerate() {
            if let Some(f) = c.frame.float {
                let fw = if f.width <= 1.0 { f.width * iw } else { f.width.min(iw) };
                let s = self.measure(c, fw, None);
                let mut top = y + if first { 0.0 } else { gap };
                // One float at a time: a second one waits until the first ends.
                for e in &ex {
                    if e.beside(top, s.h) {
                        top = top.max(e.y1);
                    }
                }
                let x = match f.side {
                    Side::Right => iw - s.w,
                    Side::Left => 0.0,
                };
                let (x0, x1) = match f.side {
                    Side::Right => (x - f.margin, f32::INFINITY),
                    Side::Left => (f32::NEG_INFINITY, s.w + f.margin),
                };
                ex.push(Excl { x0, x1, y0: top, y1: top + s.h + f.margin });
                plan.rects.push(Rect::new(x, top, s.w, s.h));
                plan.ex.push(Vec::new());
                plan.total = plan.total.max(top + s.h);
                continue;
            }
            if !first {
                y += gap;
            }
            first = false;
            let near = |y: f32, h: f32| ex.iter().any(|e| e.beside(y, h));
            let mut s = base[i];
            let mut rect = Rect::new(0.0, y, iw, s.h);
            let mut child_ex = Vec::new();
            if near(y, s.h) {
                if flows(c) {
                    child_ex = ex.iter().map(|e| e.shift(0.0, -y)).collect::<Vec<_>>();
                    s = self.measure_ex(c, iw, &child_ex);
                    rect = Rect::new(0.0, y, iw, s.h);
                } else {
                    let (sx, sw) = clear_span(&ex, iw, y, s.h);
                    if s.w <= sw + EPS && sw < iw {
                        s = self.measure(c, sw, None);
                        rect = Rect::new(sx, y, sw, s.h);
                    } else {
                        // Too wide for the room beside: start below the float.
                        y = ex.iter().filter(|e| e.beside(y, s.h)).map(|e| e.y1).fold(y, f32::max);
                        rect = Rect::new(0.0, y, iw, s.h);
                    }
                }
            }
            plan.rects.push(rect);
            plan.ex.push(child_ex);
            y = rect.y + s.h;
            plan.total = plan.total.max(y);
        }
        plan
    }

    /// `measure`, keeping clear of `ex` (in the coordinates of `n`'s box).
    fn measure_ex(&mut self, n: &Node, w: f32, ex: &[Excl]) -> Size {
        if ex.is_empty() {
            return self.measure(n, w, None);
        }
        let pad = n.boxm.pad;
        let iw = (w - pad.h()).max(0.0);
        let inner: Vec<Excl> = ex.iter().map(|e| e.shift(-pad.left, -pad.top)).collect();
        let c = match &n.kind {
            Kind::Text(p) => {
                let (tw, th) = text::measure_ex(self.fonts, p, iw, &inner);
                Size { w: tw, h: th }
            }
            Kind::Stack { axis: Axis::V, gap, .. } => Size { w: iw, h: self.vstack_plan(n, iw, None, *gap, &inner).total },
            Kind::Stack { axis: Axis::H, gap, .. } if n.role == Role::ListItem => {
                let (marker, body, shift) = self.list_item_split(n, iw, *gap, &inner);
                if shift > 0.0 {
                    return self.measure(n, w - shift, None);
                }
                Size { w: iw, h: marker.h.max(body.h) }
            }
            _ => return self.measure(n, w, None),
        };
        Size { w: c.w + pad.h(), h: c.h + pad.v() }
    }

    /// A list item beside a float: the marker's size, the body's size, and how
    /// far the whole item must move right (a float on the left covers the marker).
    fn list_item_split(&mut self, n: &Node, iw: f32, gap: f32, ex: &[Excl]) -> (Size, Size, f32) {
        let marker = self.measure(&n.children[0], iw, None);
        if let Some(e) = ex.iter().find(|e| e.beside(0.0, marker.h) && e.x0 < marker.w) {
            return (marker, Size::default(), e.x1.max(0.0));
        }
        let off = marker.w + gap;
        let body_ex: Vec<Excl> = ex.iter().map(|e| e.shift(-off, 0.0)).collect();
        let body = match n.children.get(1) {
            Some(b) => self.measure_ex(b, (iw - off).max(0.0), &body_ex),
            None => Size::default(),
        };
        (marker, body, 0.0)
    }

    /// `place`, keeping clear of `ex` (in the coordinates of `r`).
    fn place_ex(&mut self, n: &Node, r: Rect, ex: &[Excl]) -> LNode {
        if ex.is_empty() || !flows(n) {
            return self.place(n, r);
        }
        if n.role == Role::ListItem {
            let (_, _, shift) = self.list_item_split(n, (r.w - n.boxm.pad.h()).max(0.0), hgap(n), &ex.iter().map(|e| e.shift(-n.boxm.pad.left, -n.boxm.pad.top)).collect::<Vec<_>>());
            if shift > 0.0 {
                return self.place(n, Rect::new(r.x + shift, r.y, (r.w - shift).max(0.0), r.h));
            }
        }
        let mut out = LNode { key: n.key.clone(), role: n.role, span: n.span, rect: r, op: n.op.clone(), prims: Vec::new(), children: Vec::new(), text: None, para: None };
        let b = &n.boxm;
        if b.fill.is_some() || b.stroke.is_some() {
            out.prims.push(Prim::Rect { r, fill: b.fill, stroke: b.stroke, radius: b.radius });
        }
        let inner = r.inset(b.pad);
        let iex: Vec<Excl> = ex.iter().map(|e| e.shift(-b.pad.left, -b.pad.top)).collect();
        match &n.kind {
            Kind::Text(p) => {
                let (prims, lay, mut para) = text::paint_ex(self.fonts, p, inner, &iex);
                para.prims = out.prims.len();
                out.para = Some(std::sync::Arc::new(para));
                out.prims.extend(prims);
                out.text = Some(p.runs.iter().map(|r| r.text.as_str()).collect());
                if lay.overflow > EPS {
                    self.diags.error(n.span, format!("slide {}: a word here is {:.0}px wider than its box and had to be broken", self.slide, lay.overflow));
                }
            }
            Kind::Stack { axis: Axis::V, gap, .. } => self.place_flow_vstack(n, inner, *gap, &iex, &mut out),
            Kind::Stack { axis: Axis::H, gap, cross, .. } => {
                // A list item: the marker as usual, the body flowing.
                let marker = self.measure(&n.children[0], inner.w, None);
                let off = marker.w + gap;
                let body_ex: Vec<Excl> = iex.iter().map(|e| e.shift(-off, 0.0)).collect();
                let body_w = (inner.w - off).max(0.0);
                let body = n.children.get(1).map(|b| self.measure_ex(b, body_w, &body_ex)).unwrap_or_default();
                let row_h = marker.h.max(body.h);
                let (my, mh) = cross_place(*cross, inner.y, row_h, marker.h);
                out.children.push(self.place(&n.children[0], Rect::new(inner.x, my, marker.w, mh)));
                if let Some(b) = n.children.get(1) {
                    let (by, bh) = cross_place(*cross, inner.y, row_h, body.h);
                    out.children.push(self.place_ex(b, Rect::new(inner.x + off, by, body_w, bh), &body_ex));
                }
            }
            _ => unreachable!("flows() admits only text and stacks"),
        }
        out
    }

    fn place_flow_vstack(&mut self, n: &Node, inner: Rect, gap: f32, ex: &[Excl], out: &mut LNode) {
        let Kind::Stack { cross, main, .. } = n.kind else { return };
        let plan = self.vstack_plan(n, inner.w, Some(inner.h), gap, ex);
        let dy = match main {
            Align::Center => ((inner.h - plan.total) / 2.0).max(0.0),
            Align::End => (inner.h - plan.total).max(0.0),
            _ => 0.0,
        };
        let limit = inner.bottom() + n.frame.spill;
        let mut over = Over::default();
        for ((c, r), cex) in n.children.iter().zip(&plan.rects).zip(&plan.ex) {
            let (x, w) = if c.frame.float.is_some() || r.w < inner.w { (r.x, r.w) } else { cross_place(cross, 0.0, inner.w, r.w) };
            let cr = Rect::new(inner.x + x, inner.y + dy + r.y, w, r.h);
            let placed = self.place_ex(c, cr, cex);
            if cr.bottom() > limit + EPS && ex.is_empty() {
                over.add(self, c, &placed, limit);
            }
            out.children.push(placed);
        }
        self.too_tall(n, over, plan.total - inner.h - n.frame.spill);
    }

    /// Column widths, CSS auto-layout style: max-content when it fits, else
    /// each column gets its min-content plus a share of what is left in
    /// proportion to how much more it would like.
    fn table_widths(&mut self, n: &Node, cols: usize, avail: f32, stretch: bool) -> Vec<f32> {
        let mut min = vec![0.0f32; cols];
        let mut max = vec![0.0f32; cols];
        for row in &n.children {
            for (k, c) in row.children.iter().enumerate().take(cols) {
                let (a, b) = match &c.kind {
                    Kind::Text(p) => {
                        let (a, b) = text::intrinsic(self.fonts, p);
                        (a + c.boxm.pad.h(), b + c.boxm.pad.h())
                    }
                    _ => {
                        let s = self.measure(c, avail, None);
                        (s.w, s.w)
                    }
                };
                min[k] = min[k].max(a);
                max[k] = max[k].max(b);
            }
        }
        let (smin, smax): (f32, f32) = (min.iter().sum(), max.iter().sum());
        if smax <= avail {
            if stretch && smax > 0.0 {
                return max.iter().map(|m| m * avail / smax).collect();
            }
            return max;
        }
        if smin >= avail || smax - smin < 1e-3 {
            return min;
        }
        let k = (avail - smin) / (smax - smin);
        min.iter().zip(&max).map(|(a, b)| a + (b - a) * k).collect()
    }

    /// Rows re-expressed as grids over the decided widths, with their heights.
    fn table_rows(&mut self, n: &Node, widths: &[f32]) -> Vec<(Node, f32)> {
        n.children
            .iter()
            .map(|row| {
                let mut r = row.clone();
                r.kind = Kind::Grid { cols: widths.to_vec(), gap: 0.0 };
                let h = self.measure(&r, widths.iter().sum(), None).h;
                (r, h)
            })
            .collect()
    }

    fn place_canvas(&mut self, n: &Node, inner: Rect, out: &mut LNode) {
        let keys: Vec<&str> = n.children.iter().filter_map(|c| c.key.as_deref()).collect();
        let mut local: HashMap<String, Rect> = HashMap::new();
        let mut placed: Vec<Option<Rect>> = vec![None; n.children.len()];
        let sizes: Vec<Size> = n.children.iter().map(|c| self.measure(c, inner.w, None)).collect();

        // Unknown references are reported once, up front.
        let mut broken = vec![false; n.children.len()];
        for (i, c) in n.children.iter().enumerate() {
            let mut check = |k: &str, span| {
                if !keys.contains(&k) {
                    broken[i] = true;
                    self.diags.error(span, format!("slide {}: no element `#{k}` in this canvas", self.slide)).hint(hint_for(k, &keys));
                }
            };
            if let Some(p) = &c.place {
                for e in [&p.x, &p.y] {
                    for d in e.deps() {
                        check(d, e.span.or(c.span));
                    }
                }
            }
            if let Kind::Connector { from, to, .. } = &c.kind {
                check(&from.key, from.span.or(c.span));
                check(&to.key, to.span.or(c.span));
            }
        }

        // Evaluate positions in dependency order.
        loop {
            let mut progress = false;
            for (i, c) in n.children.iter().enumerate() {
                if placed[i].is_some() || broken[i] || matches!(c.kind, Kind::Connector { .. }) {
                    continue;
                }
                let p = c.place.clone().unwrap_or(Place { x: Expr::num(0.0), y: Expr::num(0.0), origin: (Edge::Left, Edge::Top) });
                let (Some(x), Some(y)) = (eval(&p.x, &local), eval(&p.y, &local)) else { continue };
                let s = sizes[i];
                let x = match p.origin.0 {
                    Edge::Cx => x - s.w / 2.0,
                    Edge::Right => x - s.w,
                    _ => x,
                };
                let y = match p.origin.1 {
                    Edge::Cy => y - s.h / 2.0,
                    Edge::Bottom => y - s.h,
                    _ => y,
                };
                let r = Rect::new(x, y, s.w, s.h);
                if let Some(k) = &c.key {
                    local.insert(k.clone(), r);
                }
                placed[i] = Some(r);
                progress = true;
            }
            if !progress {
                break;
            }
        }
        for (i, c) in n.children.iter().enumerate() {
            if placed[i].is_none() && !broken[i] && !matches!(c.kind, Kind::Connector { .. }) {
                self.diags
                    .error(c.span, format!("slide {}: the position of this element depends on itself", self.slide))
                    .hint("anchor expressions must form a chain that starts at a number");
            }
        }

        let bounds = Rect::new(0.0, 0.0, inner.w, inner.h);
        for (i, c) in n.children.iter().enumerate() {
            match &c.kind {
                Kind::Connector { from, to, color, width, head } => {
                    let (Some(a), Some(b)) = (local.get(&from.key), local.get(&to.key)) else { continue };
                    let pa = point(a, from.edge);
                    let pb = point(b, to.edge);
                    let (ax, ay) = (inner.x + pa.0, inner.y + pa.1);
                    let (bx, by) = (inner.x + pb.0, inner.y + pb.1);
                    let mut ln = self.place(c, Rect::new(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs()));
                    let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt().max(1e-3);
                    let (ux, uy) = ((bx - ax) / len, (by - ay) / len);
                    let hl = if *head { width * 4.5 } else { 0.0 };
                    ln.prims.push(Prim::Line { a: (ax, ay), b: (bx - ux * hl * 0.8, by - uy * hl * 0.8), color: *color, width: *width });
                    if *head {
                        let (px, py) = (-uy, ux);
                        let hw = width * 2.6;
                        ln.prims.push(Prim::Poly {
                            pts: vec![(bx, by), (bx - ux * hl + px * hw, by - uy * hl + py * hw), (bx - ux * hl - px * hw, by - uy * hl - py * hw)],
                            fill: *color,
                        });
                    }
                    out.children.push(ln);
                }
                _ => {
                    let Some(lr) = placed[i] else { continue };
                    let ex = lr.excess(&bounds);
                    if ex > EPS {
                        self.diags
                            .error(c.span, format!("slide {}: this element sits {:.0}px outside its canvas ({:.0}×{:.0})", self.slide, ex, inner.w, inner.h))
                            .hint("move it, or make the canvas taller with `h=`");
                    }
                    out.children.push(self.place(c, Rect::new(inner.x + lr.x, inner.y + lr.y, lr.w, lr.h)));
                }
            }
        }
    }
}

fn eval(e: &Expr, local: &HashMap<String, Rect>) -> Option<f32> {
    let mut v = 0.0;
    for (sign, t) in &e.terms {
        v += sign
            * match t {
                Term::Num(n) => *n,
                Term::Anchor(k, edge) => {
                    let r = local.get(k)?;
                    match edge {
                        Edge::Left => r.x,
                        Edge::Right => r.right(),
                        Edge::Top => r.y,
                        Edge::Bottom => r.bottom(),
                        Edge::Cx => r.cx(),
                        Edge::Cy => r.cy(),
                    }
                }
            };
    }
    Some(v)
}

fn point(r: &Rect, e: Edge) -> (f32, f32) {
    match e {
        Edge::Left => (r.x, r.cy()),
        Edge::Right => (r.right(), r.cy()),
        Edge::Top => (r.cx(), r.y),
        Edge::Bottom => (r.cx(), r.bottom()),
        Edge::Cx | Edge::Cy => (r.cx(), r.cy()),
    }
}

struct Plan {
    rects: Vec<Rect>,
    ex: Vec<Vec<Excl>>,
    total: f32,
}

fn has_float(n: &Node) -> bool {
    n.children.iter().any(|c| c.frame.float.is_some())
}

/// Blocks that can run beside a float line by line: text, and stacks of it.
/// Code, tables, figures, callouts and the like move as a whole.
fn flows(n: &Node) -> bool {
    match &n.kind {
        Kind::Text(p) => p.wrap && n.frame.w.is_none(),
        Kind::Stack { axis: Axis::V, .. } => matches!(n.role, Role::Group | Role::List) && n.boxm.fill.is_none() && n.frame.h.is_none(),
        Kind::Stack { axis: Axis::H, .. } => n.role == Role::ListItem && n.children.len() == 2,
        _ => false,
    }
}

fn hgap(n: &Node) -> f32 {
    match n.kind {
        Kind::Stack { gap, .. } => gap,
        _ => 0.0,
    }
}

fn cross_place(a: Align, start: f32, avail: f32, size: f32) -> (f32, f32) {
    match a {
        Align::Stretch => (start, avail),
        Align::Start => (start, size.min(avail.max(size))),
        Align::Center => (start + (avail - size) / 2.0, size),
        Align::End => (start + avail - size, size),
    }
}

fn grid_widths(cols: &[f32], w: f32, gap: f32) -> Vec<f32> {
    let total: f32 = cols.iter().sum::<f32>().max(1e-6);
    let avail = (w - gap * (cols.len().saturating_sub(1)) as f32).max(0.0);
    cols.iter().map(|c| avail * c / total).collect()
}
