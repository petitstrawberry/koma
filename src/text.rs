//! Fonts, shaping and line breaking. Done once, here, for every output.

use crate::base::{Color, Rect};
use crate::lir::{GlyphRun, PGlyph, Prim};
use rustybuzz::{Face, UnicodeBuffer};
use unicode_linebreak::{linebreaks, BreakOpportunity};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontId {
    Sans = 0,
    SansBold = 1,
    Mono = 2,
    MonoBold = 3,
}

pub struct FontEntry {
    pub name: String,
    pub data: &'static [u8],
    pub index: u32,
    pub face: Face<'static>,
    pub upem: f32,
    pub ascent: f32,
    pub descent: f32,
}

pub struct Fonts {
    pub list: Vec<FontEntry>,
}

const SANS_REGULAR: &str = "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc";
const SANS_BOLD: &str = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc";

impl Fonts {
    /// Fonts are pinned by file, never looked up by family through the system,
    /// so a build is reproducible. The paths can be overridden for a deck.
    pub fn load(regular: Option<&str>, bold: Option<&str>) -> Result<Fonts, String> {
        let reg = leak(regular.unwrap_or(SANS_REGULAR))?;
        let bold = leak(bold.unwrap_or(SANS_BOLD))?;
        let mut list = Vec::new();
        for (data, family) in [(reg, "Noto Sans CJK JP"), (bold, "Noto Sans CJK JP"), (reg, "Noto Sans Mono CJK JP"), (bold, "Noto Sans Mono CJK JP")] {
            let index = find_face(data, family).unwrap_or(0);
            let face = Face::from_slice(data, index).ok_or("cannot parse font")?;
            let upem = face.units_per_em() as f32;
            list.push(FontEntry {
                name: family.to_string(),
                data,
                index,
                upem,
                ascent: face.ascender() as f32 / upem,
                descent: -(face.descender() as f32) / upem,
                face,
            });
        }
        Ok(Fonts { list })
    }

    pub fn get(&self, id: FontId) -> &FontEntry {
        &self.list[id as usize]
    }

    /// A font database for SVG images holding only the deck fonts. Every
    /// generic family maps to the deck's sans, and a family the database does
    /// not have falls back to it, so an SVG draws the same on every machine.
    pub fn svg_fontdb(&self) -> std::sync::Arc<usvg::fontdb::Database> {
        let mut db = usvg::fontdb::Database::new();
        let mut seen: Vec<*const u8> = Vec::new();
        for f in &self.list {
            if seen.contains(&f.data.as_ptr()) {
                continue;
            }
            seen.push(f.data.as_ptr());
            db.load_font_source(usvg::fontdb::Source::Binary(std::sync::Arc::new(f.data)));
        }
        let sans = self.get(FontId::Sans).name.clone();
        let mono = self.get(FontId::Mono).name.clone();
        db.set_sans_serif_family(sans.clone());
        db.set_serif_family(sans.clone());
        db.set_cursive_family(sans.clone());
        db.set_fantasy_family(sans);
        db.set_monospace_family(mono);
        std::sync::Arc::new(db)
    }
}

fn leak(path: &str) -> Result<&'static [u8], String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read font {path}: {e}"))?;
    Ok(Box::leak(bytes.into_boxed_slice()))
}

fn find_face(data: &[u8], family: &str) -> Option<u32> {
    let n = rustybuzz::ttf_parser::fonts_in_collection(data).unwrap_or(1);
    for i in 0..n {
        let Ok(f) = rustybuzz::ttf_parser::Face::parse(data, i) else { continue };
        let found = f.names().into_iter().any(|nm| {
            nm.name_id == rustybuzz::ttf_parser::name_id::FAMILY && nm.to_string().map_or(false, |s| s == family)
        });
        if found {
            return Some(i);
        }
    }
    None
}

// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub font: FontId,
    pub size: f32,
    pub color: Color,
    /// Background behind the run (inline code, highlights).
    pub bg: Option<Color>,
    pub underline: bool,
}

#[derive(Clone, Debug)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct Para {
    pub runs: Vec<Run>,
    pub align: TextAlign,
    pub line_height: f32,
    pub wrap: bool,
    /// Headings: break at phrase boundaries when that costs no extra line,
    /// then make the lines about equally long.
    pub balance: bool,
}

pub struct ParaLayout {
    pub width: f32,
    pub height: f32,
    pub natural_width: f32,
    pub lines: Vec<LineLayout>,
    /// Width by which an unbreakable piece exceeds the box (0 if none).
    pub overflow: f32,
    pub missing: Vec<char>,
}

pub struct LineLayout {
    /// Blank half of an opening bracket that starts the line; drawn to the left of the box edge.
    pub lead: f32,
    pub top: f32,
    pub baseline: f32,
    pub height: f32,
    pub width: f32,
    pub glyphs: Vec<usize>,
}

