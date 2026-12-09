//! What can be typed at a place in a deck: for editors.
//!
//! The answer comes from the same tables a build checks a deck against, so
//! what is offered is what is accepted. The text is the editor's (it need
//! not be saved, and is usually half typed), nothing is typeset, and the
//! only plugin code run is a plugin saying what it provides.

use std::path::Path;

use crate::plugin::Plugins;
use crate::project::Project;
use crate::theme::{self, Accepts};

/// What a candidate is, for an editor's icon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A setting in the front matter.
    Key,
    /// A value for a setting or an attribute.
    Value,
    Layout,
    Component,
    /// A component from a plugin.
    Plugin,
    /// `.flag`
    Flag,
    /// `key=`
    Attribute,
    /// A file or folder.
    File,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Key => "key",
            Kind::Value => "value",
            Kind::Layout => "layout",
            Kind::Component => "component",
            Kind::Plugin => "plugin",
            Kind::Flag => "flag",
            Kind::Attribute => "attribute",
            Kind::File => "file",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Completion {
    /// What the list shows, and what the typed text is matched against.
    pub label: String,
    /// What replaces the typed text.
    pub insert: String,
    /// A few words about it; may be empty.
    pub detail: String,
    pub kind: Kind,
}

/// The candidates at a place, all of them: the editor narrows them by what
/// is typed (`text[start..end]`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Completions {
    /// The bytes the chosen candidate replaces: what is typed of it so far,
    /// up to the cursor.
    pub start: usize,
    pub end: usize,
    pub items: Vec<Completion>,
}

/// A few words on what is written at a place.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hover {
    /// The bytes of the word.
    pub start: usize,
    pub end: usize,
    /// The word as it is offered, like `kind=` or `.step`.
    pub label: String,
    pub kind: Kind,
    pub detail: String,
}

/// What koma knows about the word at byte `offset`: the candidate it is,
/// had it been chosen from the list. Nothing in prose, code or math.
pub(crate) fn hover(text: &str, offset: usize, base_dir: &Path, project: &Project, plugins: &mut Plugins) -> Option<Hover> {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let part = |c: char| !c.is_whitespace() && !matches!(c, '{' | '}' | '"' | '(' | ')' | '[' | ']');
    let mut start = text[..offset].rfind(|c: char| !part(c)).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let mut end = text[offset..].find(|c: char| !part(c)).map_or(text.len(), |i| offset + i);
    // `key=value` is two words; so is `key: value`.
    if let Some(eq) = text[start..end].find('=').map(|i| start + i) {
        if offset <= eq { end = eq } else { start = eq + 1 }
    }
    if text[start..end].ends_with(':') && !text[start..end].starts_with(':') {
        end -= 1;
    }
    if start >= end {
        return None;
    }
    let found = complete(text, end, base_dir, project, plugins);
    let word = &text[found.start.max(start).min(end)..end];
    let it = found.items.into_iter().find(|i| i.label == word || i.label.strip_suffix('=') == Some(word))?;
    (it.kind != Kind::File).then(|| Hover { start: end - word.len(), end, label: it.label, kind: it.kind, detail: it.detail })
}

/// A few words on a deck setting.
fn about_setting(key: &str) -> &'static str {
    match key {
        "koma" => "The version of the notation; `1` today.",
        "theme" => "The theme: a built-in name, one found by name, or the path of a theme file.",
        "title" => "The deck's title: the PDF's document title and the HTML's `<title>`.",
        "author" => "Who made it.",
        "date" => "The day of the talk, `YYYY-MM-DD`.",
        "description" => "What the deck is about.",
        "event" => "Where it is given.",
        "draft" => "`true` marks a deck not ready to be published; it looks the same.",
        "breaks" => "`false` joins the lines of a paragraph instead of breaking where the source does.",
        "aspect" => "`16:9` (1280×720) or `4:3` (960×720).",
        "accent" => "The accent colour, `#rrggbb`.",
        "bg" => "The background colour, `#rrggbb`.",
        "fg" => "The text colour, `#rrggbb`.",
        "font-size" => "The size of body text, in px.",
        "paginate" => "`false` hides the page numbers.",
        "font" => "The font family of body text.",
        "font-mono" => "The font family of code.",
        "font-math" => "The font family of formulas.",
        "font-serif" => "The serif font family.",
        "font-regular" => "A font file for body text, relative to the deck.",
        "font-bold" => "A font file for bold text, relative to the deck.",
        _ => "",
    }
}

