//! mekuru — a compiler for fixed-canvas, step-animated documents (slides).
//!
//!   source ──parse──▶ Semantic IR ──theme──▶ view tree ──layout──▶ Layout IR ──▶ PDF / HTML / SVG / JSON / PPTX
//!
//! The library compiles a deck into bytes and strings; it writes no files and
//! reads nothing from the environment. A [`Session`] keeps the fonts and the
//! compiled plugins from one build to the next, for callers that build the
//! same deck again and again (`mekuru watch`, an editor).
//!
//! ```no_run
//! let mut session = mekuru::Session::new(mekuru::Search::default());
//! let out = session.compile(std::path::Path::new("talk.md"), &mekuru::Options { formats: vec![mekuru::Format::Pdf], ..Default::default() });
//! eprint!("{}", out.report(false));
//! if let Some(pdf) = &out.pdf {
//!     std::fs::write("talk.pdf", pdf).unwrap();
//! }
//! ```

pub mod base;
pub mod complete;
pub mod embedded;
pub mod highlight;
pub mod layout;
pub mod lex;
pub mod lint;
pub mod lir;
pub mod math;
pub mod out_json;
pub mod out_omml;
pub mod out_pdf;
pub mod out_pptx;
pub mod out_svg;
pub mod parse;
pub mod plugin;
pub mod project;
pub mod sem;
pub mod source;
pub mod text;
pub mod theme;
pub mod theme_file;
pub mod ttf;
pub mod view;

pub use project::Search;
pub use source::Severity;

use base::Rect;
use lir::{LDeck, LSlide};
use source::{Diag, Diags, SourceFile};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    /// One self-contained page that presents the deck.
    Html,
    /// One SVG per step of each slide (only the last step with `handout`).
    Svg,
    /// The laid-out tree, for tools.
    Json,
    /// A PowerPoint deck: text as text, steps as click animations.
    Pptx,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// What to produce; none only checks the deck.
    pub formats: Vec<Format>,
    /// One page per slide (its final step) in PDF and SVG.
    pub handout: bool,
    /// Produce the outputs even when the deck has errors.
    pub force: bool,
    /// Warnings are errors: for a deck that must be clean before it goes out.
    pub strict: bool,
}

/// One step of one slide, as SVG.
pub struct Frame {
    /// From 1.
    pub slide: usize,
    /// From 0.
    pub step: u32,
    pub svg: String,
}

/// One slide of the deck, for an outline or a preview that follows the text.
#[derive(Clone, Debug)]
pub struct SlideInfo {
    /// From 1.
    pub number: usize,
    pub title: Option<String>,
    pub layout: String,
    /// Steps after the first; the slide has `steps + 1` frames.
    pub steps: u32,
    pub notes: String,
    /// Byte range in the deck's text.
    pub span: std::ops::Range<usize>,
    /// Its first and last line, from 1.
    pub lines: (usize, usize),
    /// Its first page in the PDF these options make, from 0.
    pub first_page: usize,
    /// How many pages it takes there (1 with `handout`).
    pub pages: usize,
}

/// A diagnostic, placed in the deck when it has a place.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub hint: Option<String>,
    /// Byte range in the deck's text.
    pub span: Option<std::ops::Range<usize>>,
    /// From 1, with the column counted in characters from 1.
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// The result of one build.
pub struct Output {
    pub pdf: Option<Vec<u8>>,
    pub html: Option<String>,
    pub svg: Vec<Frame>,
    pub json: Option<String>,
    pub pptx: Option<Vec<u8>>,
    pub slides: usize,
    pub frames: usize,
    /// The slides in order; empty when nothing was laid out.
    pub outline: Vec<SlideInfo>,
    /// The canvas, in points.
    pub size: (f32, f32),
    pub errors: usize,
    pub warnings: usize,
    /// True when errors kept the outputs from being produced.
    pub blocked: bool,
    /// False when the deck could not be read or its fonts loaded, so nothing
    /// was laid out.
    pub ran: bool,
    /// Files the build read (the deck, mekuru.toml, themes, images, fonts,
    /// plugins and their data), to rebuild when one changes.
    pub inputs: Vec<PathBuf>,
    src: Option<SourceFile>,
    diags: Diags,
}

impl Output {
    fn failed(message: String, inputs: Vec<PathBuf>, src: Option<SourceFile>, mut diags: Diags) -> Output {
        diags.error(None, message);
        Output { pdf: None, html: None, svg: Vec::new(), json: None, pptx: None, slides: 0, frames: 0, outline: Vec::new(), size: (0.0, 0.0), errors: diags.count(Severity::Error), warnings: diags.count(Severity::Warning), blocked: true, ran: false, inputs, src, diags }
    }

