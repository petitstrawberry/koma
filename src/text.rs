//! Fonts, shaping and line breaking. Done once, here, for every output.

use crate::base::{Color, Rect};
use crate::lir::{GlyphRun, LLine, LPara, PGlyph, Piece, Prim};
use crate::source::Diags;
use rustybuzz::{Face, UnicodeBuffer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use unicode_linebreak::{linebreaks, BreakOpportunity};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontId {
    Sans = 0,
    SansBold = 1,
    Mono = 2,
    MonoBold = 3,
    /// A font with an OpenType MATH table.
    Math = 4,
    /// Mincho, for text inside formulas (`\text{...}`), which sits with the serif math.
    Serif = 5,
    SerifBold = 6,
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
    pub resolved: Vec<Resolved>,
}

/// Tried in order when the deck names no family. Covers the usual Japanese
/// gothic faces on Linux, macOS and Windows.
const DEFAULT_SANS: &[&str] = &[
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "Source Han Sans JP",
    "Source Han Sans",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Yu Gothic",
    "Meiryo",
    "IPAexGothic",
    "IPAGothic",
];
/// Monospaced faces that also have Japanese glyphs (code comments are often Japanese).
/// Then Latin-only ones; their missing Japanese glyphs come from the text font.
/// Mincho faces, for text inside formulas.
const DEFAULT_SERIF: &[&str] = &["Noto Serif CJK JP", "Noto Serif JP", "Source Han Serif JP", "Source Han Serif", "Hiragino Mincho ProN", "Hiragino Mincho Pro", "Yu Mincho", "IPAexMincho", "IPAMincho"];
/// Fonts with an OpenType MATH table; Computer Modern first, so formulas look as in LaTeX.
const DEFAULT_MATH: &[&str] = &["NewComputerModern Math", "Latin Modern Math", "STIX Two Math", "Libertinus Math", "Cambria Math", "Noto Sans Math"];
/// None is wider than the built-in Noto Sans Mono (0.6 em), so code that fits
/// on a machine with only the built-in fonts (such as CI) fits everywhere.
/// That leaves out Source Han Code JP, whose Latin is 2/3 em.
const DEFAULT_MONO: &[&str] = &["Noto Sans Mono CJK JP", "HackGen", "PlemolJP", "UDEV Gothic", "Osaka-Mono", "MS Gothic", "Noto Sans Mono"];

/// What the deck asks for. Families are tried in order; a file given
/// explicitly wins over any family.
#[derive(Default)]
pub struct FontRequest {
    pub sans: Vec<String>,
    pub mono: Vec<String>,
    pub math: Vec<String>,
    pub serif: Vec<String>,
    pub regular_file: Option<PathBuf>,
    pub bold_file: Option<PathBuf>,
    /// Searched before the system fonts, in this order.
    pub dirs: Vec<PathBuf>,
}

/// Where one of the four deck fonts came from; reported so a build can be
/// reproduced elsewhere.
pub struct Resolved {
    pub role: &'static str,
    pub family: String,
    pub file: String,
    pub index: u32,
}

impl Fonts {
    /// Fonts are found by family name (deck `fonts/` directory, then
    /// `MEKURU_FONT_PATH`, then the system), and the file each one came from is
    /// reported, so a build is reproducible without paths in the deck.
    pub fn load(req: &FontRequest, diags: &mut Diags) -> Result<Fonts, String> {
        use usvg::fontdb::{Database, Family, Query, Source, Stretch, Style, Weight};
        let mut db = Database::new();
        for d in &req.dirs {
            db.load_fonts_dir(d);
        }
        db.load_system_fonts();
        // Built-in fonts last, so anything installed takes precedence.
        let mut builtin: HashMap<usvg::fontdb::ID, (&'static str, &'static [u8])> = HashMap::new();
        for &(name, data) in crate::embedded::FONTS {
            for id in db.load_font_source(Source::Binary(std::sync::Arc::new(data))) {
                builtin.insert(id, (name, data));
            }
        }

        let mut cache: HashMap<String, &'static [u8]> = HashMap::new();
        let mut read = |path: &Path| -> Result<&'static [u8], String> {
            let key = path.display().to_string();
            if let Some(d) = cache.get(&key) {
                return Ok(*d);
            }
            let bytes = std::fs::read(path).map_err(|e| format!("cannot read font {key}: {e}"))?;
            let d: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            cache.insert(key, d);
            Ok(d)
        };
        let source_path = |id| match db.face(id).map(|f| &f.source) {
            Some(Source::File(p)) | Some(Source::SharedFile(p, _)) => Some(p.clone()),
            _ => None,
        };
        let query = |families: &[String], weight: u16| -> Option<usvg::fontdb::ID> {
            families.iter().find_map(|fam| {
                db.query(&Query { families: &[Family::Name(fam)], weight: Weight(weight), stretch: Stretch::Normal, style: Style::Normal })
            })
        };
        let face_of = |id| db.face(id).map(|f| (f.families.first().map(|x| x.0.clone()).unwrap_or_default(), f.index, f.weight.0));
        let bold_of = |family: &String| query(std::slice::from_ref(family), 700).filter(|&id| face_of(id).map_or(false, |f| f.2 >= 600));
        // The first family with both a regular and a bold face, so an
        // installed family without bold does not hide a later one with it;
        // failing that, the first with a regular face.
        let pair = |families: &[String]| -> Option<usvg::fontdb::ID> {
            families.iter().filter_map(|fam| query(std::slice::from_ref(fam), 400)).find(|&id| face_of(id).map_or(false, |f| bold_of(&f.0).is_some())).or_else(|| query(families, 400))
        };

        let owned = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let sans_list = if req.sans.is_empty() { owned(DEFAULT_SANS) } else { req.sans.clone() };
        let mono_list = if req.mono.is_empty() { owned(DEFAULT_MONO) } else { req.mono.clone() };

        // (role, data, face index, family, file)
        let mut picked: Vec<(&'static str, &'static [u8], u32, String, String)> = Vec::new();
        let from_db = |role: &'static str, id: usvg::fontdb::ID, read: &mut dyn FnMut(&Path) -> Result<&'static [u8], String>| -> Result<(&'static str, &'static [u8], u32, String, String), String> {
            let (family, index, _) = face_of(id).unwrap();
            if let Some(&(name, data)) = builtin.get(&id) {
                return Ok((role, data, index, family, format!("<built-in>/{name}")));
            }
            let path = source_path(id).ok_or("font has no file")?;
            Ok((role, read(&path)?, index, family, path.display().to_string()))
        };
        let from_file = |role: &'static str, path: &Path, read: &mut dyn FnMut(&Path) -> Result<&'static [u8], String>| -> Result<(&'static str, &'static [u8], u32, String, String), String> {
            let data = read(path)?;
            let (index, family) = sans_list.iter().find_map(|f| find_face(data, f).map(|i| (i, f.clone()))).unwrap_or((0, family_name(data, 0)));
            Ok((role, data, index, family, path.display().to_string()))
        };

        let regular = match &req.regular_file {
            Some(p) => from_file("regular", p, &mut read)?,
            None => {
                let id = pair(&sans_list).ok_or_else(|| {
                    format!(
                        "none of these fonts is installed: {}\n  searched `fonts/` next to the deck, `[paths] fonts` in mekuru.toml, MEKURU_FONT_PATH and the system fonts\n  hint: install Noto Sans CJK (e.g. `fonts-noto-cjk`), put font files in `fonts/` next to the deck, or name an installed family with `font: ...` in the deck settings",
                        sans_list.join(", ")
                    )
                })?;
                from_db("regular", id, &mut read)?
            }
        };
        let bold = match &req.bold_file {
            Some(p) => from_file("bold", p, &mut read)?,
            None => match bold_of(&regular.3) {
                Some(id) => from_db("bold", id, &mut read)?,
                None => {
                    diags.warn(None, format!("font `{}` has no bold face; bold text uses the regular one", regular.3));
                    ("bold", regular.1, regular.2, regular.3.clone(), regular.4.clone())
                }
            },
        };
        picked.push(regular);
        picked.push(bold);
        match pair(&mono_list) {
            Some(id) => {
                let m = from_db("mono", id, &mut read)?;
                let mb = match bold_of(&m.3) {
                    Some(id) => from_db("mono bold", id, &mut read)?,
                    None => ("mono bold", m.1, m.2, m.3.clone(), m.4.clone()),
                };
                picked.push(m);
                picked.push(mb);
            }
            None => {
                diags
                    .warn(None, format!("no monospaced font found ({}); code uses `{}`", mono_list.join(", "), picked[0].3))
                    .hint("install one, or name it with `font-mono: ...`");
                let (r, b) = (&picked[0], &picked[1]);
                let (m, mb) = (("mono", r.1, r.2, r.3.clone(), r.4.clone()), ("mono bold", b.1, b.2, b.3.clone(), b.4.clone()));
                picked.push(m);
                picked.push(mb);
            }
        }

        let has_math = |data: &[u8], index: u32| rustybuzz::ttf_parser::Face::parse(data, index).map_or(false, |f| f.tables().math.is_some());
        let math_list = if req.math.is_empty() { owned(DEFAULT_MATH) } else { req.math.clone() };
        let mut math = None;
        for fam in &math_list {
            if let Some(id) = query(std::slice::from_ref(fam), 400) {
                let m = from_db("math", id, &mut read)?;
                if has_math(m.1, m.2) {
                    math = Some(m);
                    break;
                }
                if !req.math.is_empty() {
                    diags.warn(None, format!("`{fam}` has no OpenType MATH table, so it cannot set math"));
                }
            }
        }
        match math {
            Some(m) => picked.push(m),
            None => {
                diags.warn(None, format!("no math font found ({}); formulas are set with `{}` and will look rough", math_list.join(", "), picked[0].3)).hint("install one, or name it with `font-math: ...`");
                let r = &picked[0];
                let m = ("math", r.1, r.2, r.3.clone(), r.4.clone());
                picked.push(m);
            }
        }
        let serif_list = if req.serif.is_empty() { owned(DEFAULT_SERIF) } else { req.serif.clone() };
        match query(&serif_list, 400) {
            Some(id) => {
                let s = from_db("serif", id, &mut read)?;
                let sb = match query(std::slice::from_ref(&s.3), 700).filter(|&id| face_of(id).map_or(false, |f| f.2 >= 600)) {
                    Some(id) => from_db("serif bold", id, &mut read)?,
                    None => ("serif bold", s.1, s.2, s.3.clone(), s.4.clone()),
                };
                picked.push(s);
                picked.push(sb);
            }
            None => {
                diags.note(None, format!("no Mincho font found ({}); text in formulas uses `{}`", serif_list.join(", "), picked[0].3)).hint("install one, or name it with `font-serif: ...`");
                let (r, b) = (&picked[0], &picked[1]);
                let (s, sb) = (("serif", r.1, r.2, r.3.clone(), r.4.clone()), ("serif bold", b.1, b.2, b.3.clone(), b.4.clone()));
                picked.push(s);
                picked.push(sb);
            }
        }

        let mut list = Vec::new();
        let mut resolved = Vec::new();
        for (role, data, index, family, file) in picked {
            let face = Face::from_slice(data, index).ok_or_else(|| format!("cannot parse font {file}"))?;
            let upem = face.units_per_em() as f32;
            list.push(FontEntry {
                name: family.clone(),
                data,
                index,
                upem,
                ascent: face.ascender() as f32 / upem,
                descent: -(face.descender() as f32) / upem,
                face,
            });
            resolved.push(Resolved { role, family, file, index });
        }
        let summary: Vec<String> = resolved
            .iter()
            .filter_map(|r| {
                let label = match r.role {
                    "regular" => "text",
                    "mono" => "code",
                    "math" => "math",
                    "serif" => "math text",
                    _ => return None,
                };
                Some(format!("{label} = {} ({}#{})", r.family, r.file, r.index))
            })
            .collect();
        diags.note(None, format!("fonts: {}", summary.join("; ")));
        Ok(Fonts { list, resolved })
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

fn family_name(data: &[u8], index: u32) -> String {
    rustybuzz::ttf_parser::Face::parse(data, index)
        .ok()
        .and_then(|f| f.names().into_iter().find(|n| n.name_id == rustybuzz::ttf_parser::name_id::FAMILY).and_then(|n| n.to_string()))
        .unwrap_or_default()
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
    /// A line through the text, `~~...~~`.
    pub strike: bool,
    /// Baseline shift in px, up positive (citation markers sit below).
    pub rise: f32,
    /// Where the text leads, `[text](url)`: outputs that can follow a link make it one.
    pub link: Option<std::sync::Arc<str>>,
}

#[derive(Clone, Debug)]
pub struct Run {
    /// The text; for math, the LaTeX source.
    pub text: String,
    pub style: Style,
    pub math: Option<MathRun>,
}

impl Run {
    pub fn new(text: impl Into<String>, style: Style) -> Run {
        Run { text: text.into(), style, math: None }
    }
}

/// A run that is a formula: it is set as one unbreakable box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MathRun {
    pub display: bool,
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
    /// The stretch of the box this line may use: from `x`, `avail` wide.
    /// Narrower than the box only beside a floated figure.
    pub x: f32,
    pub avail: f32,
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
    /// The font actually used: the run's own, or a fallback for this glyph.
    font: FontId,
    space: bool,
    punct: Option<Punct>,
    /// Blank space inside the glyph's own box before its ink (a full-width
    /// opening bracket) and after it (a full-width closing bracket, 、。).
    lead: f32,
    trail: f32,
    /// Index into `Shaped::maths` when this "glyph" is a whole formula.
    math: Option<usize>,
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
    maths: Vec<std::sync::Arc<crate::math::MathBox>>,
}

/// Fonts to try, in order, for characters the given font has no glyph for.
/// Code falls back to the text face of the same weight; the text faces are last.
pub fn fallbacks(id: FontId) -> &'static [FontId] {
    match id {
        FontId::Sans => &[FontId::Sans],
        FontId::SansBold => &[FontId::SansBold, FontId::Sans],
        FontId::Mono => &[FontId::Mono, FontId::Sans],
        FontId::MonoBold => &[FontId::MonoBold, FontId::SansBold, FontId::Sans],
        FontId::Math => &[FontId::Math, FontId::Sans],
        FontId::Serif => &[FontId::Serif, FontId::Sans],
        FontId::SerifBold => &[FontId::SerifBold, FontId::Serif, FontId::SansBold, FontId::Sans],
    }
}