fn about_layout(name: &str) -> &'static str {
    match name {
        "default" => "Blocks stacked from the top.",
        "title" => "A title slide: centred vertically, a rule over the heading, no page number.",
        "section" => "A section break: one large heading.",
        "two-col" => "Two columns, written as `::: left` and `::: right`.",
        "center" => "Everything centred.",
        _ => "",
    }
}

fn about_component(name: &str) -> &'static str {
    match name {
        "columns" => "Columns side by side, each a `::: col`.",
        "callout" => "A boxed note with a coloured bar: `kind` is note, tip, warn or danger.",
        "canvas" => "A free area `h` px high; `:: box`, `:: text`, `:: arrow` and `:: line` are placed in it.",
        "fit" => "Shrinks what is inside, down to 60%, until the slide holds it.",
        "stack" => "Blocks stacked vertically, `gap` px apart.",
        "col" => "A column of `columns`; `w` is its share of the width.",
        "left" => "The left column of the `two-col` layout.",
        "right" => "The right column of the `two-col` layout.",
        "notes" => "Speaker notes: shown to the presenter, not on the slide.",
        "box" => "A box in a canvas, with text inside.",
        "text" => "Text in a canvas.",
        "arrow" => "An arrow between two canvas elements, `from` and `to` as `#id.side`.",
        "line" => "A line between two canvas elements, `from` and `to` as `#id.side`.",
        _ => "",
    }
}

/// A few words on a flag or key of `owner` (a component, a canvas item,
/// `image`, or nothing in particular).
fn about_attr(owner: &str, name: &str) -> &'static str {
    match (owner, name) {
        (_, "step") => "Shown one step later than what is before it; `step=N` names the step.",
        (_, "nonum") => "No page number on this slide.",
        (_, "bg") => "The slide's background colour, `#rrggbb`.",
        (_, "ratio") => "The widths of the two columns of `two-col`, as `\"a:b\"`.",
        (_, "align") => "`left`, `center` or `right`.",
        (_, "small") => "Smaller text.",
        (_, "muted") => "In the muted colour.",
        (_, "accent") => "In the accent colour.",
        (_, "bold") => "Bold.",
        (_, "mark") => "Highlighted, as with a marker.",
        (_, "color") => "The text colour, `#rrggbb`.",
        (_, "hl") => "The lines to highlight, like `\"2,4-6\"`.",
        (_, "caption") => "The alternative text is shown under the image.",
        ("image", "left") => "Floats at the left; the text runs beside it.",
        ("image", "right") => "Floats at the right; the text runs beside it.",
        (_, "width") if owner == "image" => "The width, in px or `%` of the room.",
        (_, "height") => "The height, in px.",
        (_, "width") => "The stroke's width, in px.",
        (_, "wide") => "The table takes the full width.",
        ("callout", "kind") => "`note` (the default), `tip`, `warn` or `danger`.",
        ("callout", "title") => "The heading; Note, Tip, Warning or Danger when left out.",
        (_, "gap") => "The space between, in px.",
        ("stack", "center") => "Centred horizontally.",
        ("canvas", "h") => "The canvas's height, in px.",
        ("col", "w") => "The column's share of the width.",
        (_, "size") => "The text size, as a factor of body text.",
        (_, "x") => "The horizontal place in the canvas: px, or `\"#id.right + 40\"`.",
        (_, "y") => "The vertical place in the canvas: px, or `\"#id.bottom + 40\"`.",
        (_, "w") => "The width, in px.",
        (_, "h") => "The height, in px.",
        (_, "origin") => "What `x` and `y` point at: `top-left` (the default), `top`, `left` or `center`.",
        (_, "ghost") => "An outline only.",
        (_, "round") => "Rounded corners.",
        (_, "from") => "Where it starts, as `#id.side`.",
        (_, "to") => "Where it ends, as `#id.side`.",
        _ => "",
    }
}

fn item(label: impl Into<String>, insert: impl Into<String>, detail: impl Into<String>, kind: Kind) -> Completion {
    Completion { label: label.into(), insert: insert.into(), detail: detail.into(), kind }
}

fn plain(name: &str, detail: &str, kind: Kind) -> Completion {
    item(name, name, detail, kind)
}

#[derive(PartialEq)]
enum Zone {
    FrontMatter,
    Body,
    Code,
    Math,
}

