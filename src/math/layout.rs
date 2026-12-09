//! Math layout after TeX's rules, with the measurements the font gives in its
//! OpenType MATH table (script shifts, fraction gaps, stretchy glyphs).

use super::parse::{ArrayKind, Level, Node, TextFont};
use super::symbols::{styled, Class, Variant};
use crate::base::Color;
use crate::text::{FontEntry, FontId, Fonts};
use rustybuzz::ttf_parser::{math, GlyphId};

/// A positioned piece of math. Coordinates are relative to the formula's
/// origin on the baseline, `y` upwards.
#[derive(Clone, Debug)]
pub enum Item {
    Glyph { font: FontId, id: u16, x: f32, y: f32, size: f32, text: String, color: Option<Color> },
    Rule { x: f32, y: f32, w: f32, h: f32, color: Option<Color> },
}

#[derive(Clone, Debug, Default)]
pub struct MathBox {
    pub w: f32,
    /// Height above and depth below the baseline. A lone glyph whose ink
    /// starts above the baseline has a negative depth.
    pub h: f32,
    pub d: f32,
    pub items: Vec<Item>,
    italic: f32,
    /// Where an accent over this box is centred; `None` means the middle.
    top_accent: Option<f32>,
}

impl MathBox {
    fn empty(w: f32) -> MathBox {
        MathBox { w, ..Default::default() }
    }

    /// Draw `b` with its origin at (x, y).
    fn add(&mut self, b: MathBox, x: f32, y: f32) {
        self.h = self.h.max(b.h + y);
        self.d = self.d.max(b.d - y);
        for mut it in b.items {
            match &mut it {
                Item::Glyph { x: ix, y: iy, .. } | Item::Rule { x: ix, y: iy, .. } => {
                    *ix += x;
                    *iy += y;
                }
            }
            self.items.push(it);
        }
    }

    fn rule(&mut self, x: f32, y: f32, w: f32, h: f32, color: Option<Color>) {
        self.items.push(Item::Rule { x, y, w, h, color });
        self.h = self.h.max(y + h);
        self.d = self.d.max(-y);
    }

    fn shift_up(&mut self, dy: f32) {
        let b = std::mem::take(self);
        let (w, italic, top_accent) = (b.w, b.italic, b.top_accent);
        let mut n = MathBox { h: f32::MIN, d: f32::MIN, ..Default::default() };
        let (h, d) = (b.h, b.d);
        n.add(b, 0.0, dy);
        n.h = h + dy;
        n.d = d - dy;
        n.w = w;
        n.italic = italic;
        n.top_accent = top_accent;
        *self = n;
    }
}

#[derive(Clone, Copy, Debug)]
struct St {
    level: Level,
    cramped: bool,
}

impl St {
    fn smaller(l: Level) -> Level {
        match l {
            Level::Display | Level::Text => Level::Script,
            _ => Level::ScriptScript,
        }
    }
    fn sup(self) -> St {
        St { level: St::smaller(self.level), cramped: self.cramped }
    }
    fn sub(self) -> St {
        St { level: St::smaller(self.level), cramped: true }
    }
    fn frac_level(self) -> Level {
        match self.level {
            Level::Display => Level::Text,
            Level::Text => Level::Script,
            _ => Level::ScriptScript,
        }
    }
    fn num(self) -> St {
        St { level: self.frac_level(), cramped: self.cramped }
    }
    fn den(self) -> St {
        St { level: self.frac_level(), cramped: true }
    }
    fn cramp(self) -> St {
        St { cramped: true, ..self }
    }
    fn display(self) -> bool {
        self.level == Level::Display
    }
}

pub struct Ctx<'a> {
    fonts: &'a Fonts,
    f: &'a FontEntry,
    table: Option<math::Table<'static>>,
    base: f32,
    color: Option<Color>,
}

