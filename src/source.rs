//! Source files, spans and diagnostics.
//!
//! Every stage of the pipeline keeps spans, so a problem found during layout
//! can still be reported against the line the author wrote.

use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span { start, end }
    }
}

pub struct SourceFile {
    pub name: String,
    pub text: String,
    line_starts: Vec<usize>,
}

impl SourceFile {
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> SourceFile {
        let text = text.into();
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        SourceFile { name: name.into(), text, line_starts }
    }

    /// Zero-based line index of a byte offset.
    pub fn line_of(&self, off: usize) -> usize {
        match self.line_starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }

    pub fn line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line];
        let end = self.line_starts.get(line + 1).copied().unwrap_or(self.text.len());
        self.text[start..end].trim_end_matches(['\n', '\r'])
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts[line]
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub severity: Severity,
    pub span: Option<Span>,
    pub message: String,
    pub hint: Option<String>,
}

impl Diag {
    pub fn hint(&mut self, hint: impl Into<String>) -> &mut Diag {
        self.hint = Some(hint.into());
        self
    }
}

#[derive(Default)]
pub struct Diags {
    pub list: Vec<Diag>,
    scratch: Option<Diag>,
}

impl Diags {
    fn push(&mut self, severity: Severity, span: Option<Span>, message: String) -> &mut Diag {
        // The same slide is rendered once per step, so identical diagnostics
        // are expected; keep the first one only.
        if let Some(i) = self
            .list
            .iter()
            .position(|d| d.severity == severity && d.span == span && d.message == message)
        {
            // Hand back a throwaway so a chained `.hint()` does not clobber anything.
            self.scratch = Some(self.list[i].clone());
            return self.scratch.as_mut().unwrap();
        }
        self.list.push(Diag { severity, span, message, hint: None });
        self.list.last_mut().unwrap()
    }

    pub fn error(&mut self, span: impl Into<Option<Span>>, message: impl Into<String>) -> &mut Diag {
        self.push(Severity::Error, span.into(), message.into())
    }

    pub fn warn(&mut self, span: impl Into<Option<Span>>, message: impl Into<String>) -> &mut Diag {
        self.push(Severity::Warning, span.into(), message.into())
    }

    pub fn note(&mut self, span: impl Into<Option<Span>>, message: impl Into<String>) -> &mut Diag {
        self.push(Severity::Note, span.into(), message.into())
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.list.iter().filter(|d| d.severity == severity).count()
    }

    pub fn has_errors(&self) -> bool {
        self.count(Severity::Error) > 0
    }

    pub fn render(&self, src: &SourceFile, color: bool) -> String {
        let mut out = String::new();
        let mut list: Vec<&Diag> = self.list.iter().collect();
        list.sort_by_key(|d| (d.span.map(|s| s.start).unwrap_or(usize::MAX), d.severity as u8));
        for d in list {
            let (label, code) = match d.severity {
                Severity::Error => ("error", "31"),
                Severity::Warning => ("warning", "33"),
                Severity::Note => ("note", "36"),
            };
            let paint = |s: &str, c: &str| {
                if color { format!("\x1b[1;{c}m{s}\x1b[0m") } else { s.to_string() }
            };
            out.push_str(&format!("{}: {}\n", paint(label, code), d.message));
            if let Some(span) = d.span {
                let line = src.line_of(span.start.min(src.text.len()));
                let text = src.line_text(line);
                let ls = src.line_start(line);
                let s = span.start.saturating_sub(ls).min(text.len());
                let e = span.end.saturating_sub(ls).clamp(s, text.len());
                let (s, e) = (floor_boundary(text, s), floor_boundary(text, e));
                let col = text[..s].chars().count() + 1;
                let num = (line + 1).to_string();
                let pad = " ".repeat(num.len());
                out.push_str(&format!("{pad}--> {}:{}:{}\n", src.name, line + 1, col));
                out.push_str(&format!("{pad} |\n{num} | {text}\n"));
                let lead = UnicodeWidthStr::width(&text[..s]);
                let width = UnicodeWidthStr::width(&text[s..e]).max(1);
                out.push_str(&format!("{pad} | {}{}\n", " ".repeat(lead), paint(&"^".repeat(width), code)));
                if let Some(h) = &d.hint {
                    out.push_str(&format!("{pad} = hint: {h}\n"));
                }
            } else if let Some(h) = &d.hint {
                out.push_str(&format!("  = hint: {h}\n"));
            }
            out.push('\n');
        }
        out
    }
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Closest candidate by edit distance, for "did you mean" hints.
pub fn closest<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let mut best: Option<(usize, &str)> = None;
    for &c in candidates {
        let d = edit_distance(name, c);
        if d <= (name.chars().count().max(c.chars().count()) / 2).max(1) && best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, c));
        }
    }
    best.map(|(_, c)| c)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            // transposition, so `setp` is one edit from `step`
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(prev[j - 1].saturating_sub(0)).min(cost + prev[j - 1]);
            }
            cur.push(v);
        }
        prev = cur;
    }
    prev[b.len()]
}

pub fn hint_for(name: &str, candidates: &[&str]) -> String {
    match closest(name, candidates) {
        Some(c) => format!("did you mean `{c}`? (available: {})", candidates.join(", ")),
        None => format!("available: {}", candidates.join(", ")),
    }
}