/// The mark and length of a code fence a line opens or closes.
fn fence(t: &str) -> Option<(char, usize)> {
    let c = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = t.chars().take_while(|&x| x == c).count();
    (n >= 3).then_some((c, n))
}

/// Where the line at `line_start` is: the lines before it decide.
fn zone(text: &str, line_start: usize) -> Zone {
    let mut zone = Zone::Body;
    // A code block ends at a fence of its own mark, at least as long, with
    // nothing after it: a deck may show a shorter fence inside one.
    let mut open: Option<(char, usize)> = None;
    for (n, line) in text[..line_start].lines().enumerate() {
        let t = line.trim();
        zone = match zone {
            Zone::Body if n == 0 && t == "---" => Zone::FrontMatter,
            Zone::FrontMatter if t == "---" => Zone::Body,
            Zone::Body if fence(t).is_some() => {
                open = fence(t);
                Zone::Code
            }
            Zone::Code => match (open, fence(t)) {
                (Some((c, n)), Some((d, m))) if c == d && m >= n && t.trim_start_matches(d).trim().is_empty() => Zone::Body,
                _ => Zone::Code,
            },
            // `$$ … $$` on one line opens and closes.
            Zone::Body if t.starts_with("$$") && !t[2..].contains("$$") => Zone::Math,
            Zone::Math if t.contains("$$") => Zone::Body,
            z => z,
        };
    }
    zone
}

/// What can be typed at byte `offset` of `text`, a deck in `base_dir`.
pub(crate) fn complete(text: &str, offset: usize, base_dir: &Path, project: &Project, plugins: &mut Plugins) -> Completions {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let prefix = &text[line_start..offset];
    let found = |typed: &str, items: Vec<Completion>| Completions { start: offset - typed.len(), end: offset, items };
    // The first line is the front matter's own fence, never a slide.
    if line_start == 0 {
        return Completions::default();
    }
    // Inside a comment nothing is the deck's.
    if text[..offset].rfind("<!--").is_some_and(|open| !text[open..offset].contains("-->")) {
        return Completions::default();
    }
    match zone(text, line_start) {
        Zone::Code | Zone::Math => Completions::default(),
        Zone::FrontMatter => front_matter(text, line_start, prefix, project).map(|(typed, items)| found(typed, items)).unwrap_or_default(),
        Zone::Body => body(prefix, base_dir, plugins).map(|(typed, items)| found(typed, items)).unwrap_or_default(),
    }
}

fn front_matter<'a>(text: &str, line_start: usize, prefix: &'a str, project: &Project) -> Option<(&'a str, Vec<Completion>)> {
    if let Some((key, value)) = prefix.split_once(':') {
        let typed = value.trim_start();
        let items = match key.trim() {
            "theme" => {
                let mut names: Vec<Completion> = theme::THEMES.iter().map(|n| plain(n, "built-in theme", Kind::Value)).collect();
                for (n, p) in crate::theme_file::named_in(&project.theme_dirs) {
                    if !names.iter().any(|c| c.label == n) {
                        names.push(plain(&n, &p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), Kind::Value));
                    }
                }
                names
            }
            "aspect" => ["16:9", "4:3"].iter().map(|v| plain(v, "", Kind::Value)).collect(),
            "paginate" | "draft" | "breaks" => ["true", "false"].iter().map(|v| plain(v, "", Kind::Value)).collect(),
            _ => return None,
        };
        return Some((typed, items));
    }
    if prefix.contains(char::is_whitespace) {
        return None;
    }
    // The settings already written above or below are not offered again.
    let used: Vec<&str> = text.lines().skip(1).take_while(|l| l.trim() != "---").filter(|l| !std::ptr::eq(l.as_ptr(), text[line_start..].as_ptr())).filter_map(|l| l.split_once(':').map(|(k, _)| k.trim())).collect();
    let items = theme::CONFIG_KEYS.iter().filter(|k| !used.contains(k)).map(|k| item(*k, format!("{k}: "), about_setting(k), Kind::Key)).collect();
    Some((prefix, items))
}