struct G {
    id: u16,
    adv: f32,
    dx: f32,
    dy: f32,
    cluster: usize,
    cluster_end: usize,
    run: usize,
    space: bool,
    punct: Option<Punct>,
    /// Blank space inside the glyph's own box before its ink (a full-width
    /// opening bracket) and after it (a full-width closing bracket, 、。).
    lead: f32,
    trail: f32,
}

/// Japanese punctuation whose full-width glyph is half ink, half blank.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Punct {
    Open,
    Close,
    Stop,
}

fn punct_class(c: char) -> Option<Punct> {
    match c {
        '「' | '『' | '（' | '〔' | '［' | '｛' | '〈' | '《' | '【' | '〘' | '〖' | '‘' | '“' => Some(Punct::Open),
        '」' | '』' | '）' | '〕' | '］' | '｝' | '〉' | '》' | '】' | '〙' | '〗' | '’' | '”' => Some(Punct::Close),
        '、' | '。' | '，' | '．' => Some(Punct::Stop),
        _ => None,
    }
}

struct Shaped {
    glyphs: Vec<G>,
    text: String,
    missing: Vec<char>,
}

fn shape(fonts: &Fonts, para: &Para) -> Shaped {
    let mut text = String::new();
    let mut glyphs = Vec::new();
    let mut missing = Vec::new();
    for (ri, run) in para.runs.iter().enumerate() {
        if run.text.is_empty() {
            continue;
        }
        let base = text.len();
        text.push_str(&run.text);
        let f = fonts.get(run.style.font);
        let mut buf = UnicodeBuffer::new();
        buf.push_str(&run.text);
        buf.guess_segment_properties();
        let out = rustybuzz::shape(&f.face, &[], buf);
        let scale = run.style.size / f.upem;
        let infos = out.glyph_infos();
        let pos = out.glyph_positions();
        for k in 0..infos.len() {
            let c = infos[k].cluster as usize;
            let end = infos[k + 1..].iter().map(|i| i.cluster as usize).find(|&x| x != c).unwrap_or(run.text.len());
            let ch = run.text[c..].chars().next().unwrap_or(' ');
            if infos[k].glyph_id == 0 && !ch.is_whitespace() && !missing.contains(&ch) {
                missing.push(ch);
            }
            let adv = pos[k].x_advance as f32 * scale;
            // Only full-width forms have the blank half; proportional quotes do not.
            let punct = punct_class(ch).filter(|_| adv >= run.style.size * 0.9);
            let half = adv / 2.0;
            glyphs.push(G {
                id: infos[k].glyph_id as u16,
                adv,
                dx: pos[k].x_offset as f32 * scale,
                dy: pos[k].y_offset as f32 * scale,
                cluster: base + c,
                cluster_end: base + end,
                run: ri,
                space: ch.is_whitespace(),
                punct,
                lead: if punct == Some(Punct::Open) { half } else { 0.0 },
                trail: if matches!(punct, Some(Punct::Close | Punct::Stop)) { half } else { 0.0 },
            });
        }
    }
    // Consecutive punctuation shares one blank half instead of two
    // (「。（」, 「」「」, 「（「」): the earlier glyph gives up its blank side.
    for k in 0..glyphs.len().saturating_sub(1) {
        let (a, b) = (glyphs[k].punct, glyphs[k + 1].punct);
        let squeeze = match (a, b) {
            (Some(Punct::Close | Punct::Stop), Some(_)) => true,
            (Some(Punct::Open), Some(Punct::Open)) => true,
            _ => false,
        };
        if squeeze {
            let g = &mut glyphs[k];
            g.adv -= g.adv / 2.0;
            g.trail = 0.0;
        }
    }
    Shaped { glyphs, text, missing }
}

type Lines = Vec<(Vec<usize>, f32)>;

/// Blank at the end of a line: trailing spaces, and the blank half of a
/// closing bracket or 、。 that ends it.
fn tail_blank(g: &[G], idx: &[usize]) -> f32 {
    let spaces: f32 = idx.iter().rev().take_while(|&&i| g[i].space).map(|&i| g[i].adv).sum();
    let last = idx.iter().rev().find(|&&i| !g[i].space);
    spaces + last.map_or(0.0, |&i| g[i].trail)
}

fn head_blank(g: &[G], idx: &[usize]) -> f32 {
    idx.first().map_or(0.0, |&i| g[i].lead)
}

fn line_width(g: &[G], idx: &[usize], raw: f32) -> f32 {
    raw - tail_blank(g, idx) - head_blank(g, idx)
}