type K = fn(&math::Constants<'static>) -> i16;

const SPACING: [[i8; 8]; 8] = [
    // Ord Op Bin Rel Open Close Punct Inner
    [0, 1, -2, -3, 0, 0, 0, -1],   // Ord
    [1, 1, 0, -3, 0, 0, 0, -1],    // Op
    [-2, -2, 0, 0, -2, 0, 0, -2],  // Bin
    [-3, -3, 0, 0, -3, 0, 0, -3],  // Rel
    [0, 0, 0, 0, 0, 0, 0, 0],      // Open
    [0, 1, -2, -3, 0, 0, 0, -1],   // Close
    [-1, -1, 0, -1, -1, -1, -1, -1], // Punct
    [-1, 1, -2, -3, -1, 0, -1, -1], // Inner
];

fn class_index(c: Class) -> usize {
    match c {
        Class::Ord => 0,
        Class::Op => 1,
        Class::Bin => 2,
        Class::Rel => 3,
        Class::Open => 4,
        Class::Close => 5,
        Class::Punct => 6,
        Class::Inner => 7,
    }
}

enum A {
    Atom { class: Class, b: MathBox },
    Space(f32),
}

impl<'a> Ctx<'a> {
    pub fn new(fonts: &'a Fonts, base: f32) -> Ctx<'a> {
        let f = fonts.get(FontId::Math);
        let table = f.face.tables().math;
        Ctx { fonts, f, table, base, color: None }
    }

    pub fn layout(&mut self, nodes: &[Node], display: bool) -> MathBox {
        let st = St { level: if display { Level::Display } else { Level::Text }, cramped: false };
        let mut b = self.list(nodes, st);
        b.w += b.italic;
        b
    }

    /// A plain text fallback, used when the source does not parse.
    pub fn plain(&mut self, text: &str) -> MathBox {
        self.text_box(text, FontId::Sans, St { level: Level::Text, cramped: false })
    }

    // ------------------------------------------------------------ measures

    fn size(&self, st: St) -> f32 {
        let pct = |k: K, default: f32| self.table.and_then(|t| t.constants).map_or(default, |c| k(&c) as f32 / 100.0);
        self.base
            * match st.level {
                Level::Display | Level::Text => 1.0,
                Level::Script => pct(|c| c.script_percent_scale_down(), 0.7),
                Level::ScriptScript => pct(|c| c.script_script_percent_scale_down(), 0.5),
            }
    }

    fn mu(&self, st: St) -> f32 {
        self.size(st) / 18.0
    }

    /// A MATH constant in pixels at the size of `st`; `default` is in em.
    fn k(&self, st: St, k: K, default: f32) -> f32 {
        let em = self.table.and_then(|t| t.constants).map_or(default, |c| k(&c) as f32 / self.f.upem);
        em * self.size(st)
    }

    fn axis(&self, st: St) -> f32 {
        self.k(st, |c| c.axis_height().value, 0.25)
    }

    // -------------------------------------------------------------- glyphs

    fn glyph_box(&self, font: FontId, id: u16, size: f32, text: &str) -> MathBox {
        let fe = self.fonts.get(font);
        let s = size / fe.upem;
        let g = GlyphId(id);
        let adv = fe.face.glyph_hor_advance(g).unwrap_or(0) as f32 * s;
        let (h, d) = fe.face.glyph_bounding_box(g).map_or((0.0, 0.0), |r| (r.y_max as f32 * s, -(r.y_min as f32) * s));
        let mut b = MathBox { w: adv, h, d, ..Default::default() };
        if font == FontId::Math {
            if let Some(info) = self.table.and_then(|t| t.glyph_info) {
                b.italic = info.italic_corrections.and_then(|v| v.get(g)).map_or(0.0, |v| v.value as f32 * s);
                b.top_accent = info.top_accent_attachments.and_then(|v| v.get(g)).map(|v| v.value as f32 * s);
            }
        }
        b.items.push(Item::Glyph { font, id, x: 0.0, y: 0.0, size, text: text.to_string(), color: self.color });
        b
    }

    /// The math font's glyph for `ch`, with the script-size forms (`ssty`) in scripts.
    fn math_glyph(&self, ch: char, st: St) -> Option<u16> {
        let base = self.f.face.glyph_index(ch)?.0;
        let ssty = match st.level {
            Level::Script => 1,
            Level::ScriptScript => 2,
            _ => return Some(base),
        };
        let mut buf = rustybuzz::UnicodeBuffer::new();
        buf.push_str(ch.encode_utf8(&mut [0; 4]));
        buf.guess_segment_properties();
        let feat = rustybuzz::Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(b"ssty"), ssty, ..);
        let out = rustybuzz::shape(&self.f.face, &[feat], buf);
        match out.glyph_infos() {
            [one] if one.glyph_id != 0 => Some(one.glyph_id as u16),
            _ => Some(base),
        }
    }

    fn char_box(&self, ch: char, var: Variant, st: St) -> MathBox {
        let size = self.size(st);
        let c = styled(ch, var);
        let text = ch.to_string();
        if let Some(id) = self.math_glyph(c, st).or_else(|| self.math_glyph(ch, st)) {
            return self.glyph_box(FontId::Math, id, size, &text);
        }
        for font in [FontId::Sans, FontId::Mono] {
            if let Some(id) = self.fonts.get(font).face.glyph_index(ch) {
                return self.glyph_box(font, id.0, size, &text);
            }
        }
        self.glyph_box(FontId::Math, 0, size, &text)
    }

    fn text_box(&self, text: &str, font: FontId, st: St) -> MathBox {
        let size = self.size(st);
        let mut b = MathBox::default();
        let mut x = 0.0;
        // Characters the text font lacks come from the main text font.
        let mut segs: Vec<(FontId, String)> = Vec::new();
        for ch in text.chars() {
            let f = if font != FontId::Sans && self.fonts.get(font).face.glyph_index(ch).is_none() && !ch.is_whitespace() { FontId::Sans } else { font };
            match segs.last_mut() {
                Some((lf, s)) if *lf == f => s.push(ch),
                _ => segs.push((f, ch.to_string())),
            }
        }
        for (font, seg) in segs {
            let fe = self.fonts.get(font);
            let mut buf = rustybuzz::UnicodeBuffer::new();
            buf.push_str(&seg);
            buf.guess_segment_properties();
            let out = rustybuzz::shape(&fe.face, &[], buf);
            let s = size / fe.upem;
            let infos = out.glyph_infos();
            let pos = out.glyph_positions();
            for k in 0..infos.len() {
                let c = infos[k].cluster as usize;
                let end = infos[k + 1..].iter().map(|i| i.cluster as usize).find(|&e| e > c).unwrap_or(seg.len());
                let txt = if k > 0 && infos[k - 1].cluster as usize == c { "" } else { &seg[c..end.max(c)] };
                let mut g = self.glyph_box(font, infos[k].glyph_id as u16, size, txt);
                g.items.iter_mut().for_each(|it| {
                    if let Item::Glyph { x: gx, y: gy, .. } = it {
                        *gx += pos[k].x_offset as f32 * s;
                        *gy += pos[k].y_offset as f32 * s;
                    }
                });
                let adv = pos[k].x_advance as f32 * s;
                g.w = adv;
                b.add(g, x, 0.0);
                x += adv;
            }
        }
        b.w = x;
        b
    }

    /// A glyph for `ch` at least `target` long (tall if `vertical`), from the
    /// font's size variants or, failing those, assembled from parts.
    fn stretch(&self, ch: char, target: f32, vertical: bool, st: St) -> MathBox {
        let size = self.size(st);
        let text = ch.to_string();
        let Some(id) = self.f.face.glyph_index(ch) else { return self.char_box(ch, Variant::Upright, st) };
        let s = size / self.f.upem;
        let variants = self.table.and_then(|t| t.variants);
        let con = variants.and_then(|v| if vertical { v.vertical_constructions.get(id) } else { v.horizontal_constructions.get(id) });
        let Some(con) = con else { return self.glyph_box(FontId::Math, id.0, size, &text) };
        let mut last = None;
        for v in con.variants {
            last = Some(v.variant_glyph);
            if v.advance_measurement as f32 * s >= target {
                return self.glyph_box(FontId::Math, v.variant_glyph.0, size, &text);
            }
        }
        if let Some(asm) = con.assembly {
            return self.assemble(&asm, variants.map_or(0.0, |v| v.min_connector_overlap as f32), target / s, vertical, size, &text);
        }
        self.glyph_box(FontId::Math, last.unwrap_or(id).0, size, &text)
    }

    fn assemble(&self, asm: &math::GlyphAssembly, min_ov: f32, target: f32, vertical: bool, size: f32, text: &str) -> MathBox {
        let parts: Vec<math::GlyphPart> = asm.parts.into_iter().collect();
        let has_ext = parts.iter().any(|p| p.part_flags.extender());
        let expand = |reps: usize| -> Vec<math::GlyphPart> {
            let mut v = Vec::new();
            for p in &parts {
                let n = if p.part_flags.extender() { reps } else { 1 };
                v.extend(std::iter::repeat_n(*p, n));
            }
            v
        };
        let full = |seq: &[math::GlyphPart]| seq.iter().map(|p| p.full_advance as f32).sum::<f32>() - min_ov * (seq.len().saturating_sub(1)) as f32;
        let mut reps = 1;
        let mut seq = expand(reps);
        while full(&seq) < target && has_ext && reps < 200 {
            reps += 1;
            seq = expand(reps);
        }
        // Spread the excess over the joints, within what each connector allows.
        let joints: Vec<f32> = seq.windows(2).map(|w| (w[0].end_connector_length.min(w[1].start_connector_length) as f32).max(min_ov)).collect();
        let excess = (full(&seq) - target).max(0.0);
        let room: f32 = joints.iter().map(|j| j - min_ov).sum();
        let ratio = if room > 0.0 { (excess / room).min(1.0) } else { 0.0 };
        let s = size / self.f.upem;
        let mut b = MathBox::default();
        let mut pos = 0.0;
        for (i, p) in seq.iter().enumerate() {
            let g = self.glyph_box(FontId::Math, p.glyph_id.0, size, text);
            if vertical {
                b.w = b.w.max(g.w);
                b.add(g, 0.0, pos * s);
            } else {
                b.add(g, pos * s, 0.0);
            }
            if let Some(j) = joints.get(i) {
                pos += p.full_advance as f32 - (min_ov + (j - min_ov) * ratio);
            } else {
                pos += p.full_advance as f32;
            }
        }
        if vertical {
            b.h = pos * s;
            b.d = 0.0;
        } else {
            b.w = pos * s;
        }
        b.italic = asm.italics_correction.value as f32 * s;
        b
    }

    /// A delimiter at least `target` tall, centred on the math axis.
    fn delim(&self, ch: Option<char>, target: f32, st: St) -> MathBox {
        let Some(ch) = ch else { return MathBox::empty(0.12 * self.size(st)) };
        let mut b = self.stretch(ch, target, true, st);
        let shift = self.axis(st) - (b.h - b.d) / 2.0;
        b.shift_up(shift);
        b.italic = 0.0;
        b
    }

    // ---------------------------------------------------------------- lists

    fn list(&mut self, nodes: &[Node], st: St) -> MathBox {
        let saved = self.color;
        let mut st = st;
        let mut atoms: Vec<A> = Vec::new();
        for n in nodes {
            match n {
                Node::Style(l) => st = St { level: *l, cramped: st.cramped },
                Node::SetColor(c) => self.color = Some(*c),
                Node::Space(mu) => atoms.push(A::Space(mu * self.mu(st))),
                _ => {
                    let (class, mut b) = self.node(n, st);
                    if matches!(n, Node::Op { big: true, .. }) {
                        // A large operator's advance already covers its overhang.
                        b.italic = 0.0;
                    }
                    atoms.push(A::Atom { class, b });
                }
            }
        }
        self.color = saved;

        // A binary operator with nothing to combine becomes ordinary (−x, a = −b).
        let idx: Vec<usize> = atoms.iter().enumerate().filter(|(_, a)| matches!(a, A::Atom { .. })).map(|(i, _)| i).collect();
        let class_at = |atoms: &[A], i: usize| match &atoms[i] {
            A::Atom { class, .. } => *class,
            A::Space(_) => Class::Ord,
        };
        for (k, &i) in idx.iter().enumerate() {
            let prev = k.checked_sub(1).map(|p| class_at(&atoms, idx[p]));
            let cur = class_at(&atoms, i);
            if cur == Class::Bin && (prev.is_none() || matches!(prev, Some(Class::Bin | Class::Op | Class::Rel | Class::Open | Class::Punct))) {
                if let A::Atom { class, .. } = &mut atoms[i] {
                    *class = Class::Ord;
                }
            }
            if matches!(cur, Class::Rel | Class::Close | Class::Punct) && prev == Some(Class::Bin) {
                if let A::Atom { class, .. } = &mut atoms[idx[k - 1]] {
                    *class = Class::Ord;
                }
            }
        }
        if let Some(&last) = idx.last() {
            if class_at(&atoms, last) == Class::Bin {
                if let A::Atom { class, .. } = &mut atoms[last] {
                    *class = Class::Ord;
                }
            }
        }

        let mut out = MathBox::default();
        let mut x = 0.0;
        let mut prev: Option<Class> = None;
        let single = idx.len() == 1;
        for a in atoms {
            match a {
                A::Space(w) => x += w,
                A::Atom { class, mut b } => {
                    if let Some(p) = prev {
                        let sp = SPACING[class_index(p)][class_index(class)];
                        if sp > 0 || (sp < 0 && st.level <= Level::Text) {
                            x += [0.0, 3.0, 4.0, 5.0][sp.unsigned_abs() as usize] * self.mu(st);
                        }
                    }
                    // A lone atom hands its italic correction and accent point to the caller.
                    if single {
                        out.top_accent = b.top_accent;
                        out.italic = b.italic;
                    }
                    let adv = b.w + if single { 0.0 } else { b.italic };
                    b.italic = 0.0;
                    out.add(b, x, 0.0);
                    x += adv;
                    prev = Some(class);
                }
            }
        }
        out.w = x;
        out
    }

    fn node(&mut self, n: &Node, st: St) -> (Class, MathBox) {
        match n {
            Node::Sym { ch, class, var } => (*class, self.char_box(*ch, *var, st)),
            Node::Text { text, font } => {
                let f = match font {
                    TextFont::Regular => FontId::Serif,
                    TextFont::Bold => FontId::SerifBold,
                    TextFont::Mono => FontId::Mono,
                };
                (Class::Ord, self.text_box(text, f, st))
            }
            Node::Op { text, big, .. } => (Class::Op, self.op(text, *big, st)),
            Node::Group(v) => (Class::Ord, self.list(v, st)),
            Node::Classed(c, v) => (*c, self.list(v, st)),
            Node::Scripts { base, sup, sub } => self.scripts(base, sup.as_deref(), sub.as_deref(), st),
            Node::Frac { num, den, rule, level, delims } => (Class::Inner, self.frac(num, den, *rule, *level, *delims, st)),
            Node::Sqrt { index, body } => (Class::Ord, self.sqrt(index.as_deref(), body, st)),
            Node::Delimited { left, right, parts, middles } => (Class::Inner, self.delimited(*left, *right, parts, middles, st)),
            Node::Big { ch, size, class } => {
                let em = self.size(st);
                let target = [1.2, 1.8, 2.4, 3.0][(*size as usize).clamp(1, 4) - 1] * em;
                (*class, self.delim(*ch, target, st))
            }
            Node::Accent { ch, stretch, body } => (Class::Ord, self.accent(*ch, *stretch, body, st)),
            Node::Bar { over, body } => (Class::Ord, self.bar(*over, body, st)),
            Node::Brace { over, body } => (Class::Ord, self.brace(*over, body, st)),
            Node::Stack { base, over, under, class } => {
                let (bc, b) = if base.len() == 1 { self.node(&base[0], st) } else { (Class::Ord, self.list(base, st)) };
                let o = over.as_ref().map(|v| self.list(v, st.sup()));
                let u = under.as_ref().map(|v| self.list(v, st.sub()));
                (class.unwrap_or(bc), self.limits(b, o, u, st))
            }
            Node::XArrow { ch, over, under } => (Class::Rel, self.xarrow(*ch, over, under.as_deref(), st)),
            Node::Color(c, v) => {
                let saved = self.color;
                self.color = Some(*c);
                let r = if v.len() == 1 { self.node(&v[0], st) } else { (Class::Ord, self.list(v, st)) };
                self.color = saved;
                r
            }
            Node::Array { kind, aligns, rows, delims } => {
                let class = if delims.0.is_some() || delims.1.is_some() { Class::Inner } else { Class::Ord };
                (class, self.array(*kind, aligns, rows, *delims, st))
            }
            Node::Space(mu) => (Class::Ord, MathBox::empty(mu * self.mu(st))),
            Node::Style(_) | Node::SetColor(_) => (Class::Ord, MathBox::default()),
        }
    }

    fn op(&mut self, text: &str, big: bool, st: St) -> MathBox {
        if !big {
            let mut b = MathBox::default();
            for ch in text.chars() {
                if ch == ' ' {
                    b.w += 3.0 * self.mu(st);
                    continue;
                }
                let g = self.char_box(ch, Variant::Upright, st);
                let w = g.w;
                b.add(g, b.w, 0.0);
                b.w += w;
            }
            return b;
        }
        let ch = text.chars().next().unwrap_or('∑');
        let mut b = if st.display() {
            let min = self.k(st, |c| c.display_operator_min_height() as i16, 1.3);
            // The first size variant tall enough, else the largest; never an assembly.
            let size = self.size(st);
            let s = size / self.f.upem;
            match self.f.face.glyph_index(ch) {
                Some(id) => {
                    let con = self.table.and_then(|t| t.variants).and_then(|v| v.vertical_constructions.get(id));
                    let mut pick = id;
                    if let Some(con) = con {
                        for v in con.variants {
                            pick = v.variant_glyph;
                            if v.advance_measurement as f32 * s >= min {
                                break;
                            }
                        }
                    }
                    self.glyph_box(FontId::Math, pick.0, size, text)
                }
                None => self.char_box(ch, Variant::Upright, st),
            }
        } else {
            self.char_box(ch, Variant::Upright, st)
        };
        let shift = self.axis(st) - (b.h - b.d) / 2.0;
        b.shift_up(shift);
        b
    }

    fn scripts(&mut self, base: &Node, sup: Option<&[Node]>, sub: Option<&[Node]>, st: St) -> (Class, MathBox) {
        let limits = match base {
            Node::Op { display_limits, limits, .. } => limits.unwrap_or(*display_limits && st.display()),
            Node::Brace { .. } => true,
            _ => false,
        };
        let is_char = matches!(base, Node::Sym { .. });
        let (class, b) = self.node(base, st);
        let class = if matches!(base, Node::Brace { .. }) { Class::Op } else { class };
        let supb = sup.map(|v| self.list(v, st.sup()));
        let subb = sub.map(|v| self.list(v, st.sub()));
        if limits {
            return (class, self.limits(b, supb, subb, st));
        }
        // Letters: the superscript clears the overhang. Large operators (∫):
        // the advance covers it, and the subscript tucks in under it.
        let big = matches!(base, Node::Op { big: true, .. });
        let (sup_x, sub_x) = if big { (b.w, b.w - b.italic) } else { (b.w + b.italic, b.w) };
        let italic = if big { 0.0 } else { b.italic };
        let mut out = MathBox::default();
        let bw = b.w;
        let (bh, bd) = (b.h, b.d);
        out.add(b, 0.0, 0.0);
        let k = |s: &Self, f: K, d: f32| s.k(st, f, d);
        let (u, v) = if is_char {
            (0.0, 0.0)
        } else {
            (bh - k(self, |c| c.superscript_baseline_drop_max().value, 0.39), bd + k(self, |c| c.subscript_baseline_drop_min().value, 0.05))
        };
        let mut width = bw;
        match (supb, subb) {
            (Some(p), None) => {
                let up = if st.cramped { k(self, |c| c.superscript_shift_up_cramped().value, 0.29) } else { k(self, |c| c.superscript_shift_up().value, 0.36) };
                let shift = u.max(up).max(p.d + k(self, |c| c.superscript_bottom_min().value, 0.1));
                width = width.max(sup_x + p.w);
                out.add(p, sup_x, shift);
            }
            (None, Some(b)) => {
                let shift = v.max(k(self, |c| c.subscript_shift_down().value, 0.2)).max(b.h - k(self, |c| c.subscript_top_max().value, 0.35));
                width = width.max(sub_x + b.w);
                out.add(b, sub_x, -shift);
            }
            (Some(p), Some(b)) => {
                let up = if st.cramped { k(self, |c| c.superscript_shift_up_cramped().value, 0.29) } else { k(self, |c| c.superscript_shift_up().value, 0.36) };
                let mut sup_shift = u.max(up).max(p.d + k(self, |c| c.superscript_bottom_min().value, 0.1));
                let mut sub_shift = v.max(k(self, |c| c.subscript_shift_down().value, 0.2));
                let gap = (sup_shift - p.d) - (b.h - sub_shift);
                let min_gap = k(self, |c| c.sub_superscript_gap_min().value, 0.16);
                if gap < min_gap {
                    sub_shift += min_gap - gap;
                    let psi = k(self, |c| c.superscript_bottom_max_with_subscript().value, 0.34) - (sup_shift - p.d);
                    if psi > 0.0 {
                        sup_shift += psi;
                        sub_shift -= psi;
                    }
                }
                width = width.max(sup_x + p.w).max(sub_x + b.w);
                out.add(p, sup_x, sup_shift);
                out.add(b, sub_x, -sub_shift);
            }
            (None, None) => {
                width += italic;
            }
        }
        out.w = width + k(self, |c| c.space_after_script().value, 0.05);
        (class, out)
    }

    fn limits(&mut self, b: MathBox, sup: Option<MathBox>, sub: Option<MathBox>, st: St) -> MathBox {
        let italic = b.italic;
        let w = b.w.max(sup.as_ref().map_or(0.0, |p| p.w)).max(sub.as_ref().map_or(0.0, |p| p.w));
        let (bh, bd, bw) = (b.h, b.d, b.w);
        let mut out = MathBox::default();
        out.add(b, (w - bw) / 2.0, 0.0);
        if let Some(p) = sup {
            let rise = self.k(st, |c| c.upper_limit_baseline_rise_min().value, 0.2).max(self.k(st, |c| c.upper_limit_gap_min().value, 0.1) + p.d);
            let pw = p.w;
            out.add(p, (w - pw) / 2.0 + italic / 2.0, bh + rise);
        }
        if let Some(q) = sub {
            let drop = self.k(st, |c| c.lower_limit_baseline_drop_min().value, 0.6).max(self.k(st, |c| c.lower_limit_gap_min().value, 0.17) + q.h);
            let qw = q.w;
            out.add(q, (w - qw) / 2.0 - italic / 2.0, -(bd + drop));
        }
        out.w = w;
        out
    }

    fn frac(&mut self, num: &[Node], den: &[Node], rule: bool, level: Option<Level>, delims: Option<(char, char)>, st: St) -> MathBox {
        let st = match level {
            Some(l) => St { level: l, ..st },
            None => st,
        };
        let n = self.list(num, st.num());
        let d = self.list(den, st.den());
        let axis = self.axis(st);
        let disp = st.display();
        let (mut up, mut down);
        let t;
        if rule {
            t = self.k(st, |c| c.fraction_rule_thickness().value, 0.06);
            up = if disp { self.k(st, |c| c.fraction_numerator_display_style_shift_up().value, 0.68) } else { self.k(st, |c| c.fraction_numerator_shift_up().value, 0.39) };
            down = if disp { self.k(st, |c| c.fraction_denominator_display_style_shift_down().value, 0.69) } else { self.k(st, |c| c.fraction_denominator_shift_down().value, 0.34) };
            let gn = if disp { self.k(st, |c| c.fraction_num_display_style_gap_min().value, 0.2) } else { self.k(st, |c| c.fraction_numerator_gap_min().value, 0.07) };
            let gd = if disp { self.k(st, |c| c.fraction_denom_display_style_gap_min().value, 0.2) } else { self.k(st, |c| c.fraction_denominator_gap_min().value, 0.07) };
            up = up.max(axis + t / 2.0 + gn + n.d);
            down = down.max(gd + t / 2.0 + d.h - axis);
        } else {
            t = 0.0;
            up = if disp { self.k(st, |c| c.stack_top_display_style_shift_up().value, 0.68) } else { self.k(st, |c| c.stack_top_shift_up().value, 0.44) };
            down = if disp { self.k(st, |c| c.stack_bottom_display_style_shift_down().value, 0.69) } else { self.k(st, |c| c.stack_bottom_shift_down().value, 0.35) };
            let gap = if disp { self.k(st, |c| c.stack_display_style_gap_min().value, 0.35) } else { self.k(st, |c| c.stack_gap_min().value, 0.15) };
            let clear = (up - n.d) - (d.h - down);
            if clear < gap {
                up += (gap - clear) / 2.0;
                down += (gap - clear) / 2.0;
            }
        }
        let pad = 0.12 * self.size(st);
        let inner = n.w.max(d.w);
        let mut out = MathBox::default();
        let (nw, dw) = (n.w, d.w);
        out.add(n, pad + (inner - nw) / 2.0, up);
        out.add(d, pad + (inner - dw) / 2.0, -down);
        if rule {
            out.rule(pad, axis - t / 2.0, inner, t, self.color);
        }
        out.w = inner + 2.0 * pad;
        match delims {
            Some((l, r)) => self.wrap_delims(Some(l), Some(r), out, st),
            None => out,
        }
    }

    fn target_for(&self, h: f32, d: f32, st: St) -> f32 {
        let axis = self.axis(st);
        let dist = (h - axis).max(d + axis);
        (2.0 * dist * 0.901).max(2.0 * dist - 0.5 * self.size(st))
    }

    fn wrap_delims(&mut self, l: Option<char>, r: Option<char>, inner: MathBox, st: St) -> MathBox {
        let target = self.target_for(inner.h, inner.d, st);
        let lb = self.delim(l, target, st);
        let rb = self.delim(r, target, st);
        let mut out = MathBox::default();
        let mut x = 0.0;
        for b in [lb, inner, rb] {
            let w = b.w;
            out.add(b, x, 0.0);
            x += w;
        }
        out.w = x;
        out
    }

    fn delimited(&mut self, left: Option<char>, right: Option<char>, parts: &[Vec<Node>], middles: &[Option<char>], st: St) -> MathBox {
        let boxes: Vec<MathBox> = parts.iter().map(|p| self.list(p, st)).collect();
        let h = boxes.iter().map(|b| b.h).fold(0.0, f32::max);
        let d = boxes.iter().map(|b| b.d).fold(0.0, f32::max);
        let target = self.target_for(h, d, st);
        let mut seq = vec![self.delim(left, target, st)];
        for (i, b) in boxes.into_iter().enumerate() {
            if i > 0 {
                seq.push(self.delim(middles[i - 1], target, st));
            }
            seq.push(b);
        }
        seq.push(self.delim(right, target, st));
        let mut out = MathBox::default();
        let mut x = 0.0;
        for b in seq {
            let w = b.w + b.italic;
            out.add(b, x, 0.0);
            x += w;
        }
        out.w = x;
        out
    }

    fn sqrt(&mut self, index: Option<&[Node]>, body: &[Node], st: St) -> MathBox {
        let b = self.list(body, st.cramp());
        let t = self.k(st, |c| c.radical_rule_thickness().value, 0.06);
        let mut gap = if st.display() { self.k(st, |c| c.radical_display_style_vertical_gap().value, 0.15) } else { self.k(st, |c| c.radical_vertical_gap().value, 0.08) };
        let extra = self.k(st, |c| c.radical_extra_ascender().value, 0.06);
        let need = b.h + b.d + gap + t;
        let mut surd = self.stretch('√', need, true, st);
        let total = surd.h + surd.d;
        if total > need {
            gap += (total - need) / 2.0;
        }
        let shift = b.h + gap + t - surd.h;
        surd.shift_up(shift);
        let mut out = MathBox::default();
        let mut x = 0.0;
        if let Some(idx) = index {
            let ib = self.list(idx, St { level: Level::ScriptScript, cramped: false });
            let before = self.k(st, |c| c.radical_kern_before_degree().value, 0.28);
            let after = self.k(st, |c| c.radical_kern_after_degree().value, -0.56);
            let pct = self.table.and_then(|t| t.constants).map_or(0.6, |c| c.radical_degree_bottom_raise_percent() as f32 / 100.0);
            let raise = pct * (surd.h + surd.d) - surd.d;
            let iw = ib.w;
            out.add(ib, before, raise);
            x = (before + iw + after).max(0.0);
        }
        let sw = surd.w;
        out.add(surd, x, 0.0);
        x += sw;
        let (bw, bh) = (b.w, b.h);
        out.add(b, x, 0.0);
        out.rule(x, bh + gap, bw, t, self.color);
        out.h = out.h.max(bh + gap + t + extra);
        out.w = x + bw;
        out
    }

    fn accent(&mut self, ch: char, stretch: bool, body: &[Node], st: St) -> MathBox {
        let b = self.list(body, st.cramp());
        let a = if stretch { self.stretch(ch, b.w, false, st) } else { self.char_box(ch, Variant::Upright, st) };
        let base_h = self.k(st, |c| c.accent_base_height().value, 0.45);
        let y = (b.h - base_h).max(0.0);
        let attach = b.top_accent.unwrap_or((b.w + b.italic) / 2.0);
        let a_attach = a.top_accent.unwrap_or(a.w / 2.0);
        let (bw, italic) = (b.w, b.italic);
        let mut out = MathBox::default();
        out.add(b, 0.0, 0.0);
        out.add(a, attach - a_attach, y);
        out.w = bw;
        out.italic = italic;
        out
    }

    fn bar(&mut self, over: bool, body: &[Node], st: St) -> MathBox {
        let b = if over { self.list(body, st.cramp()) } else { self.list(body, st) };
        let (bw, bh, bd) = (b.w, b.h, b.d);
        let mut out = MathBox::default();
        out.add(b, 0.0, 0.0);
        if over {
            let gap = self.k(st, |c| c.overbar_vertical_gap().value, 0.15);
            let t = self.k(st, |c| c.overbar_rule_thickness().value, 0.06);
            let extra = self.k(st, |c| c.overbar_extra_ascender().value, 0.06);
            out.rule(0.0, bh + gap, bw, t, self.color);
            out.h = out.h.max(bh + gap + t + extra);
        } else {
            let gap = self.k(st, |c| c.underbar_vertical_gap().value, 0.15);
            let t = self.k(st, |c| c.underbar_rule_thickness().value, 0.06);
            let extra = self.k(st, |c| c.underbar_extra_descender().value, 0.06);
            out.rule(0.0, -(bd + gap + t), bw, t, self.color);
            out.d = out.d.max(bd + gap + t + extra);
        }
        out.w = bw;
        out
    }

    fn brace(&mut self, over: bool, body: &[Node], st: St) -> MathBox {
        let b = self.list(body, st);
        let br = self.stretch(if over { '⏞' } else { '⏟' }, b.w, false, st);
        let (bw, bh, bd, brw) = (b.w, b.h, b.d, br.w);
        let w = bw.max(brw);
        let mut out = MathBox::default();
        out.add(b, (w - bw) / 2.0, 0.0);
        if over {
            let gap = self.k(st, |c| c.stretch_stack_gap_below_min().value, 0.1);
            let y = bh + gap + br.d;
            out.add(br, (w - brw) / 2.0, y);
        } else {
            let gap = self.k(st, |c| c.stretch_stack_gap_above_min().value, 0.1);
            let y = -(bd + gap) - br.h;
            out.add(br, (w - brw) / 2.0, y);
        }
        out.w = w;
        out
    }

    fn xarrow(&mut self, ch: char, over: &[Node], under: Option<&[Node]>, st: St) -> MathBox {
        let o = self.list(over, st.sup());
        let u = under.map(|v| self.list(v, st.sub()));
        let em = self.size(st);
        let target = o.w.max(u.as_ref().map_or(0.0, |b| b.w)) + 0.6 * em;
        let arrow = self.stretch(ch, target.max(1.0 * em), false, st);
        let mut b = self.limits(arrow, Some(o), u, st);
        let pad = 0.1 * em;
        let mut out = MathBox::default();
        let w = b.w;
        b.italic = 0.0;
        out.add(b, pad, 0.0);
        out.w = w + 2.0 * pad;
        out
    }

    fn array(&mut self, kind: ArrayKind, aligns: &[char], rows: &[Vec<Vec<Node>>], delims: (Option<char>, Option<char>), st: St) -> MathBox {
        let cell_st = match kind {
            ArrayKind::Aligned | ArrayKind::Gathered => St { level: if st.display() { Level::Display } else { Level::Text }, cramped: false },
            _ => St { level: st.level.max(Level::Text), cramped: false },
        };
        let em = self.size(cell_st);
        let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let mut cells: Vec<Vec<MathBox>> = Vec::new();
        for row in rows {
            let mut out = Vec::new();
            for (j, cell) in row.iter().enumerate() {
                let b = if kind == ArrayKind::Aligned && j % 2 == 1 {
                    // `&=`: the relation still has something on its left.
                    let mut v = vec![Node::Group(vec![])];
                    v.extend(cell.iter().cloned());
                    self.list(&v, cell_st)
                } else {
                    self.list(cell, cell_st)
                };
                out.push(b);
            }
            cells.push(out);
        }
        let mut widths = vec![0.0f32; ncols];
        for row in &cells {
            for (j, b) in row.iter().enumerate() {
                widths[j] = widths[j].max(b.w + b.italic);
            }
        }
        let align = |j: usize| match kind {
            ArrayKind::Matrix => aligns.get(j).copied().unwrap_or('c'),
            ArrayKind::Cases => 'l',
            ArrayKind::Aligned => {
                if j % 2 == 0 {
                    'r'
                } else {
                    'l'
                }
            }
            ArrayKind::Gathered => 'c',
        };
        let gap_after = |j: usize| match kind {
            ArrayKind::Aligned => {
                if j % 2 == 1 {
                    2.0 * em
                } else {
                    0.0
                }
            }
            _ => 1.0 * em,
        };
        let mut xs = Vec::new();
        let mut x = 0.0;
        for j in 0..ncols {
            xs.push(x);
            x += widths[j] + if j + 1 < ncols { gap_after(j) } else { 0.0 };
        }
        let total_w = x;
        let (strut_h, strut_d, row_gap) = match kind {
            ArrayKind::Aligned | ArrayKind::Gathered => (0.75 * em, 0.3 * em, 0.4 * em),
            _ => (0.75 * em, 0.3 * em, 0.2 * em),
        };
        let metrics: Vec<(f32, f32)> = cells.iter().map(|r| (r.iter().map(|b| b.h).fold(strut_h, f32::max), r.iter().map(|b| b.d).fold(strut_d, f32::max))).collect();
        let total_h: f32 = metrics.iter().map(|(h, d)| h + d).sum::<f32>() + row_gap * (metrics.len().saturating_sub(1)) as f32;
        let mut top = self.axis(st) + total_h / 2.0;
        let mut out = MathBox::default();
        for (row, (h, d)) in cells.into_iter().zip(metrics) {
            let base = top - h;
            for (j, b) in row.into_iter().enumerate() {
                let bw = b.w + b.italic;
                let cx = match align(j) {
                    'l' => xs[j],
                    'r' => xs[j] + widths[j] - bw,
                    _ => xs[j] + (widths[j] - bw) / 2.0,
                };
                out.add(b, cx, base);
            }
            top = base - d - row_gap;
        }
        out.h = out.h.max(self.axis(st) + total_h / 2.0);
        out.d = out.d.max(total_h / 2.0 - self.axis(st));
        out.w = total_w;
        if delims.0.is_some() || delims.1.is_some() {
            let pad = 0.1 * em;
            let mut padded = MathBox::default();
            padded.add(out, pad, 0.0);
            padded.w = total_w + 2.0 * pad;
            let l = delims.0;
            let r = delims.1;
            let target = self.target_for(padded.h, padded.d, st);
            let lb = match l {
                Some(c) => self.delim(Some(c), target, st),
                None => MathBox::default(),
            };
            let rb = match r {
                Some(c) => self.delim(Some(c), target, st),
                None => MathBox::default(),
            };
            let mut res = MathBox::default();
            let mut x = 0.0;
            for b in [lb, padded, rb] {
                let w = b.w;
                res.add(b, x, 0.0);
                x += w;
            }
            res.w = x;
            return res;
        }
        out
    }
}