fn body<'a>(prefix: &'a str, base_dir: &Path, plugins: &mut Plugins) -> Option<(&'a str, Vec<Completion>)> {
    let t = prefix.trim_start();
    // Inside `code` or $math$ nothing of koma's is typed; a fence's own
    // line is not inside either.
    let fence = t.starts_with("```") || t.starts_with("~~~") || t.starts_with("$$");
    if !fence && (prefix.matches('`').count() % 2 == 1 || prefix.matches('$').count() % 2 == 1) {
        return None;
    }
    if let Some(open) = prefix.rfind('{').filter(|&i| !prefix[i..].contains('}')) {
        return attrs(prefix, open, plugins);
    }
    if let Some(typed) = image_path(prefix) {
        return Some(files(typed, base_dir));
    }
    // `--- layout`: only at the start of a line, with nothing after the name yet.
    if let Some(rest) = prefix.strip_prefix("---") {
        let word = rest.trim_start();
        if rest.len() > word.len() && !word.contains(char::is_whitespace) {
            return Some((word, theme::layouts().map(|(n, _)| plain(n, about_layout(n), Kind::Layout)).collect()));
        }
        return None;
    }
    if let Some(word) = canvas_item(t) {
        if !word.contains(char::is_whitespace) {
            return Some((word, theme::CANVAS_ITEMS.iter().map(|(n, a)| plain(n, &format!("{} `{}`", about_component(n), accepted(*a)), Kind::Component)).collect()));
        }
        return None;
    }
    if t.starts_with(":::") {
        let rest = t.trim_start_matches(':');
        let word = rest.trim_start();
        if rest.len() > word.len() && !word.contains(char::is_whitespace) {
            return Some((word, component_names(plugins)));
        }
    }
    None
}

/// What follows `:: ` on a line of a `canvas` (two colons, not three).
fn canvas_item(t: &str) -> Option<&str> {
    let rest = t.strip_prefix("::").filter(|r| !r.starts_with(':'))?;
    let word = rest.trim_start();
    (rest.len() > word.len()).then_some(word)
}

/// `.flag key=`, as a candidate's few words.
fn accepted((flags, keys): Accepts) -> String {
    flags.iter().map(|f| format!(".{f}")).chain(keys.iter().map(|k| format!("{k}="))).collect::<Vec<_>>().join(" ")
}

fn component_names(plugins: &mut Plugins) -> Vec<Completion> {
    let mut out: Vec<Completion> = theme::components().map(|(n, a)| plain(n, format!("{} `{}`", about_component(n), accepted(a)).trim_end_matches(" ``"), Kind::Component)).collect();
    for n in ["col", "left", "right", "notes"] {
        out.push(plain(n, about_component(n), Kind::Component));
    }
    for (plugin, _) in plugins.available() {
        let provided = plugins.provides(&plugin);
        if provided.is_empty() {
            // Not loadable here: the name is still one that can be typed.
            out.push(plain(&plugin, "A plugin.", Kind::Plugin));
        }
        for info in provided {
            let name = if info.name == plugin { plugin.clone() } else { format!("{plugin}.{}", info.name) };
            let detail = info.flags.iter().map(|f| format!(".{f}")).chain(info.keys.iter().map(|k| format!("{k}="))).collect::<Vec<_>>().join(" ");
            out.push(plain(&name, &format!("From the plugin `{plugin}`. `{detail}`").replace(" ``", ""), Kind::Plugin));
        }
    }
    out
}

