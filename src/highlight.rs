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
    let push = |out: &mut Vec<Run>, text: &str, color: Color, bold: bool| {
        if text.is_empty() {
            return;
        }
        let style = Style { font: if bold { FontId::MonoBold } else { FontId::Mono }, size, color, bg: None, underline: false, rise: 0.0 };
        if let Some(last) = out.last_mut() {
            if last.style == style {
                last.text.push_str(text);
                return;
            }
        }
        out.push(Run::new(text, style));
    };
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