    /// The deck's text as it was read, which the byte ranges point into.
    pub fn text(&self) -> Option<&str> {
        self.src.as_ref().map(|s| s.text.as_str())
    }

    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        self.diags
            .list
            .iter()
            .map(|d| {
                let at = d.span.zip(self.src.as_ref()).map(|(s, src)| {
                    let line = src.line_of(s.start);
                    let column = src.text[src.line_start(line)..s.start.min(src.text.len())].chars().count() + 1;
                    (line + 1, column)
                });
                Diagnostic { severity: d.severity, message: d.message.clone(), hint: d.hint.clone(), span: d.span.map(|s| s.start..s.end), line: at.map(|a| a.0), column: at.map(|a| a.1) }
            })
            .collect()
    }

    /// The diagnostics as mekuru prints them, with source lines, and the
    /// summary line.
    pub fn report(&self, color: bool) -> String {
        let body = match &self.src {
            Some(src) => self.diags.render(src, color),
            None => self.diags.render(&SourceFile::new("", ""), color),
        };
        if !self.ran {
            return format!("{}\n", body.trim_end());
        }
        let mut s = format!("{body}{} slides, {} frames · {} error(s), {} warning(s)\n", self.slides, self.frames, self.errors, self.warnings);
        if self.blocked {
            s.push_str("no output written (fix the errors, or pass --force)\n");
        }
        s
    }
}

type Stamps = Vec<(PathBuf, Option<SystemTime>)>;

/// The fonts of the last build and what they were loaded from.
struct FontCache {
    key: (Vec<String>, Vec<String>, Vec<String>, Vec<String>, Option<PathBuf>, Option<PathBuf>, Vec<PathBuf>, Stamps),
    fonts: Arc<text::Fonts>,
    fontdb: Arc<usvg::fontdb::Database>,
    /// What loading them said, said again on every build that reuses them.
    notes: Vec<Diag>,
}

/// Builds decks, keeping fonts and compiled plugins between builds.
pub struct Session {
    search: Search,
    fonts: Option<FontCache>,
    plugins: Option<plugin::Cache>,
}

impl Session {
    pub fn new(search: Search) -> Session {
        Session { search, fonts: None, plugins: None }
    }

    /// How many times plugins have been compiled in this session.
    #[cfg(feature = "plugins")]
    pub fn plugin_compiles(&self) -> usize {
        self.plugins.as_ref().map_or(0, |c| c.compiles)
    }

    /// How long one plugin call may take before it is stopped (10 s unless
    /// set).
    #[cfg(feature = "plugins")]
    pub fn set_plugin_time_limit(&mut self, limit: std::time::Duration) {
        self.plugins.get_or_insert_with(Default::default).time_limit = limit;
    }

    /// What can be typed at byte `offset` of `text`, the text of the deck at
    /// `deck_path` as the editor has it (saved or not). Nothing is typeset;
    /// plugins are only asked what they provide, and stay compiled for the
    /// builds that follow.
    pub fn complete(&mut self, text: &str, offset: usize, deck_path: &Path) -> complete::Completions {
        let base_dir = deck_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let project = project::load(&base_dir, &self.search).unwrap_or_default();
        let mut plugins = plugin::Plugins::with_cache(project.plugins.clone(), project.plugin_dirs.clone(), self.plugins.take().unwrap_or_default());
        let out = complete::complete(text, offset, &base_dir, &project, &mut plugins);
        self.plugins = Some(plugins.into_cache());
        out
    }

    /// Compiles the deck at `deck`. Problems with the deck are reported in
    /// the output's diagnostics, never as a panic or an `Err`.
    pub fn compile(&mut self, deck_path: &Path, opts: &Options) -> Output {
        match std::fs::read_to_string(deck_path) {
            Ok(text) => self.compile_text(deck_path, text, opts),
            Err(e) => Output::failed(format!("cannot read {}: {e}", deck_path.display()), vec![deck_path.to_path_buf()], None, Diags::default()),
        }
    }

    /// What can be typed at byte `offset` of `text`, the text of the deck at
    /// `deck_path`, and a few words on what is written there, if mekuru knows it.
    pub fn hover(&mut self, text: &str, offset: usize, deck_path: &Path) -> Option<complete::Hover> {
        let base_dir = deck_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let project = project::load(&base_dir, &self.search).unwrap_or_default();
        let mut plugins = plugin::Plugins::with_cache(project.plugins.clone(), project.plugin_dirs.clone(), self.plugins.take().unwrap_or_default());
        let out = complete::hover(text, offset, &base_dir, &project, &mut plugins);
        self.plugins = Some(plugins.into_cache());
        out
    }

