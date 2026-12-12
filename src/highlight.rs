//! A deliberately small syntax highlighter (keywords, strings, comments, numbers).
//! A real implementation would be a component; this keeps the demo self-contained.

use crate::base::Color;
use crate::text::{FontId, Run, Style};

const RUST: &[&str] = &["fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "for", "in", "if", "else", "match", "return", "use", "mod", "self", "Self", "const", "static", "unsafe", "loop", "while", "where", "as", "dyn", "move", "ref", "true", "false", "async", "await", "type", "crate", "super"];
const C: &[&str] = &["int", "char", "void", "return", "if", "else", "for", "while", "struct", "typedef", "static", "const", "unsigned", "long", "sizeof", "switch", "case", "break", "include", "define", "uint64_t", "uint32_t"];
const PY: &[&str] = &["def", "class", "return", "if", "elif", "else", "for", "in", "import", "from", "as", "with", "while", "None", "True", "False", "lambda", "yield", "not", "and", "or"];

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Palette {
    Light,
    Dark,
    GitHub,
}

/// The colours of highlighted code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeColors {
    pub keyword: Color,
    pub string: Color,
    pub comment: Color,
    pub number: Color,
    pub type_: Color,
}

impl Palette {
    pub fn colors(self) -> CodeColors {
        let col = |hex: &str| Color::hex(hex).unwrap();
        let (keyword, string, comment, number, type_) = match self {
            Palette::Dark => (col("#d29be0"), col("#9bcf87"), col("#8d939c"), col("#e6b36e"), col("#7db6ec")),
            Palette::GitHub => (col("#cf222e"), col("#0a3069"), col("#59636e"), col("#0550ae"), col("#8250df")),
            Palette::Light => (col("#a626a4"), col("#2c7a2c"), col("#666870"), col("#975400"), col("#24649f")),
        };
        CodeColors { keyword, string, comment, number, type_ }
    }
}

/// Whether a code block's language is mekuru's own notation.
pub fn is_mekuru(lang: Option<&str>) -> bool {
    matches!(lang, Some("mekuru"))
}

/// The lines of a block of mekuru's own notation, coloured by the tokenizer
/// the editors use: a deck's source on a slide reads as it does in an
/// editor. The whole block is read at once, as a deck is, so a line is
/// coloured by what comes before it (a code block, a comment).
pub fn mekuru_lines(lines: &[String], size: f32, fg: Color, colors: &CodeColors) -> Vec<Vec<Run>> {
    use crate::lex::Role;
    let text = lines.join("\n");
    let tokens = crate::lex::tokens(&text);
    let mut at = 0;
    lines
        .iter()
        .map(|line| {
            let (start, end) = (at, at + line.len());
            at = end + 1;
            // A later token may lie inside an earlier one: the innermost wins.
            let mut roles = vec![Role::Plain; line.len()];
            for t in tokens.iter().filter(|t| t.start < end && t.end > start) {
                roles[t.start.max(start) - start..t.end.min(end) - start].fill(t.kind.role());
            }
            let mut out = Vec::new();
            if line.is_empty() {
                push(&mut out, " ", size, fg, false);
            }
            for (i, c) in line.char_indices() {
                let (color, bold) = match roles[i] {
                    Role::Keyword => (colors.keyword, true),
                    Role::Mark | Role::Key => (colors.keyword, false),
                    Role::Type | Role::Tag => (colors.type_, false),
                    Role::AttributeName | Role::Number | Role::Constant => (colors.number, false),
                    Role::String | Role::Code | Role::Math | Role::Link => (colors.string, false),
                    Role::Comment | Role::Operator | Role::Bracket => (colors.comment, false),
                    Role::Heading | Role::Strong => (fg, true),
                    Role::Plain | Role::Emphasis | Role::Strike => (fg, false),
                };
                push(&mut out, &line[i..i + c.len_utf8()], size, color, bold);
            }
            out
        })
        .collect()
}

/// Adds text to the runs, to the last one when it has the same style.
fn push(out: &mut Vec<Run>, text: &str, size: f32, color: Color, bold: bool) {
    if text.is_empty() {
        return;
    }
    let style = Style { font: if bold { FontId::MonoBold } else { FontId::Mono }, size, color, bg: None, underline: false, strike: false, rise: 0.0, link: None };
    if let Some(last) = out.last_mut() {
        if last.style == style {
            last.text.push_str(text);
            return;
        }
    }
    out.push(Run::new(text, style));
}