/// Greedy line breaking over the given break opportunities.
fn break_lines(g: &[G], text_len: usize, breaks: &[(usize, bool)], max_w: f32, wrap: bool) -> (Lines, f32) {
    let mut lines: Lines = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut cur_w = 0.0;
    let mut gi = 0;
    let mut overflow: f32 = 0.0;
    for &(bpos, mandatory) in breaks {
        let mut seg = Vec::new();
        while gi < g.len() && g[gi].cluster < bpos {
            seg.push(gi);
            gi += 1;
        }
        let seg_w: f32 = seg.iter().map(|&i| g[i].adv).sum();
        if !cur.is_empty() {
            let mut joined = cur.clone();
            joined.extend(&seg);
            if line_width(g, &joined, cur_w + seg_w) > max_w + 0.01 {
                let w = line_width(g, &cur, cur_w);
                lines.push((std::mem::take(&mut cur), w));
                cur_w = 0.0;
            }
        }
        if wrap && cur.is_empty() && line_width(g, &seg, seg_w) > max_w + 0.01 {
            // A single piece wider than the box: break it by cluster and report.
            overflow = overflow.max(line_width(g, &seg, seg_w) - max_w);
            for i in seg {
                if !cur.is_empty() && cur_w + g[i].adv - head_blank(g, &cur) > max_w + 0.01 {
                    let w = line_width(g, &cur, cur_w);
                    lines.push((std::mem::take(&mut cur), w));
                    cur_w = 0.0;
                }
                cur.push(i);
                cur_w += g[i].adv;
            }
        } else {
            cur.extend(seg);
            cur_w += seg_w;
        }
        if mandatory && bpos < text_len {
            let w = line_width(g, &cur, cur_w);
            lines.push((std::mem::take(&mut cur), w));
            cur_w = 0.0;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        let w = line_width(g, &cur, cur_w);
        lines.push((cur, w));
    }
    (lines, overflow)
}

/// A last line of one or two characters (punctuation aside) reads as a
/// mistake on a slide.
fn is_orphan(g: &[G], idx: &[usize]) -> bool {
    idx.iter().filter(|&&i| !g[i].space && !matches!(g[i].punct, Some(Punct::Close | Punct::Stop))).count() <= 2
}

pub fn layout_para(fonts: &Fonts, para: &Para, max_w: f32) -> ParaLayout {
    let sh = shape(fonts, para);
    let g = &sh.glyphs;

    let mut breaks: Vec<(usize, bool)> = if para.wrap {
        linebreaks(&sh.text).map(|(i, o)| (i, o == BreakOpportunity::Mandatory)).collect()
    } else {
        vec![(sh.text.len(), true)]
    };
    if breaks.last().map_or(true, |b| b.0 != sh.text.len()) {
        breaks.push((sh.text.len(), true));
    }

    let (mut lines, overflow) = break_lines(g, sh.text.len(), &breaks, max_w, para.wrap);
    let n = lines.len();
    if para.wrap && n > 1 && overflow == 0.0 {
        if para.balance {
            // Phrase boundaries: after spaces and after closing punctuation.
            let phrase: Vec<(usize, bool)> = breaks
                .iter()
                .copied()
                .filter(|&(b, m)| {
                    m || b == sh.text.len() || {
                        let prev = sh.text[..b].chars().next_back().unwrap_or(' ');
                        prev.is_whitespace() || matches!(punct_class(prev), Some(Punct::Close | Punct::Stop)) || "!?！？".contains(prev)
                    }
                })
                .collect();
            let fits = |w: f32, set: &[(usize, bool)]| {
                let (l, o) = break_lines(g, sh.text.len(), set, w, true);
                (l.len() == n && o == 0.0).then_some(l)
            };
            let set = if fits(max_w, &phrase).is_some() { phrase } else { breaks.clone() };
            // Narrowest width that still needs no more lines.
            let (mut lo, mut hi) = (0.0, max_w);
            for _ in 0..18 {
                let mid = (lo + hi) / 2.0;
                if fits(mid, &set).is_some() { hi = mid } else { lo = mid }
            }
            lines = fits(hi, &set).unwrap_or(lines);
        } else if is_orphan(g, &lines[n - 1].0) {
            // Narrow the measure a little so the line before gives up a few characters.
            for k in 1..=8 {
                let (l, o) = break_lines(g, sh.text.len(), &breaks, max_w * (1.0 - 0.03 * k as f32), true);
                if l.len() == n && o == 0.0 && !is_orphan(g, &l[n - 1].0) {
                    lines = l;
                    break;
                }
            }
        }
    }
    let mut overflow = overflow;

    // Vertical metrics: each line is as tall as its largest run.
    let mut out = Vec::new();
    let mut y = 0.0;
    let mut natural: f32 = 0.0;
    let base_size = para.runs.iter().map(|r| r.style.size).fold(0.0, f32::max).max(1.0);
    for (idx, w) in lines {
        let size = idx.iter().map(|&i| para.runs[g[i].run].style.size).fold(0.0, f32::max);
        let size = if size == 0.0 { base_size } else { size };
        let f = fonts.get(FontId::Sans);
        let h = size * para.line_height;
        let content = (f.ascent + f.descent) * size;
        let baseline = y + (h - content) / 2.0 + f.ascent * size;
        natural = natural.max(w);
        if !para.wrap {
            overflow = overflow.max(w - max_w);
        }
        let lead = head_blank(g, &idx);
        out.push(LineLayout { top: y, baseline, height: h, width: w, lead, glyphs: idx });
        y += h;
    }
    ParaLayout { width: natural.min(max_w), height: y, natural_width: natural, lines: out, overflow: overflow.max(0.0), missing: sh.missing }
}

/// (min-content, max-content) widths: the widest piece that cannot be broken,
/// and the width of the text set on lines broken only where it must be.
pub fn intrinsic(fonts: &Fonts, para: &Para) -> (f32, f32) {
    let max = layout_para(fonts, para, f32::INFINITY).natural_width;
    if !para.wrap {
        return (max, max);
    }
    let sh = shape(fonts, para);
    let g = &sh.glyphs;
    let mut min: f32 = 0.0;
    let mut gi = 0;
    for (bpos, _) in linebreaks(&sh.text) {
        let mut w = 0.0;
        let mut trail = 0.0;
        while gi < g.len() && g[gi].cluster < bpos {
            w += g[gi].adv;
            trail = if g[gi].space { trail + g[gi].adv } else { 0.0 };
            gi += 1;
        }
        min = min.max(w - trail);
    }
    (min.min(max), max)
}

/// Measure only.
pub fn measure(fonts: &Fonts, para: &Para, max_w: f32) -> (f32, f32) {
    let l = layout_para(fonts, para, max_w);
    (l.width, l.height)
}

/// Lay out and emit drawing primitives inside `r`.
pub fn paint(fonts: &Fonts, para: &Para, r: Rect) -> (Vec<Prim>, ParaLayout) {
    let lay = layout_para(fonts, para, r.w);
    let sh = shape(fonts, para);
    let g = &sh.glyphs;
    let mut deco = Vec::new();
    let mut runs = Vec::new();
    for line in &lay.lines {
        let dx = match para.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => (r.w - line.width) / 2.0,
            TextAlign::Right => r.w - line.width,
        };
        let mut pen = r.x + dx - line.lead;
        let mut k = 0;
        while k < line.glyphs.len() {
            let ri = g[line.glyphs[k]].run;
            let style = &para.runs[ri].style;
            let start_pen = pen;
            let mut pg = Vec::new();
            let c0 = g[line.glyphs[k]].cluster;
            let mut c1 = c0;
            let mut j = k;
            while j < line.glyphs.len() && g[line.glyphs[j]].run == ri {
                let gl = &g[line.glyphs[j]];
                c1 = c1.max(gl.cluster_end);
                pg.push((gl, pen - start_pen));
                pen += gl.adv;
                j += 1;
            }
            // trailing spaces of a line draw nothing but still exist as text
            let ink_w: f32 = pen - start_pen - pg.iter().rev().take_while(|(x, _)| x.space).map(|(x, _)| x.adv).sum::<f32>();
            let f = fonts.get(style.font);
            if let Some(bg) = style.bg {
                let pad = style.size * 0.18;
                deco.push(Prim::Rect {
                    r: Rect::new(start_pen - pad, r.y + line.baseline - f.ascent * style.size * 0.92, ink_w + pad * 2.0, (f.ascent * 0.92 + f.descent * 1.1) * style.size),
                    fill: Some(bg),
                    stroke: None,
                    radius: style.size * 0.2,
                });
            }
            if style.underline {
                deco.push(Prim::Line {
                    a: (start_pen, r.y + line.baseline + style.size * 0.12),
                    b: (start_pen + ink_w, r.y + line.baseline + style.size * 0.12),
                    color: style.color,
                    width: (style.size * 0.06).max(1.0),
                });
            }
            let text = sh.text[c0..c1].to_string();
            runs.push(Prim::Glyphs(GlyphRun {
                font: style.font as usize,
                size: style.size,
                color: style.color,
                x: start_pen,
                y: r.y + line.baseline,
                glyphs: pg
                    .iter()
                    .map(|(gl, p)| PGlyph {
                        id: gl.id,
                        pen: *p,
                        adv: gl.adv,
                        dx: gl.dx,
                        dy: gl.dy,
                        range: (gl.cluster - c0)..(gl.cluster_end - c0),
                    })
                    .collect(),
                text,
            }));
            k = j;
        }
    }
    deco.extend(runs);
    (deco, lay)
}
