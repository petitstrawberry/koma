//! Fonts, shaping and line breaking. Done once, here, for every output.

use crate::base::{Color, Rect};
use crate::lir::{GlyphRun, PGlyph, Prim};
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
    /// `KOMA_FONT_PATH`, then the system), and the file each one came from is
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
                        "none of these fonts is installed: {}\n  searched `fonts/` next to the deck, KOMA_FONT_PATH and the system fonts\n  hint: install Noto Sans CJK (e.g. `fonts-noto-cjk`), put font files in `fonts/` next to the deck, or name an installed family with `font: ...` in the deck settings",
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
    /// Baseline shift in px, up positive (citation markers sit below).
    pub rise: f32,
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
fn fallbacks(id: FontId) -> &'static [FontId] {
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
        let baseline = y + above;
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
    (deco, lay)
}