pub fn runs(lang: Option<&str>, line: &str, size: f32, fg: Color, colors: &CodeColors) -> Vec<Run> {
    let kw: &[&str] = match lang {
        Some("rust" | "rs") => RUST,
        Some("c" | "cpp" | "h") => C,
        Some("python" | "py") => PY,
        _ => &[],
    };
    let comment = match lang {
        Some("python" | "py" | "sh" | "bash" | "nix" | "toml") => "#",
        Some(_) => "//",
        None => "\u{0}",
    };
    let CodeColors { keyword: c_kw, string: c_str, comment: c_com, number: c_num, type_: c_ty } = *colors;
    let mut out: Vec<Run> = Vec::new();
    let push = |out: &mut Vec<Run>, text: &str, color: Color, bold: bool| push(out, text, size, color, bold);
    if line.is_empty() {
        push(&mut out, " ", fg, false);
        return out;
    }
    // Prose-like blocks (Markdown, terminal output) are shown as they are.
    if matches!(lang, None | Some("md" | "markdown" | "text" | "txt" | "plain" | "console" | "output")) {
        push(&mut out, line, fg, false);
        return out;
    }
    let mut i = 0;
    let b = line.as_bytes();
    while i < line.len() {
        let rest = &line[i..];
        if rest.starts_with(comment) {
            push(&mut out, rest, c_com, false);
            break;
        }
        let c = rest.chars().next().unwrap();
        if c == '"' || c == '\'' && lang != Some("rust") {
            let end = rest[1..].find(c).map(|e| e + 2).unwrap_or(rest.len());
            push(&mut out, &rest[..end], c_str, false);
            i += end;
            continue;
        }
        if c.is_ascii_digit() {
            let end = rest.find(|x: char| !(x.is_ascii_alphanumeric() || x == '_' || x == '.')).unwrap_or(rest.len());
            push(&mut out, &rest[..end], c_num, false);
            i += end;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let end = rest.find(|x: char| !(x.is_alphanumeric() || x == '_')).unwrap_or(rest.len());
            let w = &rest[..end];
            if kw.contains(&w) {
                push(&mut out, w, c_kw, true);
            } else if w.chars().next().map_or(false, |x| x.is_ascii_uppercase()) && !kw.is_empty() {
                push(&mut out, w, c_ty, false);
            } else {
                push(&mut out, w, fg, false);
            }
            i += end;
            continue;
        }
        let _ = b;
        push(&mut out, &rest[..c.len_utf8()], fg, false);
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// mekuru's notation is coloured as the editors colour it, and a line by
    /// what comes before it in the block.
    #[test]
    fn mekuru_is_coloured_as_in_an_editor() {
        let c = Palette::GitHub.colors();
        let fg = Color::hex("#000000").unwrap();
        let lines: Vec<String> = ["::: canvas {h=200}", ":: box {#me x=0} 僕", ":::", "", "```rust", "::: not a block", "```"].map(String::from).to_vec();
        let runs = mekuru_lines(&lines, 20.0, fg, &c);
        assert_eq!(runs.len(), lines.len());
        let color = |line: usize, text: &str| runs[line].iter().find(|r| r.text == text).map(|r| r.style.color);
        assert_eq!(color(0, ":::"), Some(c.keyword));
        assert_eq!(color(0, "canvas"), Some(c.type_));
        assert_eq!(color(0, "h"), Some(c.number));
        assert_eq!(color(0, "{"), Some(c.comment));
        assert_eq!(color(1, "::"), Some(c.keyword));
        assert_eq!(color(1, "box"), Some(c.type_));
        assert_eq!(color(1, "#me"), Some(c.type_));
        assert_eq!(color(1, " 僕"), Some(fg), "{:?}", runs[1]);
        assert_eq!(color(3, " "), Some(fg), "an empty line keeps its height");
        assert_eq!(color(5, "::: not a block"), Some(c.string), "inside a code block, all of it is code");
        // Other languages are not read as mekuru.
        assert!(is_mekuru(Some("mekuru")) && !is_mekuru(Some("md")) && !is_mekuru(None));
    }
}