/// Split `text` into byte ranges each drawn with one font. Whitespace and
/// combining marks stay with the character before them.
fn font_segments(fonts: &Fonts, text: &str, primary: FontId) -> Vec<(usize, usize, FontId)> {
    let chain = fallbacks(primary);
    let mut out: Vec<(usize, usize, FontId)> = Vec::new();
    for (i, ch) in text.char_indices() {
        let end = i + ch.len_utf8();
        let sticky = ch.is_whitespace() || ch.is_control() || matches!(ch as u32, 0x0300..=0x036F | 0x3099..=0x309A | 0xFE00..=0xFE0F);
        let font = match out.last() {
            Some(&(_, _, f)) if sticky => f,
            _ => chain.iter().copied().find(|&f| fonts.get(f).face.glyph_index(ch).is_some()).unwrap_or(primary),
        };
        match out.last_mut() {
            Some(last) if last.2 == font => last.1 = end,
            _ => out.push((i, end, font)),
        }
    }
    out
}

fn shape(fonts: &Fonts, para: &Para) -> Shaped {
    let mut text = String::new();
    let mut glyphs = Vec::new();
    let mut missing = Vec::new();
    let mut maths = Vec::new();
    for (ri, run) in para.runs.iter().enumerate() {
        if run.text.is_empty() {
            continue;
        }
        if let Some(m) = run.math {
            let b = crate::math::layout(fonts, &run.text, run.style.size, m.display);
            // One unbreakable object; a formula that starts with a script
            // (`$^2$`, `$_{[1]}$`) also stays on the line of what it follows.
            let ph = if run.text.trim_start().starts_with(['^', '_', '\'']) { "\u{2060}\u{E000}" } else { "\u{E000}" };
            let base = text.len();
            text.push_str(ph);
            glyphs.push(G {
                id: 0,
                adv: b.w,
                dx: 0.0,
                dy: 0.0,
                cluster: base,
                cluster_end: text.len(),
                run: ri,
                font: FontId::Math,
                space: false,
                punct: None,
                lead: 0.0,
                trail: 0.0,
                math: Some(maths.len()),
            });
            maths.push(b);
            continue;
        }
        let run_base = text.len();
        text.push_str(&run.text);
        for (seg_start, seg_end, font) in font_segments(fonts, &run.text, run.style.font) {
        let seg = &run.text[seg_start..seg_end];
        let base = run_base + seg_start;
        let f = fonts.get(font);
        let mut buf = UnicodeBuffer::new();
        buf.push_str(seg);
        buf.guess_segment_properties();
        let out = rustybuzz::shape(&f.face, &[], buf);
        let scale = run.style.size / f.upem;
        let infos = out.glyph_infos();
        let pos = out.glyph_positions();
        for k in 0..infos.len() {
            let c = infos[k].cluster as usize;
            let end = infos[k + 1..].iter().map(|i| i.cluster as usize).find(|&x| x != c).unwrap_or(seg.len());
            let ch = seg[c..].chars().next().unwrap_or(' ');
            if infos[k].glyph_id == 0 && !ch.is_whitespace() && !missing.contains(&ch) {
                missing.push(ch);
            }
            // A line break is not a glyph: fonts have none for it, and their
            // "missing" box must not be drawn in its place.
            let control = ch.is_control();
            let adv = if control { 0.0 } else { pos[k].x_advance as f32 * scale };
            // Only full-width forms have the blank half; proportional quotes do not.
            let punct = punct_class(ch).filter(|_| adv >= run.style.size * 0.9);
            let half = adv / 2.0;
            glyphs.push(G {
                id: if control { f.face.glyph_index(' ').map_or(0, |g| g.0) } else { infos[k].glyph_id as u16 },
                adv,
                dx: pos[k].x_offset as f32 * scale,
                dy: pos[k].y_offset as f32 * scale,
                cluster: base + c,
                cluster_end: base + end,
                run: ri,
                font,
                space: ch.is_whitespace(),
                punct,
                lead: if punct == Some(Punct::Open) { half } else { 0.0 },
                trail: if matches!(punct, Some(Punct::Close | Punct::Stop)) { half } else { 0.0 },
                math: None,
            });
        }
        }
    }
    // Code keeps its columns: neither adjustment below applies between two
    // glyphs of code. Between code and the text around it, both still do.
    let code = |g: &G| matches!(para.runs[g.run].style.font, FontId::Mono | FontId::MonoBold);
    // Consecutive punctuation shares one blank half instead of two
    // (「。（」, 「」「」, 「（「」): the earlier glyph gives up its blank side.
    for k in 0..glyphs.len().saturating_sub(1) {
        if code(&glyphs[k]) && code(&glyphs[k + 1]) {
            continue;
        }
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
    // A quarter em between Japanese and Latin letters or digits (和欧間のアキ),
    // unless the source already has a space there. It hangs off the earlier
    // glyph as blank, so it vanishes when the line breaks between the two.
    for k in 0..glyphs.len().saturating_sub(1) {
        let (a, b) = (&glyphs[k], &glyphs[k + 1]);
        if a.cluster == b.cluster || (code(a) && code(b)) {
            continue;
        }
        let (ca, cb) = (script(&text, a), script(&text, b));
        if matches!((ca, cb), (Script::Japanese, Script::Latin) | (Script::Latin, Script::Japanese)) {
            let size = para.runs[a.run].style.size.min(para.runs[b.run].style.size);
            let g = &mut glyphs[k];
            g.adv += size * 0.25;
            g.trail += size * 0.25;
        }
    }
    Shaped { glyphs, text, missing, maths }
}

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Japanese,
    Latin,
    Other,
}