/// Inside `{…}` opened at `open`: the flags and keys of what the braces
/// belong to, or the values of the key being given one.
fn attrs<'a>(prefix: &'a str, open: usize, plugins: &mut Plugins) -> Option<(&'a str, Vec<Completion>)> {
    let inner = &prefix[open + 1..];
    // Inside a quoted value the words are the writer's own.
    if inner.matches('"').count() % 2 == 1 {
        return None;
    }
    let typed = inner.rsplit(char::is_whitespace).next().unwrap_or("");
    let t = prefix.trim_start();
    let component = t.starts_with(":::").then(|| t.trim_start_matches(':').trim_start().split(|c: char| c.is_whitespace() || c == '{').next().unwrap_or(""));
    if let Some((key, value)) = typed.split_once('=') {
        let values: &[&str] = match (component, key) {
            (Some("callout"), "kind") => theme::CALLOUT_KINDS,
            (_, "align") => &["left", "center", "right"],
            _ => return None,
        };
        return Some((value, values.iter().map(|v| plain(v, "", Kind::Value)).collect()));
    }
    if typed.starts_with('#') {
        return None;
    }
    let own: Vec<(Vec<String>, Vec<String>)> = {
        let fixed = |(f, k): Accepts| (f.iter().map(|s| s.to_string()).collect(), k.iter().map(|s| s.to_string()).collect());
        let before = prefix[..open].trim_end();
        let item = canvas_item(t).map(|w| w.split(|c: char| c.is_whitespace() || c == '{').next().unwrap_or(""));
        let numbered = t.split_once(['.', ')']).is_some_and(|(n, rest)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with(' '));
        let it = match component {
            _ if item.is_some() => theme::CANVAS_ITEMS.iter().find(|(n, _)| Some(*n) == item).map(|(_, a)| fixed(*a)).unwrap_or_default(),
            Some("col") => fixed(theme::COL_ATTRS),
            Some(name) => match theme::components().find(|(n, _)| *n == name) {
                Some((_, a)) => fixed(a),
                None => {
                    let (plugin, part) = Plugins::split(name);
                    let provided = plugins.provides(plugin);
                    match provided.iter().find(|i| i.name == part).or(if provided.len() == 1 && !name.contains('.') { provided.first() } else { None }) {
                        Some(i) => (i.flags.clone(), i.keys.clone()),
                        None => (vec![], vec![]),
                    }
                }
            },
            None if prefix.starts_with("---") => fixed(theme::SLIDE_ATTRS),
            // `[text]{.mark}`
            None if before.ends_with(']') => fixed(theme::SPAN_ATTRS),
            None if t.starts_with("![") && before.ends_with(')') => fixed(theme::IMAGE_ATTRS),
            None if t.starts_with('#') => fixed(theme::HEADING_ATTRS),
            None if t.starts_with("```") || t.starts_with("~~~") => fixed(theme::CODE_ATTRS),
            None if t.starts_with("$$") => fixed(theme::FORMULA_ATTRS),
            // A table's attributes are on the line after it.
            None if before.is_empty() => fixed(theme::TABLE_ATTRS),
            // List items, table rows and quotes take only the common ones.
            None if numbered || t.starts_with('|') || t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || t.starts_with('>') => (vec![], vec![]),
            None => fixed(theme::PARAGRAPH_ATTRS),
        };
        vec![it]
    };
    let (flags, keys) = &own[0];
    let owner = canvas_item(t).map(|w| w.split(|c: char| c.is_whitespace() || c == '{').next().unwrap_or("")).or(component).unwrap_or(if t.starts_with("![") { "image" } else { "" });
    // What the braces already hold is not offered again.
    let have: Vec<&str> = inner[..inner.len() - typed.len()].split_whitespace().map(|w| w.split('=').next().unwrap_or(w)).collect();
    let mut out = Vec::new();
    for f in flags.iter().map(String::as_str).chain(theme::COMMON_FLAGS.iter().copied()) {
        let label = format!(".{f}");
        if !have.contains(&label.as_str()) && !out.iter().any(|c: &Completion| c.label == label) {
            out.push(plain(&label, about_attr(owner, f), Kind::Flag));
        }
    }
    if !typed.starts_with('.') {
        for k in keys.iter().map(String::as_str).chain(theme::COMMON_KEYS.iter().copied()) {
            let label = format!("{k}=");
            if !have.contains(&k) && !out.iter().any(|c: &Completion| c.label == label) {
                out.push(plain(&label, about_attr(owner, k), Kind::Attribute));
            }
        }
    }
    Some((typed, out))
}

/// The path being typed in `![alt](path`, if the cursor is in one.
fn image_path(prefix: &str) -> Option<&str> {
    let open = prefix.rfind("](")?;
    let typed = &prefix[open + 2..];
    (prefix[..open].contains("![") && !typed.contains(')') && !typed.contains(char::is_whitespace)).then_some(typed)
}

const IMAGES: &[&str] = &["svg", "png", "jpg", "jpeg", "gif", "webp"];

