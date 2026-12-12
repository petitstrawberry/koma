//! Themes as TOML files.
//!
//! The built-in themes are files like any other, embedded in the binary; a deck
//! may instead name a file of its own (`theme: ./styles/talk.toml`). A theme may
//! start from another with `base`; without one it starts from mekuru's defaults.

use crate::base::Color;
use crate::highlight::Palette;
use crate::text::FontId;
use crate::theme::Tokens;
use serde::{Deserialize, Deserializer};
use std::path::{Path, PathBuf};

/// The built-in themes, in the order they are listed.
pub const BUILTIN: &[(&str, &str)] = &[
    ("default", include_str!("../themes/default.toml")),
    ("plain", include_str!("../themes/plain.toml")),
    ("paper", include_str!("../themes/paper.toml")),
    ("dark", include_str!("../themes/dark.toml")),
    ("github", include_str!("../themes/github.toml")),
    ("lab", include_str!("../themes/lab.toml")),
];

/// `theme:` names a file rather than a built-in theme.
pub fn is_path(name: &str) -> bool {
    name.contains('/') || name.contains('\\') || name.ends_with(".toml")
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    base: Option<String>,
    #[serde(default)]
    colors: Colors,
    #[serde(default)]
    text: Text,
    #[serde(default)]
    layout: Layout,
    #[serde(default)]
    style: Look,
    #[serde(default)]
    code: Code,
    #[serde(default)]
    fonts: Fonts,
    #[serde(default)]
    page: Page,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Colors {
    bg: Option<Hex>,
    fg: Option<Hex>,
    muted: Option<Hex>,
    accent: Option<Hex>,
    code_bg: Option<Hex>,
    inline_code_bg: Option<Hex>,
    rule: Option<Hex>,
    mark: Option<Hex>,
    callout: Option<Callout>,
}

/// The callout colours: note, tip, warn and, since `danger`, a fourth.
#[derive(Deserialize)]
#[serde(untagged)]
enum Callout {
    Three([Hex; 3]),
    Four([Hex; 4]),
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Text {
    body: Option<f32>,
    h1: Option<f32>,
    h2: Option<f32>,
    h3: Option<f32>,
    code: Option<f32>,
    small: Option<f32>,
    line_height: Option<f32>,
    heading_font: Option<HeadingFont>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Code {
    /// Sets all the colours below; those written next to it override it.
    palette: Option<Palette>,
    keyword: Option<Hex>,
    string: Option<Hex>,
    comment: Option<Hex>,
    number: Option<Hex>,
    r#type: Option<Hex>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Fonts {
    text: Option<Families>,
    mono: Option<Families>,
    math: Option<Families>,
    serif: Option<Families>,
    /// Font files, relative to the theme file.
    regular: Option<String>,
    bold: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged, expecting = "a font family name, or a list of them")]
enum Families {
    One(String),
    Many(Vec<String>),
}

impl Families {
    fn list(&self) -> Vec<String> {
        match self {
            Families::One(f) => vec![f.clone()],
            Families::Many(v) => v.clone(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Page {
    aspect: Option<Aspect>,
    paginate: Option<bool>,
}

#[derive(Deserialize, Clone, Copy)]
enum Aspect {
    #[serde(rename = "16:9")]
    Wide,
    #[serde(rename = "4:3")]
    Standard,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Layout {
    /// Top, right, bottom, left, as in CSS.
    padding: Option<[f32; 4]>,
    gap: Option<f32>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Look {
    title_bar: Option<bool>,
    section_fill: Option<bool>,
    bullet: Option<String>,
    sub_bullet: Option<String>,
    bullet_accent: Option<bool>,
    heading_rule: Option<bool>,
    callout_fill: Option<bool>,
    code_radius: Option<f32>,
    header_band: Option<bool>,
    title_align: Option<TitleAlign>,
    page_number: Option<Weight>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum HeadingFont {
    Sans,
    Serif,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum TitleAlign {
    Left,
    Right,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Weight {
    Normal,
    Bold,
}

/// A colour written as `#rrggbb`.
struct Hex(Color);

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Hex, D::Error> {
        let s = String::deserialize(d)?;
        Color::hex(&s).map(Hex).ok_or_else(|| serde::de::Error::custom(format!("expected a colour like \"#c8102e\", got \"{s}\"")))
    }
}

impl ThemeFile {
    /// `here` is the theme file's directory, for the font files it names.
    fn apply(&self, t: &mut Tokens, here: &Path) {
        fn set<T: Clone>(dst: &mut T, v: &Option<T>) {
            if let Some(v) = v {
                *dst = v.clone();
            }
        }
        let c = &self.colors;
        for (dst, v) in [(&mut t.bg, &c.bg), (&mut t.fg, &c.fg), (&mut t.muted, &c.muted), (&mut t.accent, &c.accent), (&mut t.code_bg, &c.code_bg), (&mut t.rule, &c.rule), (&mut t.mark, &c.mark)] {
            if let Some(h) = v {
                *dst = h.0;
            }
        }
        if let Some(h) = &c.inline_code_bg {
            t.inline_code_bg = Some(h.0);
        }
        match &c.callout {
            // Three colours, as themes had before `danger`: it keeps the base's.
            Some(Callout::Three([a, b, d])) => t.callout = [a.0, b.0, d.0, t.callout[3]],
            Some(Callout::Four([a, b, d, e])) => t.callout = [a.0, b.0, d.0, e.0],
            None => {}
        }
        let x = &self.text;
        set(&mut t.body, &x.body);
        set(&mut t.h1, &x.h1);
        set(&mut t.h2, &x.h2);
        set(&mut t.h3, &x.h3);
        set(&mut t.code, &x.code);
        set(&mut t.small, &x.small);
        set(&mut t.line_height, &x.line_height);
        if let Some(f) = x.heading_font {
            t.heading_font = match f {
                HeadingFont::Sans => FontId::SansBold,
                HeadingFont::Serif => FontId::Serif,
            };
        }
        if let Some([top, right, bottom, left]) = self.layout.padding {
            t.pad = crate::base::Edges { top, right, bottom, left };
        }
        set(&mut t.gap, &self.layout.gap);
        let s = &self.style;
        set(&mut t.title_bar, &s.title_bar);
        set(&mut t.section_fill, &s.section_fill);
        set(&mut t.bullet, &s.bullet);
        set(&mut t.sub_bullet, &s.sub_bullet);
        set(&mut t.bullet_accent, &s.bullet_accent);
        set(&mut t.heading_rule, &s.heading_rule);
        set(&mut t.callout_fill, &s.callout_fill);
        set(&mut t.code_radius, &s.code_radius);
        set(&mut t.header_band, &s.header_band);
        if let Some(a) = s.title_align {
            t.title_right = matches!(a, TitleAlign::Right);
        }
        if let Some(w) = s.page_number {
            t.num_bold = matches!(w, Weight::Bold);
        }
        let k = &self.code;
        if let Some(p) = k.palette {
            t.code_colors = p.colors();
        }
        let cc = &mut t.code_colors;
        for (dst, v) in [(&mut cc.keyword, &k.keyword), (&mut cc.string, &k.string), (&mut cc.comment, &k.comment), (&mut cc.number, &k.number), (&mut cc.type_, &k.r#type)] {
            if let Some(h) = v {
                *dst = h.0;
            }
        }
        let f = &self.fonts;
        for (dst, v) in [(&mut t.font, &f.text), (&mut t.font_mono, &f.mono), (&mut t.font_math, &f.math), (&mut t.font_serif, &f.serif)] {
            if let Some(v) = v {
                *dst = v.list();
            }
        }
        if let Some(p) = &f.regular {
            t.font_regular = Some(here.join(p));
        }
        if let Some(p) = &f.bold {
            t.font_bold = Some(here.join(p));
        }
        if let Some(a) = self.page.aspect {
            t.canvas = match a {
                Aspect::Wide => crate::base::Size { w: 1280.0, h: 720.0 },
                Aspect::Standard => crate::base::Size { w: 960.0, h: 720.0 },
            };
        }
        set(&mut t.paginate, &self.page.paginate);
    }
}

/// Why a theme could not be loaded. `hint` suggests a fix.
pub struct ThemeError {
    pub message: String,
    pub hint: Option<String>,
}

impl ThemeError {
    fn new(message: String) -> ThemeError {
        ThemeError { message, hint: None }
    }
}

/// Applies the theme `name` to `t`, its `base` first. Relative paths are taken
/// from `dir`; a bare name is a built-in theme, or `NAME.toml` in one of
/// `dirs`. Every file read is added to `files`. Returns where each theme
/// came from, the deck's own first.
pub fn load(name: &str, dir: &Path, dirs: &[PathBuf], t: &mut Tokens, files: &mut Vec<PathBuf>) -> Result<Vec<String>, ThemeError> {
    let mut chain = Vec::new();
    load_into(name, dir, dirs, t, files, &mut chain)?;
    // Code colours and callouts follow the background.
    t.dark = t.bg.contrast(Color::WHITE) > t.bg.contrast(Color { r: 0, g: 0, b: 0 });
    Ok(chain)
}

/// `NAME.toml` in the first of `dirs` that has it.
pub fn find_named(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().map(|d| d.join(format!("{name}.toml"))).find(|p| p.is_file())
}

/// The themes in `dirs`, by name; a name in an earlier directory hides later ones.
pub fn named_in(dirs: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for d in dirs {
        let mut here: Vec<(String, PathBuf)> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .filter_map(|p| Some((p.file_stem()?.to_string_lossy().to_string(), p)))
            .collect();
        here.sort();
        for (n, p) in here {
            if !out.iter().any(|(m, _)| *m == n) {
                out.push((n, p));
            }
        }
    }
    out
}

fn load_into(name: &str, dir: &Path, dirs: &[PathBuf], t: &mut Tokens, files: &mut Vec<PathBuf>, chain: &mut Vec<String>) -> Result<(), ThemeError> {
    let (label, text, here) = if is_path(name) {
        // `a/./b.toml` reads badly in messages; drop the `.` parts.
        let path: PathBuf = dir.join(name).components().filter(|c| !matches!(c, std::path::Component::CurDir)).collect();
        let text = std::fs::read_to_string(&path).map_err(|e| ThemeError::new(format!("cannot read theme {}: {e}", path.display())))?;
        files.push(path.clone());
        let here = path.parent().map(Path::to_path_buf).unwrap_or_default();
        (path.display().to_string(), text, here)
    } else {
        let builtin = BUILTIN.iter().find(|(n, _)| *n == name);
        let found = find_named(name, dirs);
        match (builtin, found) {
            (Some(_), Some(p)) => {
                return Err(ThemeError {
                    message: format!("{} has the name of the built-in theme `{name}`", p.display()),
                    hint: Some("rename the file; to start from the built-in one, write `base = \"".to_string() + name + "\"` in it"),
                });
            }
            (Some((_, text)), None) => (format!("{name} (built-in)"), text.to_string(), dir.to_path_buf()),
            (None, Some(path)) => {
                let text = std::fs::read_to_string(&path).map_err(|e| ThemeError::new(format!("cannot read theme {}: {e}", path.display())))?;
                files.push(path.clone());
                let here = path.parent().map(Path::to_path_buf).unwrap_or_default();
                (path.display().to_string(), text, here)
            }
            (None, None) => {
                let mut names: Vec<String> = BUILTIN.iter().map(|(n, _)| n.to_string()).collect();
                names.extend(named_in(dirs).into_iter().map(|(n, _)| n));
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let looked = if dirs.is_empty() { String::new() } else { format!("; looked for `{name}.toml` in {}", dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ")) };
                return Err(ThemeError {
                    message: format!("there is no theme `{name}`"),
                    hint: Some(format!("{}{looked}; a theme file can also be named by its path, like `./styles/talk.toml`", crate::source::hint_for(name, &names))),
                });
            }
        }
    };
    if chain.contains(&label) {
        chain.push(label);
        return Err(ThemeError::new(format!("themes name each other as `base` in a loop: {}", chain.join(" → "))));
    }
    chain.push(label.clone());
    let file: ThemeFile = toml::from_str(&text).map_err(|e| ThemeError::new(describe(&label, &text, &e)))?;
    if let Some(base) = &file.base {
        load_into(base, &here, dirs, t, files, chain)?;
    }
    file.apply(t, &here);
    Ok(())
}

/// `path:line:column: message`, from a TOML error.
pub fn describe(label: &str, text: &str, e: &toml::de::Error) -> String {
    let msg = e.message().trim_end();
    match e.span() {
        Some(r) => {
            let before = &text[..r.start.min(text.len())];
            let line = before.matches('\n').count() + 1;
            let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
            format!("{label}:{line}:{col}: {msg}")
        }
        None => format!("{label}: {msg}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_themes_parse() {
        for (name, _) in BUILTIN {
            let mut t = Tokens::default();
            assert!(load(name, Path::new("."), &[], &mut t, &mut Vec::new()).is_ok(), "{name}");
        }
        assert_eq!(BUILTIN.iter().map(|(n, _)| *n).collect::<Vec<_>>(), crate::theme::THEMES);
    }

    #[test]
    fn errors_name_the_place() {
        let dir = std::env::temp_dir().join(format!("mekuru-theme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |n: &str, s: &str| std::fs::write(dir.join(n), s).unwrap();
        let err = |n: &str| match load(n, &dir, &[], &mut Tokens::default(), &mut Vec::new()) {
            Err(e) => e.message,
            Ok(_) => panic!("{n} should fail"),
        };
        write("typo.toml", "[colors]\naccnet = \"#000000\"\n");
        let m = err("typo.toml");
        assert!(m.contains("typo.toml:2:1") && m.contains("accnet"), "{m}");
        write("colour.toml", "[colors]\nbg = \"red\"\n");
        assert!(err("colour.toml").contains("expected a colour"));
        write("a.toml", "base = \"./b.toml\"\n");
        write("b.toml", "base = \"./a.toml\"\n");
        assert!(err("a.toml").contains("loop"));
        assert!(err("./missing.toml").contains("cannot read"));
        assert!(err("nosuch").contains("there is no theme"));
        write("child.toml", "base = \"lab\"\n[colors]\naccent = \"#123456\"\n");
        let mut t = Tokens::default();
        load("child.toml", &dir, &[], &mut t, &mut Vec::new()).ok().unwrap();
        assert!(t.header_band && t.accent == Color::hex("#123456").unwrap());
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        write(
            "sub/more.toml",
            "base = \"dark\"\n[code]\npalette = \"github\"\nkeyword = \"#111111\"\n[fonts]\ntext = \"Hiragino Sans\"\nmono = [\"A\", \"B\"]\nregular = \"f/R.otf\"\n[page]\naspect = \"4:3\"\npaginate = false\n",
        );
        let mut t = Tokens::default();
        let mut files = Vec::new();
        load("./sub/more.toml", &dir, &[], &mut t, &mut files).ok().unwrap();
        let gh = Palette::GitHub.colors();
        assert_eq!(t.code_colors.keyword, Color::hex("#111111").unwrap());
        assert_eq!(t.code_colors.string, gh.string);
        assert_eq!(t.font, vec!["Hiragino Sans".to_string()]);
        assert_eq!(t.font_mono, vec!["A".to_string(), "B".to_string()]);
        assert_eq!(t.font_regular, Some(dir.join("sub/f/R.otf")));
        assert!(t.canvas.w == 960.0 && !t.paginate && t.dark);
        assert_eq!(files, vec![dir.join("sub/more.toml")]);
        write("aspect.toml", "[page]\naspect = \"3:2\"\n");
        assert!(err("aspect.toml").contains("aspect.toml:2:"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