/// Kana and kanji, or Latin letters, digits and formulas; punctuation is neither.
fn script(text: &str, g: &G) -> Script {
    if g.math.is_some() {
        return Script::Latin;
    }
    let Some(c) = text[g.cluster..].chars().next() else { return Script::Other };
    match c as u32 {
        0x3041..=0x309F | 0x30A0..=0x30FA | 0x30FC..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x3005 => Script::Japanese,
        _ if c.is_ascii_alphanumeric() => Script::Latin,
        _ if c.is_alphabetic() && (c as u32) < 0x2E80 => Script::Latin,
        _ => Script::Other,
    }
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

/// A rectangle the text must keep out of, in the coordinates of its box: a floated figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Excl {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
}

impl Excl {
    pub fn shift(self, dx: f32, dy: f32) -> Excl {
        Excl { x0: self.x0 + dx, x1: self.x1 + dx, y0: self.y0 + dy, y1: self.y1 + dy }
    }
    /// Whether the band `top..top + h` runs beside it.
    pub fn beside(&self, top: f32, h: f32) -> bool {
        top < self.y1 - 0.01 && top + h > self.y0 + 0.01
    }
}

/// The part of a line `w` wide at `top` that is clear of every exclusion: (x, width).
/// The wider side wins when a figure stands in the middle.
pub fn clear_span(ex: &[Excl], w: f32, top: f32, h: f32) -> (f32, f32) {
    for e in ex {
        if e.beside(top, h) && e.x1 > 0.0 && e.x0 < w {
            let left = e.x0.max(0.0);
            let right = (w - e.x1).max(0.0);
            return if left >= right { (0.0, left) } else { (e.x1, right) };
        }
    }
    (0.0, w)
}