/// The images and folders where the path typed so far points, in the deck's
/// folder; only the last part of the path is replaced.
fn files<'a>(typed: &'a str, base_dir: &Path) -> (&'a str, Vec<Completion>) {
    let (dir, name) = typed.rsplit_once('/').map_or(("", typed), |(d, n)| (d, n));
    // A path stays inside the deck's folder, as a build requires.
    if dir.split('/').any(|p| p == "..") || dir.starts_with('/') {
        return (name, vec![]);
    }
    let mut out: Vec<Completion> = std::fs::read_dir(base_dir.join(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let file = path.file_name()?.to_string_lossy().to_string();
            if file.starts_with('.') {
                return None;
            }
            if path.is_dir() {
                return Some(item(format!("{file}/"), format!("{file}/"), "folder", Kind::File));
            }
            let ext = path.extension()?.to_string_lossy().to_lowercase();
            IMAGES.contains(&ext.as_str()).then(|| plain(&file, "", Kind::File))
        })
        .collect();
    out.sort_by(|a, b| a.label.cmp(&b.label));
    (name, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Completes at the `|` in `text`.
    fn at(text: &str) -> (String, Vec<String>) {
        at_in(text, Path::new("."), &Project::default())
    }

    fn at_in(text: &str, dir: &Path, project: &Project) -> (String, Vec<String>) {
        let offset = text.find('|').expect("a `|` marks the cursor");
        let text = text.replacen('|', "", 1);
        let mut plugins = Plugins::new(project.plugins.clone(), project.plugin_dirs.clone());
        let c = complete(&text, offset, dir, project, &mut plugins);
        (text[c.start..c.end].to_string(), c.items.into_iter().map(|i| i.label).collect())
    }

    const HEAD: &str = "---\nkoma: 1\n---\n\n";

    /// A code block that shows a fence ends at its own, longer one: what
    /// follows is the deck again, and inside it nothing is offered.
    #[test]
    fn a_fence_shown_in_code_does_not_end_the_block() {
        let shown = format!("{HEAD}````md\n```rust\nfn main() {{}}\n```\n");
        assert!(at(&format!("{shown}::: c|")).1.is_empty());
        let (typed, items) = at(&format!("{shown}````\n\n::: c|"));
        assert_eq!(typed, "c");
        assert!(items.contains(&"callout".to_string()), "{items:?}");
    }

    #[test]
    fn layouts_after_a_separator() {
        let (typed, items) = at(&format!("{HEAD}--- t|"));
        assert_eq!(typed, "t");
        assert_eq!(items, ["default", "title", "section", "two-col", "center"]);
        assert_eq!(at(&format!("{HEAD}--- |")).1.len(), 5);
        // A separator alone, or a name already followed by something, asks for nothing.
        assert!(at(&format!("{HEAD}---|")).1.is_empty());
        assert!(at(&format!("{HEAD}--- title |")).1.is_empty());
    }

    #[test]
    fn components_after_colons() {
        let (typed, items) = at(&format!("{HEAD}## 見出し\n\n::: c|"));
        assert_eq!(typed, "c");
        for name in ["columns", "callout", "canvas", "fit", "stack", "col", "notes", "left", "right"] {
            assert!(items.iter().any(|i| i == name), "{name} in {items:?}");
        }
        assert!(at(&format!("{HEAD}:::|")).1.is_empty(), "no name is started yet");
        assert_eq!(at(&format!("{HEAD}  :::: st|")).0, "st", "nested and indented");
    }

    #[test]
    fn attributes_of_what_the_braces_belong_to() {
        let (typed, items) = at(&format!("{HEAD}::: callout {{k|"));
        assert_eq!(typed, "k");
        assert_eq!(items, [".step", "kind=", "title=", "step="]);
        assert_eq!(at(&format!("{HEAD}::: callout {{kind=tip |")).1, [".step", "title=", "step="], "what is there is not offered again");
        assert_eq!(at(&format!("{HEAD}::: callout {{kind=|")).1, ["note", "tip", "warn", "danger"]);
        assert_eq!(at(&format!("{HEAD}::: stack {{.|")).1, [".center", ".step"], "a dot asks for flags");
        assert_eq!(at(&format!("{HEAD}--- title {{|")).1, [".nonum", ".step", "bg=", "ratio=", "step="]);
        assert_eq!(at(&format!("{HEAD}![図](a.svg){{|")).1, [".caption", ".left", ".right", ".step", "width=", "height=", "step="]);
        assert_eq!(at(&format!("{HEAD}日本語の[強調]{{.m|")).1, [".mark", ".accent", ".muted", ".bold", ".step"]);
        assert_eq!(at(&format!("{HEAD}段落の終わり {{|")).1, [".muted", ".small", ".step", "align=", "size=", "step="]);
        assert_eq!(at(&format!("{HEAD}## 見出し {{align=|")).1, ["left", "center", "right"]);
        assert!(at(&format!("{HEAD}## 見出し {{#to|")).1.is_empty(), "an id is the writer's own");
        assert_eq!(at(&format!("{HEAD}```rust {{|")).1, [".step", "hl=", "size=", "step="]);
        assert_eq!(at(&format!("{HEAD}~~~ {{h|")).1, [".step", "hl=", "size=", "step="]);
        assert!(at(&format!("{HEAD}::: callout {{title=\"My |")).1.is_empty(), "inside a quoted value");
        assert!(at(&format!("{HEAD}:: box {{x=\"#src.right + |")).1.is_empty());
        assert_eq!(at(&format!("{HEAD}::: callout {{title=\"My title\" |")).1, [".step", "kind=", "step="]);
        assert_eq!(at(&format!("{HEAD}- 項目 {{|")).1, [".step", "step="]);
        assert_eq!(at(&format!("{HEAD}12. 項目 {{|")).1, [".step", "step="]);
        // Inside a canvas.
        assert_eq!(at(&format!("{HEAD}::: canvas {{h=360}}\n:: |")).1, ["box", "text", "arrow", "line"]);
        assert_eq!(at(&format!("{HEAD}:: box {{#a x=0 |")).1, [".accent", ".muted", ".ghost", ".round", ".step", "y=", "w=", "h=", "origin=", "size=", "step="]);
        assert_eq!(at(&format!("{HEAD}:: arrow {{f|")).1, [".accent", ".muted", ".step", "from=", "to=", "width=", "step="]);
        assert!(at(&format!("{HEAD}閉じた {{.small}} |")).1.is_empty());
    }

    #[test]
    fn front_matter_keys_and_values() {
        let (typed, items) = at("---\nkoma: 1\nth|\n---\n");
        assert_eq!(typed, "th");
        assert!(items.iter().any(|i| i == "theme") && items.iter().any(|i| i == "aspect"));
        assert!(!items.iter().any(|i| i == "koma"), "already written");
        let (typed, items) = at("---\nkoma: 1\ntheme: la|\n---\n");
        assert_eq!(typed, "la");
        assert_eq!(items, theme::THEMES);
        assert_eq!(at("---\naspect: |\n---\n").1, ["16:9", "4:3"]);
        assert!(at("---\ntitle: こん|\n---\n").1.is_empty());
        // The first line is the front matter's own fence, not a slide.
        assert!(at("--- |\n").1.is_empty());
        assert!(at("|").1.is_empty());
    }

    #[test]
    fn nothing_in_code_or_math() {
        assert!(at(&format!("{HEAD}```md\n::: c|\n```\n")).1.is_empty());
        assert!(at(&format!("{HEAD}$$\n\\frac{{a|\n$$\n")).1.is_empty());
        assert!(at(&format!("{HEAD}式 $x^{{2|")).1.is_empty());
        assert!(at(&format!("{HEAD}コード `{{|")).1.is_empty());
        // After a closed fence the deck goes on.
        assert_eq!(at(&format!("{HEAD}```\ncode\n```\n\n--- |")).1.len(), 5);
        assert_eq!(at(&format!("{HEAD}$$ a $$\n\n--- |")).1.len(), 5);
    }

    #[test]
    fn the_range_is_in_bytes_after_japanese() {
        let text = format!("{HEAD}## 日本語の見出し\n\n::: ca");
        let mut plugins = Plugins::new(vec![], vec![]);
        let c = complete(&text, text.len(), Path::new("."), &Project::default(), &mut plugins);
        assert_eq!(&text[c.start..c.end], "ca");
        // An offset inside a character is moved back to its start.
        let text = format!("{HEAD}あ");
        let c = complete(&text, text.len() - 1, Path::new("."), &Project::default(), &mut plugins);
        assert!(c.items.is_empty());
    }

    #[test]
    fn image_paths_from_the_deck_folder() {
        let dir = std::env::temp_dir().join(format!("koma-complete-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("figs")).unwrap();
        std::fs::write(dir.join("figs/a.svg"), "").unwrap();
        std::fs::write(dir.join("figs/notes.txt"), "").unwrap();
        std::fs::write(dir.join("b.png"), "").unwrap();
        let p = Project::default();
        assert_eq!(at_in(&format!("{HEAD}![図](|"), &dir, &p).1, ["b.png", "figs/"]);
        let (typed, items) = at_in(&format!("{HEAD}![図](figs/a|"), &dir, &p);
        assert_eq!((typed.as_str(), items), ("a", vec!["a.svg".to_string()]));
        assert!(at_in(&format!("{HEAD}![図](../|"), &dir, &p).1.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(feature = "plugins")]
    #[test]
    fn plugins_with_what_they_provide() {
        let root = std::env::temp_dir().join(format!("koma-complete-plugins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("plugins")).unwrap();
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        for f in ["qr.wasm", "chart.wasm"] {
            std::fs::copy(examples.join(f), root.join("plugins").join(f)).unwrap();
        }
        std::fs::write(root.join("koma.toml"), "[paths]\nplugins = [\"plugins\"]\n").unwrap();
        let project = crate::project::load(&root, &crate::Search::default()).unwrap();
        let (_, items) = at_in(&format!("{HEAD}::: ch|"), &root, &project);
        assert!(items.iter().any(|i| i == "qr"), "{items:?}");
        assert!(items.iter().any(|i| i == "chart.bar"), "{items:?}");
        let (_, keys) = at_in(&format!("{HEAD}::: chart.bar {{|"), &root, &project);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(keys.iter().any(|k| k == "data="), "{keys:?}");
    }

    /// Hovers at the `|` in `text`.
    fn hover_at(text: &str) -> Option<(String, String, String)> {
        let offset = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        let mut plugins = Plugins::new(vec![], vec![]);
        hover(&text, offset, Path::new("."), &Project::default(), &mut plugins).map(|h| (text[h.start..h.end].to_string(), h.label, h.detail))
    }

    #[test]
    fn hover_says_what_a_word_is() {
        let (word, label, detail) = hover_at(&format!("{HEAD}::: call|out {{kind=tip}}\n")).unwrap();
        assert_eq!((word.as_str(), label.as_str()), ("callout", "callout"));
        assert!(detail.contains("kind="), "{detail}");
        let (word, label, detail) = hover_at(&format!("{HEAD}::: callout {{ki|nd=tip title=\"あ\"}}\n")).unwrap();
        assert_eq!((word.as_str(), label.as_str()), ("kind", "kind="));
        assert!(detail.contains("danger"));
        assert_eq!(hover_at(&format!("{HEAD}::: callout {{kind=ti|p}}\n")).unwrap().0, "tip");
        assert_eq!(hover_at(&format!("{HEAD}- 日本語の項目 {{.st|ep}}\n")).unwrap().1, ".step");
        assert_eq!(hover_at(&format!("{HEAD}--- two-|col {{ratio=\"3:2\"}}\n")).unwrap().1, "two-col");
        assert_eq!(hover_at(&format!("{HEAD}--- two-col {{rat|io=\"3:2\"}}\n")).unwrap().1, "ratio=");
        assert_eq!(hover_at("---\nkoma: 1\npagi|nate: false\n---\n").unwrap().1, "paginate");
        assert_eq!(hover_at(&format!("{HEAD}:: box {{#a x=0 .gho|st}}\n")).unwrap().2, "An outline only.");
        // Nothing for prose, an unknown word, or code.
        assert!(hover_at(&format!("{HEAD}ふつうの文 call|out\n")).is_none());
        assert!(hover_at(&format!("{HEAD}::: nothing|such\n")).is_none());
        assert!(hover_at(&format!("{HEAD}```\n::: call|out\n```\n")).is_none());
        assert!(hover_at(&format!("{HEAD}|\n")).is_none());
    }

    /// Every name offered has a few words on it.
    #[test]
    fn everything_built_in_is_described() {
        for k in theme::CONFIG_KEYS {
            assert!(!about_setting(k).is_empty(), "{k}");
        }
        for (n, _) in theme::layouts() {
            assert!(!about_layout(n).is_empty(), "{n}");
        }
        for (n, (flags, keys)) in theme::components().chain(theme::CANVAS_ITEMS.iter().copied()).chain([("col", theme::COL_ATTRS), ("image", theme::IMAGE_ATTRS), ("", theme::SLIDE_ATTRS), ("", theme::PARAGRAPH_ATTRS), ("", theme::CODE_ATTRS), ("", theme::TABLE_ATTRS), ("", theme::SPAN_ATTRS)]) {
            assert!(n.is_empty() || n == "image" || !about_component(n).is_empty(), "{n}");
            for a in flags.iter().chain(keys) {
                assert!(!about_attr(n, a).is_empty(), "{n} {a}");
            }
        }
    }
}