    /// Compiles `text` as the deck at `deck_path`: for an editor, whose text
    /// is not the file's yet. Everything else (mekuru.toml, images, plugins)
    /// is found from the path, as for a file.
    pub fn compile_text(&mut self, deck_path: &Path, text: String, opts: &Options) -> Output {
        let mut inputs = vec![deck_path.to_path_buf()];
        let mut diags = Diags::default();
        let name = deck_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let src = SourceFile::new(name, text);

        // Front end
        let deck = parse::parse(&src, &mut diags);
        let base_dir = deck_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let project = match project::load(&base_dir, &self.search) {
            Ok(p) => p,
            Err(e) => {
                diags.error(None, e);
                project::Project::default()
            }
        };
        inputs.extend(project::find(&base_dir));
        let (tokens, theme_files) = theme::tokens_from_config(&deck, &base_dir, &project, &mut diags);
        inputs.extend(theme_files);
        let mut req = text::FontRequest {
            sans: tokens.font.clone(),
            mono: tokens.font_mono.clone(),
            math: tokens.font_math.clone(),
            serif: tokens.font_serif.clone(),
            regular_file: tokens.font_regular.clone(),
            bold_file: tokens.font_bold.clone(),
            dirs: vec![],
        };
        let deck_fonts = base_dir.join("fonts");
        if deck_fonts.is_dir() {
            req.dirs.push(deck_fonts);
        }
        req.dirs.extend(project.font_dirs.iter().filter(|d| d.is_dir()).cloned());
        inputs.extend(req.dirs.iter().cloned());
        inputs.extend(req.regular_file.iter().chain(&req.bold_file).cloned());
        let (fonts, fontdb) = match self.fonts(&req, &mut diags) {
            Ok(f) => f,
            Err(e) => return Output::failed(e, inputs, Some(src), diags),
        };

        // Middle: build view trees and lay them out
        let size = tokens.canvas;
        let title = if tokens.title.is_empty() { deck_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { tokens.title.clone() };
        let meta = tokens.meta.clone();
        let mut builder = theme::Builder::new(tokens, &mut diags, base_dir, fontdb);
        builder.plugins = plugin::Plugins::with_cache(project.plugins.clone(), project.plugin_dirs.clone(), self.plugins.take().unwrap_or_default());
        builder.fonts = Some(&fonts);
        let mut built = Vec::new();
        for (i, s) in deck.slides.iter().enumerate() {
            builder.plugin_widths = None;
            let mut b = builder.build_slide(s, i + 1);
            if builder.plugin_holes > 0 {
                // Plugins are told the width they get: lay the slide out with
                // their places held, read the widths, then build it again.
                let mut scratch = Diags::default();
                let mut eng = layout::Engine::new(&fonts, &mut scratch, i + 1);
                let root = eng.place(&b.root, Rect::new(0.0, 0.0, size.w, size.h));
                let mut widths = std::collections::HashMap::new();
                root.walk(&mut |n, _| {
                    if let Some(k) = n.key.as_deref().and_then(theme::plugin_hole_span) {
                        widths.entry(k).or_insert(n.rect.w);
                    }
                });
                builder.plugin_widths = Some(widths);
                b = builder.build_slide(s, i + 1);
            }
            built.push((b, s));
        }
        builder.plugin_widths = None;
        inputs.extend(builder.image_paths());
        let plugins = std::mem::replace(&mut builder.plugins, plugin::Plugins::new(Vec::new(), Vec::new()));
        drop(builder);
        let used = plugins.used();
        self.plugins = Some(plugins.into_cache());
        if !used.is_empty() {
            let each = |(n, p, g): &(String, PathBuf, plugin::Grants)| {
                let g = g.describe();
                if g.is_empty() { format!("{n} ({})", p.display()) } else { format!("{n} ({}; {g})", p.display()) }
            };
            diags.note(None, format!("plugins: {}", used.iter().map(each).collect::<Vec<_>>().join(", ")));
        }
        let mut slides = Vec::new();
        for (i, (b, s)) in built.into_iter().enumerate() {
            let mut eng = layout::Engine::new(&fonts, &mut diags, i + 1);
            eng.src = &src.text;
            let root = eng.place(&b.root, Rect::new(0.0, 0.0, size.w, size.h));
            slides.push(LSlide { number: i + 1, layout: b.layout, title: b.title, steps: s.steps, bg: b.bg, notes: s.notes.clone(), span: s.span, root });
        }
        let ldeck = LDeck { size, title, meta, slides };
        lint::run(&ldeck, &mut diags);
        if opts.strict {
            for d in diags.list.iter_mut().filter(|d| d.severity == Severity::Warning) {
                d.severity = Severity::Error;
            }
        }

        // Back end
        let blocked = diags.has_errors() && !opts.force;
        let (mut pdf, mut html, mut svg, mut json, mut pptx) = (None, None, Vec::new(), None, None);
        if !blocked {
            for f in &opts.formats {
                match f {
                    Format::Pdf => match out_pdf::pdf(&ldeck, &fonts, &out_pdf::PdfOptions { handout: opts.handout }, &mut diags) {
                        Ok(bytes) => pdf = Some(bytes),
                        Err(e) => {
                            diags.error(None, e);
                        }
                    },
                    Format::Html => {
                        html = Some(out_svg::html(&ldeck, &fonts));
                        let morphs = ldeck.slides.windows(2).filter(|w| shares_key(&w[0], &w[1])).count();
                        if morphs > 0 {
                            diags.note(None, format!("html: {morphs} slide transition(s) morph elements that share an id"));
                        }
                    }
                    Format::Json => json = Some(out_json::json(&ldeck, &src, &fonts)),
                    Format::Pptx => match out_pptx::pptx(&ldeck, &fonts, &mut diags) {
                        Ok(bytes) => pptx = Some(bytes),
                        Err(e) => {
                            diags.error(None, e);
                        }
                    },
                    Format::Svg => {
                        for s in &ldeck.slides {
                            let steps: Vec<u32> = if opts.handout { vec![s.steps] } else { (0..=s.steps).collect() };
                            for step in steps {
                                svg.push(Frame { slide: s.number, step, svg: out_svg::frame_svg(&ldeck, &fonts, s, step) });
                            }
                        }
                    }
                }
            }
        }
        let frames = ldeck.slides.iter().map(|s| s.steps as usize + 1).sum();
        let mut page = 0;
        let outline = ldeck
            .slides
            .iter()
            .map(|s| {
                let pages = if opts.handout { 1 } else { s.steps as usize + 1 };
                let last = s.span.end.max(s.span.start + 1) - 1;
                let info = SlideInfo {
                    number: s.number,
                    title: s.title.clone(),
                    layout: s.layout.clone(),
                    steps: s.steps,
                    notes: s.notes.clone(),
                    span: s.span.start..s.span.end,
                    lines: (src.line_of(s.span.start) + 1, src.line_of(last.min(src.text.len().saturating_sub(1))) + 1),
                    first_page: page,
                    pages,
                };
                page += pages;
                info
            })
            .collect();
        Output {
            pdf,
            html,
            svg,
            json,
            pptx,
            slides: ldeck.slides.len(),
            frames,
            outline,
            size: (ldeck.size.w, ldeck.size.h),
            errors: diags.count(Severity::Error),
            warnings: diags.count(Severity::Warning),
            blocked: blocked && !opts.formats.is_empty(),
            ran: true,
            inputs,
            src: Some(src),
            diags,
        }
    }

    /// The fonts for `req`, loaded again only when the request or a font
    /// file or folder changed.
    fn fonts(&mut self, req: &text::FontRequest, diags: &mut Diags) -> Result<(Arc<text::Fonts>, Arc<usvg::fontdb::Database>), String> {
        let watched: Vec<PathBuf> = req.dirs.iter().chain(&req.regular_file).chain(&req.bold_file).cloned().collect();
        let key = (req.sans.clone(), req.mono.clone(), req.math.clone(), req.serif.clone(), req.regular_file.clone(), req.bold_file.clone(), req.dirs.clone(), stamps(&watched));
        if let Some(c) = self.fonts.as_ref().filter(|c| c.key == key) {
            diags.list.extend(c.notes.iter().cloned());
            return Ok((c.fonts.clone(), c.fontdb.clone()));
        }
        let mut own = Diags::default();
        let loaded = text::Fonts::load(req, &mut own);
        diags.list.extend(own.list.iter().cloned());
        let fonts = Arc::new(loaded?);
        let fontdb = fonts.svg_fontdb();
        self.fonts = Some(FontCache { key, fonts: fonts.clone(), fontdb: fontdb.clone(), notes: own.list });
        Ok((fonts, fontdb))
    }
}

/// Modification times of `paths`; a folder counts its files.
pub fn stamps(paths: &[PathBuf]) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                let mut v: Vec<_> = rd.flatten().map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).ok())).collect();
                v.sort();
                out.extend(v);
            }
        } else {
            out.push((p.clone(), std::fs::metadata(p).and_then(|m| m.modified()).ok()));
        }
    }
    out
}