/// Greedy line breaking over the given break opportunities. `width(i)` is
/// the room on line `i`; it is below `full` only beside a floated figure,
/// and a piece too wide for that room moves down rather than being broken.
fn break_lines(g: &[G], text_len: usize, breaks: &[(usize, bool)], width: &dyn Fn(usize) -> f32, full: f32, wrap: bool) -> (Lines, f32) {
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
            if line_width(g, &joined, cur_w + seg_w) > width(lines.len()) + 0.01 {
                let w = line_width(g, &cur, cur_w);
                lines.push((std::mem::take(&mut cur), w));
                cur_w = 0.0;
            }
        }
        if wrap && cur.is_empty() {
            // Beside a figure, leave lines empty until the piece fits.
            let mut guard = 0;
            while line_width(g, &seg, seg_w) > width(lines.len()) + 0.01 && width(lines.len()) < full - 0.01 && guard < 200 {
                lines.push((Vec::new(), 0.0));
                guard += 1;
            }
        }
        let max_w = width(lines.len());
        if wrap && cur.is_empty() && line_width(g, &seg, seg_w) > max_w + 0.01 {
            // A single piece wider than the box: break it by cluster and report.
            overflow = overflow.max(line_width(g, &seg, seg_w) - max_w);
            for i in seg {
                if !cur.is_empty() && cur_w + g[i].adv - head_blank(g, &cur) > width(lines.len()) + 0.01 {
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
    layout_para_ex(fonts, para, max_w, &[])
}

/// Vertical metrics: each line is as tall as its largest run, and a tall
/// formula opens it up. Returns (top, baseline, height) per line.
fn line_metrics(fonts: &Fonts, para: &Para, sh: &Shaped, lines: &Lines) -> Vec<(f32, f32, f32)> {
    let g = &sh.glyphs;
    let base_size = para.runs.iter().map(|r| r.style.size).fold(0.0, f32::max).max(1.0);
    let mut y = 0.0;
    let mut out = Vec::new();
    for (idx, _) in lines {
        let size = idx.iter().map(|&i| para.runs[g[i].run].style.size).fold(0.0, f32::max);
        let size = if size == 0.0 { base_size } else { size };
        let f = fonts.get(FontId::Sans);
        let mut h = size * para.line_height;
        let content = (f.ascent + f.descent) * size;
        let mut above = (h - content) / 2.0 + f.ascent * size;
        // A tall formula opens the line up so it does not touch its neighbours.
        let (mh, md) = idx.iter().filter_map(|&i| g[i].math).fold((0.0f32, 0.0f32), |(a, b), k| (a.max(sh.maths[k].h), b.max(sh.maths[k].d)));
        if mh > 0.0 || md > 0.0 {
            let pad = size * 0.12;
            let below = (h - above).max(md + pad);
            above = above.max(mh + pad);
            h = above + below;
        }
        out.push((y, y + above, h));
        y += h;
    }
    out
}

/// Like `layout_para`, keeping lines clear of `ex`.
pub fn layout_para_ex(fonts: &Fonts, para: &Para, max_w: f32, ex: &[Excl]) -> ParaLayout {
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

    let ex: Vec<Excl> = if para.wrap { ex.to_vec() } else { Vec::new() };
    let (mut lines, overflow) = if ex.is_empty() {
        break_lines(g, sh.text.len(), &breaks, &|_| max_w, max_w, para.wrap)
    } else {
        // A line's room depends on where it stands, which depends on the
        // lines above it: guess a uniform height, then settle on the real ones.
        let base_size = para.runs.iter().map(|r| r.style.size).fold(0.0, f32::max).max(1.0);
        let h0 = base_size * para.line_height;
        let mut known: Vec<(f32, f32, f32)> = Vec::new();
        let mut result = None;
        for _ in 0..6 {
            // Lines laid out last time keep their place; later ones are guessed.
            let at = |i: usize| -> (f32, f32) {
                match known.get(i) {
                    Some(&(t, _, h)) => (t, h),
                    None => {
                        let end = known.last().map_or(0.0, |&(t, _, h)| t + h);
                        (end + (i - known.len()) as f32 * h0, h0)
                    }
                }
            };
            let width = |i: usize| {
                let (t, h) = at(i);
                clear_span(&ex, max_w, t, h).1
            };
            let (l, o) = break_lines(g, sh.text.len(), &breaks, &width, max_w, true);
            let m = line_metrics(fonts, para, &sh, &l);
            let stable = m.iter().enumerate().all(|(i, &(t, _, h))| {
                let (gt, gh) = at(i);
                clear_span(&ex, max_w, t, h) == clear_span(&ex, max_w, gt, gh)
            });
            result = Some((l, o));
            if stable {
                break;
            }
            known = m;
        }
        result.unwrap()
    };
    let n = lines.len();
    if para.wrap && n > 1 && overflow == 0.0 && ex.is_empty() {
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
                let (l, o) = break_lines(g, sh.text.len(), set, &|_| w, w, true);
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
                let w = max_w * (1.0 - 0.03 * k as f32);
                let (l, o) = break_lines(g, sh.text.len(), &breaks, &|_| w, w, true);
                if l.len() == n && o == 0.0 && !is_orphan(g, &l[n - 1].0) {
                    lines = l;
                    break;
                }
            }
        }
    }
    let mut overflow = overflow;

    let metrics = line_metrics(fonts, para, &sh, &lines);
    let mut out = Vec::new();
    let mut natural: f32 = 0.0;
    let mut right: f32 = 0.0;
    for ((idx, w), (top, baseline, h)) in lines.into_iter().zip(metrics) {
        let (x, avail) = clear_span(&ex, max_w, top, h);
        natural = natural.max(w);
        right = right.max(x + w.min(avail));
        if !para.wrap {
            overflow = overflow.max(w - max_w);
        }
        let lead = head_blank(g, &idx);
        out.push(LineLayout { top, baseline, height: h, width: w, lead, x, avail, glyphs: idx });
    }
    let height = out.last().map_or(0.0, |l| l.top + l.height);
    let width = if ex.is_empty() { natural.min(max_w) } else { right.min(max_w) };
    ParaLayout { width, height, natural_width: natural, lines: out, overflow: overflow.max(0.0), missing: sh.missing }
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

/// Measure, keeping clear of `ex`.
pub fn measure_ex(fonts: &Fonts, para: &Para, max_w: f32, ex: &[Excl]) -> (f32, f32) {
    let l = layout_para_ex(fonts, para, max_w, ex);
    (l.width, l.height)
}

/// Lay out and emit drawing primitives inside `r`, and the paragraph as text
/// for outputs that set it themselves.
pub fn paint(fonts: &Fonts, para: &Para, r: Rect) -> (Vec<Prim>, ParaLayout, LPara) {
    paint_ex(fonts, para, r, &[])
}

/// Like `paint`, keeping clear of `ex` (in the coordinates of `r`).
pub fn paint_ex(fonts: &Fonts, para: &Para, r: Rect, ex: &[Excl]) -> (Vec<Prim>, ParaLayout, LPara) {
    let lay = layout_para_ex(fonts, para, r.w, ex);
    let sh = shape(fonts, para);
    let g = &sh.glyphs;
    let mut deco = Vec::new();
    let mut runs = Vec::new();
    let mut lines = Vec::new();
    // (line, area, url): one area per link per line, over the text it takes.
    let mut links: Vec<(usize, Rect, std::sync::Arc<str>)> = Vec::new();
    for (li, line) in lay.lines.iter().enumerate() {
        // The line as text: pieces of one run each.
        let mut pieces: Vec<Piece> = Vec::new();
        let mut last_run = usize::MAX;
        let mut last_cluster = usize::MAX;
        for &gi in &line.glyphs {
            let gl = &g[gi];
            if gl.cluster == last_cluster {
                continue;
            }
            last_cluster = gl.cluster;
            let run = &para.runs[gl.run];
            if gl.math.is_some() {
                pieces.push(Piece { text: run.text.clone(), style: run.style.clone(), math: Some(run.math.is_some_and(|m| m.display)) });
                last_run = usize::MAX;
                continue;
            }
            let t = &sh.text[gl.cluster..gl.cluster_end];
            match pieces.last_mut() {
                Some(p) if last_run == gl.run && p.math.is_none() => p.text.push_str(t),
                _ => pieces.push(Piece { text: t.to_string(), style: run.style.clone(), math: None }),
            }
            last_run = gl.run;
        }
        let dx = line.x
            + match para.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (line.avail - line.width) / 2.0,
                TextAlign::Right => line.avail - line.width,
            };
        let mut pen = r.x + dx - line.lead;
        lines.push(LLine { top: r.y + line.top, height: line.height, baseline: r.y + line.baseline, x: r.x + dx, width: line.width, pieces });
        let mut k = 0;
        while k < line.glyphs.len() {
            let ri = g[line.glyphs[k]].run;
            let style = &para.runs[ri].style;
            if let Some(mi) = g[line.glyphs[k]].math {
                let y0 = r.y + line.baseline;
                for it in &sh.maths[mi].items {
                    match it {
                        crate::math::Item::Glyph { font, id, x, y, size, text, color } => runs.push(Prim::Glyphs(GlyphRun {
                            font: *font as usize,
                            size: *size,
                            color: color.unwrap_or(style.color),
                            x: pen + x,
                            y: y0 - y,
                            glyphs: vec![PGlyph { id: *id, pen: 0.0, adv: 0.0, dx: 0.0, dy: 0.0, range: 0..text.len() }],
                            text: text.clone(),
                            math: true,
                        })),
                        crate::math::Item::Rule { x, y, w, h, color } => deco.push(Prim::Rect {
                            r: Rect::new(pen + x, y0 - y - h, *w, *h),
                            fill: Some(color.unwrap_or(style.color)),
                            stroke: None,
                            radius: 0.0,
                        }),
                    }
                }
                pen += g[line.glyphs[k]].adv;
                k += 1;
                continue;
            }
            let start_pen = pen;
            let mut pg = Vec::new();
            let mut j = k;
            while j < line.glyphs.len() && g[line.glyphs[j]].run == ri {
                let gl = &g[line.glyphs[j]];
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
            if let Some(url) = style.link.as_ref().filter(|_| ink_w > 0.0) {
                let top = r.y + line.baseline - f.ascent * style.size;
                let area = Rect::new(start_pen, top, ink_w, (f.ascent + f.descent) * style.size);
                match links.last_mut() {
                    // `[**a** b](u)` is two runs but one link.
                    Some((l, a, u)) if *l == li && u == url => {
                        let (x0, y0) = (a.x.min(area.x), a.y.min(area.y));
                        let (x1, y1) = ((a.x + a.w).max(area.x + area.w), (a.y + a.h).max(area.y + area.h));
                        *a = Rect::new(x0, y0, x1 - x0, y1 - y0);
                    }
                    _ => links.push((li, area, url.clone())),
                }
            }
            if style.strike {
                // Through the middle of the Japanese, a little above the x-height's.
                let y = r.y + line.baseline - style.size * 0.32;
                deco.push(Prim::Line { a: (start_pen, y), b: (start_pen + ink_w, y), color: style.color, width: (style.size * 0.06).max(1.0) });
            }
            // One glyph run per font inside the style run (fallback glyphs differ).
            let mut a = 0;
            while a < pg.len() {
                let font = pg[a].0.font;
                let mut b = a;
                while b < pg.len() && pg[b].0.font == font {
                    b += 1;
                }
                let (s0, s1) = (pg[a].0.cluster, pg[a..b].iter().map(|(x, _)| x.cluster_end).max().unwrap_or(pg[a].0.cluster));
                let x0 = pg[a].1;
                runs.push(Prim::Glyphs(GlyphRun {
                    font: font as usize,
                    size: style.size,
                    color: style.color,
                    x: start_pen + x0,
                    y: r.y + line.baseline - style.rise,
                    glyphs: pg[a..b]
                        .iter()
                        .map(|(gl, p)| PGlyph { id: gl.id, pen: *p - x0, adv: gl.adv, dx: gl.dx, dy: gl.dy, range: (gl.cluster - s0)..(gl.cluster_end - s0) })
                        .collect(),
                    text: sh.text[s0..s1].to_string(),
                    math: false,
                }));
                a = b;
            }
            k = j;
        }
    }
    deco.extend(runs);
    // Last, so that they lie over the glyphs they cover.
    deco.extend(links.into_iter().map(|(_, r, url)| Prim::Link { r, url }));
    let lp = LPara { align: para.align, wrap: para.wrap, prims: 0, lines };
    (deco, lay, lp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> Fonts {
        let req = FontRequest { sans: vec![], mono: vec![], math: vec![], serif: vec![], regular_file: None, bold_file: None, dirs: vec![] };
        Fonts::load(&req, &mut crate::source::Diags::default()).unwrap()
    }

    fn para(text: &str) -> Para {
        let style = Style { font: FontId::Sans, size: 30.0, color: Color::WHITE, bg: None, underline: false, strike: false, rise: 0.0, link: None };
        Para { runs: vec![Run::new(text, style)], align: TextAlign::Left, line_height: 1.5, wrap: true, balance: false }
    }

    /// A line break breaks the line and draws nothing: not the font's box for a missing glyph.
    #[test]
    fn a_line_break_is_not_a_glyph() {
        let f = fonts();
        for font in [FontId::Sans, FontId::SansBold, FontId::Mono] {
            let mut p = para("一行目\nline two");
            p.runs[0].style.font = font;
            let sh = shape(&f, &p);
            assert!(sh.glyphs.iter().all(|g| g.id != 0), "{font:?}");
            let l = layout_para(&f, &p, 600.0);
            assert_eq!(l.lines.len(), 2);
            assert!(l.missing.is_empty());
        }
    }

    /// Lines beside a float are set in the room it leaves; the rest use the full width.
    #[test]
    fn lines_flow_around_an_exclusion() {
        let f = fonts();
        let p = para(&"あ".repeat(120));
        let right = [Excl { x0: 600.0, x1: f32::INFINITY, y0: 0.0, y1: 100.0 }];
        let l = layout_para_ex(&f, &p, 1000.0, &right);
        let (beside, below): (Vec<_>, Vec<_>) = l.lines.iter().partition(|x| x.top < 100.0);
        assert!(!beside.is_empty() && !below.is_empty());
        assert!(beside.iter().all(|x| x.x == 0.0 && x.width <= 600.0 + 0.5));
        assert!(below.iter().take(below.len() - 1).all(|x| x.width > 900.0));
        let left = [Excl { x0: f32::NEG_INFINITY, x1: 300.0, y0: 0.0, y1: 100.0 }];
        let l = layout_para_ex(&f, &p, 1000.0, &left);
        assert!(l.lines.iter().filter(|x| x.top < 100.0).all(|x| x.x == 300.0 && x.width <= 700.0 + 0.5));
        // Without an exclusion nothing changes.
        let a = layout_para(&f, &p, 1000.0);
        let b = layout_para_ex(&f, &p, 1000.0, &[]);
        assert_eq!(a.lines.iter().map(|x| x.glyphs.clone()).collect::<Vec<_>>(), b.lines.iter().map(|x| x.glyphs.clone()).collect::<Vec<_>>());
    }

    /// A word too wide for the room beside a float moves below it instead of being broken.
    #[test]
    fn a_wide_word_moves_below_the_exclusion() {
        let f = fonts();
        let p = para("supercalifragilisticexpialidocious");
        let ex = [Excl { x0: 200.0, x1: f32::INFINITY, y0: 0.0, y1: 100.0 }];
        let l = layout_para_ex(&f, &p, 1000.0, &ex);
        assert_eq!(l.overflow, 0.0);
        let first = l.lines.iter().find(|x| !x.glyphs.is_empty()).unwrap();
        assert!(first.top >= 100.0 - 0.5, "{}", first.top);
    }

    /// A link is an area over its text, after the glyphs, one per line it
    /// takes: `[**a** b](u)` is two runs but one area.
    #[test]
    fn a_link_lies_over_its_text_once_per_line() {
        let f = fonts();
        let mut p = para("見て ");
        let url: std::sync::Arc<str> = "https://example.com".into();
        let link = Style { underline: true, link: Some(url.clone()), ..p.runs[0].style.clone() };
        p.runs.push(Run::new("太字", Style { font: FontId::SansBold, ..link.clone() }));
        p.runs.push(Run::new(" と本文", link));
        let (prims, _, _) = paint(&f, &p, Rect::new(0.0, 0.0, 1000.0, 400.0));
        let links: Vec<&Rect> = prims.iter().filter_map(|x| if let Prim::Link { r, url: u } = x { assert_eq!(u, &url); Some(r) } else { None }).collect();
        assert_eq!(links.len(), 1);
        assert!(matches!(prims.last(), Some(Prim::Link { .. })));
        let glyphs: Vec<&GlyphRun> = prims.iter().filter_map(|x| if let Prim::Glyphs(g) = x { Some(g) } else { None }).collect();
        // From the first linked glyph to the end of the text.
        assert!((links[0].x - glyphs[1].x).abs() < 0.5, "{} {}", links[0].x, glyphs[1].x);
        let last = glyphs.last().unwrap();
        let end = last.x + last.glyphs.last().map_or(0.0, |g| g.pen + g.adv);
        assert!((links[0].x + links[0].w - end).abs() < 0.5);

        // Narrow enough to wrap: an area on each line.
        let (prims, lay, _) = paint(&f, &p, Rect::new(0.0, 0.0, 90.0, 400.0));
        assert!(lay.lines.len() > 1);
        assert!(prims.iter().filter(|x| matches!(x, Prim::Link { .. })).count() > 1);
    }
}