// An app compiles on a background thread, holding the session behind a lock.
const _: () = {
    const fn send<T: Send>() {}
    send::<Session>();
    send::<Output>();
};

fn shares_key(a: &LSlide, b: &LSlide) -> bool {
    let mut ka = Vec::new();
    a.root.walk(&mut |n, _| ka.extend(n.key.clone()));
    let mut found = false;
    b.root.walk(&mut |n, _| found |= n.key.as_ref().map_or(false, |k| ka.contains(k)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session keeps fonts and plugins, and notices when a plugin changes.
    #[cfg(feature = "plugins")]
    #[test]
    fn a_session_reuses_what_it_loaded() {
        let root = std::env::temp_dir().join(format!("mekuru-session-{}", std::process::id()));
        std::fs::create_dir_all(root.join("plugins")).unwrap();
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        std::fs::copy(examples.join("qr.wasm"), root.join("plugins/qr.wasm")).unwrap();
        std::fs::write(root.join("mekuru.toml"), "[paths]\nplugins = [\"plugins\"]\n").unwrap();
        let deck = root.join("d.md");
        std::fs::write(&deck, "---\nmekuru: 1\n---\n\n## a\n\n::: qr {data=x}\n:::\n\n- broken {nope=1}\n").unwrap();
        let mut s = Session::new(Search::default());
        let opts = Options { formats: vec![Format::Svg], ..Default::default() };

        let first = s.compile(&deck, &opts);
        assert_eq!(s.plugin_compiles(), 1);
        let fonts = s.fonts.as_ref().unwrap().fonts.clone();
        let again = s.compile(&deck, &opts);
        assert_eq!(s.plugin_compiles(), 1, "the second build reuses the compiled plugin");
        // Asking what can be typed uses the same compiled plugin, and leaves it for the next build.
        let text = "---\nmekuru: 1\n---\n\n::: q";
        assert!(s.complete(text, text.len(), &deck).items.iter().any(|i| i.label == "qr"));
        s.compile(&deck, &opts);
        assert_eq!(s.plugin_compiles(), 1, "completion and builds share the compiled plugin");
        assert!(Arc::ptr_eq(&fonts, &s.fonts.as_ref().unwrap().fonts), "and the fonts");
        assert_eq!(first.report(false), again.report(false), "the same report, notes included");
        assert_eq!(again.outline.len(), 1);
        let o = &again.outline[0];
        assert_eq!((o.number, o.title.as_deref(), o.first_page, o.pages), (1, Some("a"), 0, 1), "{o:?}");
        assert_eq!(o.lines, (4, 10), "from after the front matter to the end: {o:?}");
        assert!(again.report(false).contains("plugins: qr"), "{}", again.report(false));
        assert!(again.inputs.iter().any(|p| p.ends_with("plugins/qr.wasm")));

        // Placed diagnostics carry line and column.
        let d = again.diagnostics().into_iter().find(|d| d.severity == Severity::Error).expect("an error for `nope`");
        assert_eq!((d.line, d.column), (Some(10), Some(10)), "at the `{{`: {d:?}");
        assert!(again.blocked && again.svg.is_empty());

        // A different file under the same name is loaded afresh.
        std::fs::copy(examples.join("chart.wasm"), root.join("plugins/qr.wasm")).unwrap();
        let swapped = s.compile(&deck, &opts);
        assert_eq!(s.plugin_compiles(), 2, "a changed file is compiled again");
        // chart.wasm's one component takes `data` for a file to read.
        assert!(swapped.report(false).contains("cannot read `x`"), "{}", swapped.report(false));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `draft` is carried to the outputs, and `danger` is a callout kind
    /// with a colour in every theme, also one written before it existed.
    #[test]
    fn draft_and_danger() {
        let root = std::env::temp_dir().join(format!("mekuru-draft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("old.toml"), "base = \"default\"\n[colors]\ncallout = [\"#111111\", \"#222222\", \"#333333\"]\n").unwrap();
        let mut s = Session::new(Search::default());
        let opts = Options { formats: vec![Format::Json, Format::Html], ..Default::default() };
        for theme in theme::THEMES.iter().copied().chain(["old.toml"]) {
            let deck = root.join("d.md");
            std::fs::write(&deck, format!("---\nmekuru: 1\ntheme: {theme}\ndraft: true\n---\n\n## a\n\n::: callout {{kind=danger}}\n危険\n:::\n")).unwrap();
            let out = s.compile(&deck, &opts);
            assert_eq!(out.errors, 0, "{theme}: {}", out.report(false));
            assert!(out.json.as_deref().unwrap().contains("\"draft\":true") || out.json.as_deref().unwrap().contains("\"draft\": true"), "{theme}");
            assert!(out.html.as_deref().unwrap().contains("<meta name=\"mekuru:draft\" content=\"true\">"), "{theme}");
        }
        let deck = root.join("e.md");
        std::fs::write(&deck, "---\nmekuru: 1\ndraft: maybe\n---\n\n## a\n").unwrap();
        assert_eq!(s.compile(&deck, &opts).errors, 1);
        std::fs::write(&deck, "---\nmekuru: 1\n---\n\n## a\n").unwrap();
        let out = s.compile(&deck, &opts);
        assert!(!out.html.as_deref().unwrap().contains("mekuru:draft"), "not a draft unless it says so");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Content may run into the margin under it, short of the slide's edge;
    /// meeting the page number there is a warning, and `strict` makes
    /// warnings errors.
    #[test]
    fn the_bottom_margin_gives_a_little() {
        let root = std::env::temp_dir().join(format!("mekuru-margin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // A theme whose text reaches under the page number.
        std::fs::write(root.join("wide.toml"), "base = \"default\"\n[layout]\npadding = [60, 0, 64, 80]\n").unwrap();
        let mut s = Session::new(Search::default());
        let deck = root.join("d.md");
        let mut build = |head: &str, items: usize, last: &str, strict: bool| {
            let list: String = (1..items).map(|i| format!("- 項目 {i}\n")).collect();
            std::fs::write(&deck, format!("---\nmekuru: 1\n{head}---\n\n## 見出し\n\n{list}- {last}\n")).unwrap();
            let out = s.compile(&deck, &Options { strict, ..Default::default() });
            (out.errors, out.warnings, out.report(false))
        };
        // Ten items are 12px taller than the content box: into the margin, and fine.
        let (errors, warnings, report) = build("", 10, "最後", false);
        assert_eq!((errors, warnings), (0, 0), "{report}");
        // Eleven come within 24px of the edge.
        let (errors, _, report) = build("", 11, "最後", false);
        assert!(errors == 1 && report.contains("26px too tall"), "{report}");
        // In the margin, a line that reaches the page number.
        let long = "右下のページ番号まで届く長い行です。".repeat(4) + "さらに続きます";
        let (errors, warnings, report) = build("theme: wide.toml\nfont-size: 29\n", 10, &long, false);
        assert!(errors == 0 && warnings == 1 && report.contains("runs into the page number"), "{report}");
        let (errors, warnings, report) = build("theme: wide.toml\nfont-size: 29\n", 10, &long, true);
        assert_eq!((errors, warnings), (1, 0), "{report}");
        // The same line clear of the margin meets nothing.
        let (errors, warnings, report) = build("theme: wide.toml\nfont-size: 29\n", 8, &long, false);
        assert_eq!((errors, warnings), (0, 0), "{report}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A source line's end breaks the line, unless the deck says
    /// `breaks: false`; two spaces at the end always do.
    #[test]
    fn source_lines_break_where_they_end() {
        let root = std::env::temp_dir().join(format!("mekuru-breaks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let deck = root.join("d.md");
        let mut s = Session::new(Search::default());
        // The lines of text a body gives: the height of its text, in lines of one.
        let mut height = |head: &str, body: &str| {
            std::fs::write(&deck, format!("---\nmekuru: 1\n{head}---\n\n{body}\n")).unwrap();
            let out = s.compile(&deck, &Options { formats: vec![Format::Json], ..Default::default() });
            assert_eq!((out.errors, out.warnings), (0, 0), "{}", out.report(false));
            let v: serde_json::Value = serde_json::from_str(out.json.as_deref().unwrap()).unwrap();
            fn tallest(n: &serde_json::Value) -> f64 {
                let own = if n["text"].is_string() && n["role"] == "paragraph" { n["rect"][3].as_f64().unwrap_or(0.0) } else { 0.0 };
                n["children"].as_array().into_iter().flatten().map(tallest).fold(own, f64::max)
            }
            tallest(&v["slides"][0]["tree"])
        };
        let one = height("", "一行目");
        assert!(one > 0.0);
        let mut lines = |head: &str, body: &str| (height(head, body) / one).round() as usize;
        assert_eq!(lines("", "一行目\n二行目\n三行目"), 3);
        assert_eq!(lines("", "line one\nline two"), 2);
        assert_eq!(lines("", "- 項目\n  続き"), 2);
        assert_eq!(lines("breaks: false\n", "一行目\n二行目\n三行目"), 1);
        assert_eq!(lines("breaks: false\n", "line one\nline two"), 1);
        // Two spaces at a line's end ask for it, whatever the setting.
        assert_eq!(lines("breaks: false\n", "一行目  \n二行目\n三行目"), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A slide too tall says so at the first line that does not fit, not at
    /// the top of the block it is in.
    #[test]
    fn too_tall_points_at_what_does_not_fit() {
        let root = std::env::temp_dir().join(format!("mekuru-tall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let deck = root.join("d.md");
        let mut s = Session::new(Search::default());
        let mut at = |body: String| {
            std::fs::write(&deck, format!("---\nmekuru: 1\n---\n\n## 見出し\n\n{body}")).unwrap();
            let out = s.compile(&deck, &Options::default());
            let d = out.diagnostics().into_iter().find(|d| d.severity == Severity::Error).expect("an error");
            assert!(d.message.contains("too tall"), "{}", d.message);
            let span = d.span.clone().unwrap();
            // The line it starts on (the body's first is 7), and that it runs
            // to the last thing that does not fit: past it, only fences.
            let rest = &out.text().unwrap()[span.end..];
            assert!(rest.lines().all(|l| l.trim().is_empty() || l.trim() == ":::" || l.trim() == "```"), "{span:?} {rest:?}");
            d.line.unwrap()
        };
        let lines = |n: usize, what: &str| (1..=n).map(|i| format!("{what}{i}\n")).collect::<String>();
        // Ten list items fit; the eleventh is on line 17.
        assert_eq!(at(lines(13, "- 項目 ")), 17);
        // A paragraph's lines: the thirteenth, on line 19.
        assert_eq!(at(lines(16, "段落の行 ")), 19);
        // Joined into one paragraph there is no such line: the paragraph.
        assert_eq!(at(format!("{}\n{}", "長い文です。".repeat(150), "次の段落")), 7);
        // Code, by the line; a list inside a callout, by the item.
        assert_eq!(at(format!("```\n{}```\n", lines(22, "let a = "))), 23);
        assert_eq!(at(format!("::: callout\n{}:::\n", lines(13, "- 中 "))), 18);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// What does not fit is marked and nothing more: not a column that
    /// fits, nor the fences that close the blocks. Each run that does not
    /// fit is marked.
    #[test]
    fn too_tall_marks_only_what_does_not_fit() {
        let root = std::env::temp_dir().join(format!("mekuru-tall-cols-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let deck = root.join("d.md");
        let left: String = (1..=13).map(|i| format!("- 左{i}\n")).collect();
        let text = format!("---\nmekuru: 1\n---\n\n## 見出し\n\n::: columns\n::: col\n{left}:::\n::: col\n右\n:::\n:::\n\nあと\n");
        std::fs::write(&deck, &text).unwrap();
        let out = Session::new(Search::default()).compile(&deck, &Options::default());
        let marked: Vec<&str> = out
            .diagnostics()
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.span.clone().unwrap())
            .map(|s| &text[s.start..s.end])
            .collect();
        assert_eq!(marked.len(), 2, "{marked:?}");
        assert!(marked[0].starts_with("- 左") && marked[0].ends_with("- 左13"), "{marked:?}");
        assert!(!marked[0].contains(":::") && !marked[0].contains('右'), "{marked:?}");
        assert_eq!(marked[1], "あと");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Under a header band, the body's margin is its padding: what runs
    /// into the slide's edge is marked all the same.
    #[test]
    fn too_tall_under_a_header_band() {
        let root = std::env::temp_dir().join(format!("mekuru-tall-band-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let deck = root.join("d.md");
        let body: String = (1..=12).map(|i| format!("段落{i}\n\n")).collect();
        let text = format!("---\nmekuru: 1\ntheme: lab\n---\n\n## 見出し\n\n{body}最後\n");
        std::fs::write(&deck, &text).unwrap();
        let out = Session::new(Search::default()).compile(&deck, &Options::default());
        let errors: Vec<_> = out.diagnostics().into_iter().filter(|d| d.severity == Severity::Error).collect();
        assert!(!errors.is_empty(), "the slide does not fit");
        let s = errors[0].span.clone().expect("at a place");
        assert!(text[s.start..s.end].ends_with("最後"), "{:?}", &text[s.start..s.end]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `<!-- -->` is a comment, over lines and slide breaks too; `#` in the
    /// front matter. Not in code.
    #[test]
    fn comments_are_not_part_of_the_deck() {
        let root = std::env::temp_dir().join(format!("mekuru-comments-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let deck = root.join("d.md");
        let mut s = Session::new(Search::default());
        let mut build = |text: &str| {
            std::fs::write(&deck, text).unwrap();
            let out = s.compile(&deck, &Options { formats: vec![Format::Json], ..Default::default() });
            (out.slides, out.errors, out.json.clone().unwrap_or_default(), out.report(false))
        };
        let (slides, errors, json, report) = build(
            "---\nmekuru: 1\n# title: 消した題\ntitle: 題\n---\n\n## 見出し\n\n<!-- 一行 -->\n\n本文 <!-- 途中 --> 続き\n\n- 項目A\n<!-- - 消した項目 -->\n- 項目B\n\n`<!-- コード -->`\n\n<!--\n---\n\n## 消したスライド\n-->\n\n---\n\n## 二枚目\n",
        );
        assert_eq!((slides, errors), (2, 0), "{report}");
        for gone in ["一行", "途中", "消した"] {
            assert!(!json.contains(gone), "{gone}");
        }
        assert!(json.contains("本文 続き") && json.contains("<!-- コード -->") && json.contains("\"title\": \"題\""), "{json}");
        // The two items are one list still.
        assert_eq!(json.matches("\"role\": \"list\"").count(), 1, "{json}");
        let (_, errors, _, report) = build("---\nmekuru: 1\n---\n\n## 見出し\n\n<!--\n閉じていない\n");
        assert!(errors == 1 && report.contains("never closed"), "{report}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `.border` draws a line in the rule colour around an image, over the
    /// image's edge, and only where it is asked for.
    #[test]
    fn an_image_may_have_a_border() {
        let root = std::env::temp_dir().join(format!("mekuru-border-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\"><rect width=\"40\" height=\"20\"/></svg>").unwrap();
        let deck = root.join("d.md");
        let mut s = Session::new(Search::default());
        let mut build = |attrs: &str| {
            std::fs::write(&deck, format!("---\nmekuru: 1\ntheme: lab\n---\n\n## 見出し\n\n![図](a.svg){{{attrs}}}\n")).unwrap();
            let out = s.compile(&deck, &Options { formats: vec![Format::Svg], ..Default::default() });
            (out.errors, out.svg.first().map(|f| f.svg.clone()).unwrap_or_default(), out.report(false))
        };
        // lab's rule colour.
        let line = "stroke=\"#c7c7c7\"";
        let (errors, svg, report) = build("height=200");
        assert_eq!(errors, 0, "{report}");
        assert!(!svg.contains(line), "no border unless asked: {svg}");
        let (errors, svg, report) = build(".border height=200");
        assert_eq!(errors, 0, "{report}");
        let border = svg.rfind(line).expect("a border");
        assert!(svg.find("<image").expect("the image") < border, "the border is drawn after the image: {svg}");
        let (errors, _, report) = build(".border .caption");
        assert_eq!(errors, 0, "with a caption too: {report}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// PPTX: a package PowerPoint can open, the text as text, a step as a
    /// click, the notes as notes, shared ids named for Morph.
    #[test]
    fn a_deck_becomes_a_powerpoint() {
        let root = std::env::temp_dir().join(format!("mekuru-pptx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let deck = root.join("d.md");
        std::fs::write(&deck, "---\nmekuru: 1\ntitle: 題 & co\n---\n\n## 見出し {#h}\n\n- 一つ目\n- 二つ目 {.step}\n\n文中の $x^2$ も\n\n::: notes\n話すこと\n:::\n\n---\n\n## 次 {#h}\n\n| a | b |\n|--|--|\n| 1 | 2 |\n").unwrap();
        let out = Session::new(Search::default()).compile(&deck, &Options { formats: vec![Format::Pptx], ..Default::default() });
        assert_eq!(out.errors, 0, "{}", out.report(false));
        let zip = out.pptx.expect("a pptx");
        assert!(zip.starts_with(b"PK\x03\x04"));
        // The parts are deflated; read them back through the central directory.
        let parts = unzip(&zip);
        let get = |n: &str| String::from_utf8(parts.iter().find(|(p, _)| p == n).unwrap_or_else(|| panic!("{n}")).1.clone()).unwrap();
        assert!(get("[Content_Types].xml").contains("/ppt/slides/slide2.xml"));
        let s1 = get("ppt/slides/slide1.xml");
        // A list is one text box, an item a paragraph with its bullet; the
        // item with a step is built on its click.
        assert!(s1.contains("<a:t>一つ目</a:t>") && s1.contains("<a:t>二つ目</a:t>") && s1.matches("<a:buChar").count() == 2, "{s1}");
        assert!(s1.contains("presetClass=\"entr\"") && s1.contains("<p:pRg st=\"1\" end=\"1\"/>") && s1.contains("build=\"p\""), "{s1}");
        // A formula is an equation in its paragraph, mekuru's drawing for readers without them.
        assert!(s1.contains("<a14:m><m:oMath") && s1.contains("<mc:Fallback>") && s1.contains("<a:custGeom>"), "{s1}");
        assert!(get("ppt/slides/slide2.xml").contains("<a:tbl>"));
        // The fonts go along, as TrueType wrapped for PowerPoint.
        let pres = get("ppt/presentation.xml");
        assert!(pres.contains("<p:embeddedFontLst>") && pres.contains("<p:regular r:id=") && pres.contains("<p:bold r:id="), "{pres}");
        let font = &parts.iter().find(|(p, _)| p.ends_with(".fntdata")).expect("a font").1;
        assert_eq!(u32::from_le_bytes(font[8..12].try_into().unwrap()), 0x0002_0001);
        assert!(get("ppt/slides/slide2.xml").contains("p159:morph") && s1.contains("name=\"!!h\""), "{s1}");
        assert!(get("ppt/notesSlides/notesSlide1.xml").contains("話すこと"));
        assert!(get("docProps/core.xml").contains("題 &amp; co"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn unzip(z: &[u8]) -> Vec<(String, Vec<u8>)> {
        use std::io::Read;
        let u16_at = |i: usize| u16::from_le_bytes([z[i], z[i + 1]]) as usize;
        let u32_at = |i: usize| u32::from_le_bytes([z[i], z[i + 1], z[i + 2], z[i + 3]]) as usize;
        let end = z.len() - 22;
        let (count, mut at) = (u16_at(end + 10), u32_at(end + 16));
        let mut out = Vec::new();
        for _ in 0..count {
            let (method, size, name_len, local) = (u16_at(at + 10), u32_at(at + 20), u16_at(at + 28), u32_at(at + 42));
            let name = String::from_utf8(z[at + 46..at + 46 + name_len].to_vec()).unwrap();
            let start = local + 30 + u16_at(local + 26) + u16_at(local + 28);
            let raw = &z[start..start + size];
            let data = if method == 8 {
                let mut d = Vec::new();
                flate2::read::DeflateDecoder::new(raw).read_to_end(&mut d).unwrap();
                d
            } else {
                raw.to_vec()
            };
            assert_eq!(crc32fast::hash(&data), u32_at(at + 16) as u32, "{name}");
            out.push((name, data));
            at += 46 + name_len;
        }
        out
    }
}
