//! The LaTeX math subset mekuru reads, into a small tree.

use super::symbols::{self, Class, Variant};
use crate::base::Color;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Display = 0,
    Text = 1,
    Script = 2,
    ScriptScript = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFont {
    Regular,
    Bold,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrayKind {
    /// matrix-like: centred columns, or as given by `array`.
    Matrix,
    /// `cases`: left-aligned value and condition.
    Cases,
    /// `aligned`: columns alternate right and left, no gap inside a pair.
    Aligned,
    /// `gathered`: one centred column.
    Gathered,
}

#[derive(Clone, Debug)]
pub enum Node {
    Sym { ch: char, class: Class, var: Variant },
    Text { text: String, font: TextFont },
    /// A large operator (`big`: a glyph such as ∑) or a named one (lim, sin).
    Op { text: String, big: bool, display_limits: bool, limits: Option<bool> },
    Group(Vec<Node>),
    Classed(Class, Vec<Node>),
    Scripts { base: Box<Node>, sup: Option<Vec<Node>>, sub: Option<Vec<Node>> },
    Frac { num: Vec<Node>, den: Vec<Node>, rule: bool, level: Option<Level>, delims: Option<(char, char)> },
    Sqrt { index: Option<Vec<Node>>, body: Vec<Node> },
    /// `\left ... \middle ... \right`: `parts` has one more entry than `middles`.
    Delimited { left: Option<char>, right: Option<char>, parts: Vec<Vec<Node>>, middles: Vec<Option<char>> },
    Big { ch: Option<char>, size: u8, class: Class },
    Accent { ch: char, stretch: bool, body: Vec<Node> },
    Bar { over: bool, body: Vec<Node> },
    Brace { over: bool, body: Vec<Node> },
    Stack { base: Vec<Node>, over: Option<Vec<Node>>, under: Option<Vec<Node>>, class: Option<Class> },
    XArrow { ch: char, over: Vec<Node>, under: Option<Vec<Node>> },
    /// Horizontal space in mu (1/18 em).
    Space(f32),
    Style(Level),
    Color(Color, Vec<Node>),
    SetColor(Color),
    Array { kind: ArrayKind, aligns: Vec<char>, rows: Vec<Vec<Vec<Node>>>, delims: (Option<char>, Option<char>) },
}

#[derive(Debug, Clone)]
pub struct Error {
    pub msg: String,
    /// Byte range in the math source.
    pub at: Range<usize>,
}

pub fn parse(src: &str) -> Result<Vec<Node>, Error> {
    let mut p = P { s: src, pos: 0, var: Variant::Default, in_opt: false };
    let (rows, _) = p.cells(None)?;
    if rows.len() == 1 && rows[0].len() == 1 {
        return Ok(rows.into_iter().next().unwrap().into_iter().next().unwrap());
    }
    let kind = if rows.iter().any(|r| r.len() > 1) { ArrayKind::Aligned } else { ArrayKind::Gathered };
    Ok(vec![Node::Array { kind, aligns: vec![], rows, delims: (None, None) }])
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok<'a> {
    Char(char),
    Cmd(&'a str),
    Open,
    Close,
    Sup,
    Sub,
    Prime,
    Amp,
    Tilde,
    End,
}

struct P<'a> {
    s: &'a str,
    pos: usize,
    var: Variant,
    /// Inside `[...]`: `]` ends the list.
    in_opt: bool,
}

fn err<T>(msg: impl Into<String>, at: Range<usize>) -> Result<T, Error> {
    Err(Error { msg: msg.into(), at })
}

const DELIM_NAMES: &[(&str, char)] = &[
    ("{", '{'),
    ("}", '}'),
    ("lbrace", '{'),
    ("rbrace", '}'),
    ("langle", '⟨'),
    ("rangle", '⟩'),
    ("lfloor", '⌊'),
    ("rfloor", '⌋'),
    ("lceil", '⌈'),
    ("rceil", '⌉'),
    ("lbrack", '['),
    ("rbrack", ']'),
    ("vert", '|'),
    ("lvert", '|'),
    ("rvert", '|'),
    ("|", '‖'),
    ("Vert", '‖'),
    ("lVert", '‖'),
    ("rVert", '‖'),
    ("uparrow", '↑'),
    ("downarrow", '↓'),
    ("updownarrow", '↕'),
    ("Uparrow", '⇑'),
    ("Downarrow", '⇓'),
    ("Updownarrow", '⇕'),
    ("backslash", '∖'),
];

impl<'a> P<'a> {
    fn skip_ws(&mut self) {
        loop {
            let rest = &self.s[self.pos..];
            let t = rest.trim_start();
            self.pos += rest.len() - t.len();
            if t.starts_with('%') {
                self.pos += t.find('\n').unwrap_or(t.len());
            } else {
                break;
            }
        }
    }

    /// Next token and its byte range, without consuming it.
    fn peek(&mut self) -> (Tok<'a>, Range<usize>) {
        self.skip_ws();
        let start = self.pos;
        let rest = &self.s[start..];
        let Some(c) = rest.chars().next() else { return (Tok::End, start..start) };
        let one = start..start + c.len_utf8();
        let tok = match c {
            '\\' => {
                let after = &rest[1..];
                let n = after.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
                if n > 0 {
                    return (Tok::Cmd(&after[..n]), start..start + 1 + n);
                }
                match after.chars().next() {
                    Some(d) => return (Tok::Cmd(&after[..d.len_utf8()]), start..start + 1 + d.len_utf8()),
                    None => return (Tok::Char('\\'), one),
                }
            }
            '{' => Tok::Open,
            '}' => Tok::Close,
            '^' => Tok::Sup,
            '_' => Tok::Sub,
            '\'' => Tok::Prime,
            '&' => Tok::Amp,
            '~' => Tok::Tilde,
            c => Tok::Char(c),
        };
        (tok, one)
    }

    fn next(&mut self) -> (Tok<'a>, Range<usize>) {
        let (t, r) = self.peek();
        self.pos = r.end;
        (t, r)
    }

    fn ends_list(&self, t: Tok) -> bool {
        match t {
            Tok::End | Tok::Close | Tok::Amp => true,
            Tok::Cmd(c) => matches!(c, "\\" | "cr" | "right" | "middle" | "end"),
            Tok::Char(']') => self.in_opt,
            _ => false,
        }
    }

    fn list(&mut self) -> Result<Vec<Node>, Error> {
        let mut out: Vec<Node> = Vec::new();
        loop {
            let (t, r) = self.peek();
            if self.ends_list(t) {
                return Ok(out);
            }
            match t {
                Tok::Sup | Tok::Sub => {
                    self.next();
                    let arg = self.arg(r.clone())?;
                    let last = out.pop().unwrap_or(Node::Group(vec![]));
                    let (base, mut sup, mut sub) = match last {
                        Node::Scripts { base, sup, sub } => (base, sup, sub),
                        other => (Box::new(other), None, None),
                    };
                    let slot = if t == Tok::Sup { &mut sup } else { &mut sub };
                    if slot.is_some() {
                        return err(if t == Tok::Sup { "double superscript" } else { "double subscript" }, r).map_err(|e| Error { msg: format!("{}; group with braces, like `{{x^a}}^b`", e.msg), ..e });
                    }
                    *slot = Some(arg);
                    out.push(Node::Scripts { base, sup, sub });
                }
                Tok::Prime => {
                    let mut n = 0;
                    while self.peek().0 == Tok::Prime {
                        self.next();
                        n += 1;
                    }
                    let ch = match n {
                        1 => '′',
                        2 => '″',
                        3 => '‴',
                        _ => '⁗',
                    };
                    // Unicode math fonts draw primes already raised.
                    out.push(Node::Sym { ch, class: Class::Ord, var: Variant::Upright });
                }
                Tok::Cmd(c @ ("limits" | "nolimits")) => {
                    self.next();
                    match out.last_mut() {
                        Some(Node::Op { limits, .. }) => *limits = Some(c == "limits"),
                        Some(Node::Classed(Class::Op, _)) => {}
                        _ => return err(format!("`\\{c}` must follow an operator such as `\\sum`"), r),
                    }
                }
                _ => {
                    let n = self.atom()?;
                    out.push(n);
                }
            }
        }
    }

    /// `{...}` or a single token, for the argument of a command or script.
    fn arg(&mut self, owner: Range<usize>) -> Result<Vec<Node>, Error> {
        let (t, r) = self.peek();
        match t {
            Tok::Open => {
                self.next();
                let inner = self.list()?;
                self.expect_close(r)?;
                Ok(inner)
            }
            Tok::End => err("missing argument", owner),
            t if self.ends_list(t) || matches!(t, Tok::Sup | Tok::Sub) => err("missing argument", r),
            _ => Ok(vec![self.atom()?]),
        }
    }

    fn expect_close(&mut self, open: Range<usize>) -> Result<(), Error> {
        let (t, r) = self.peek();
        if t == Tok::Close {
            self.next();
            return Ok(());
        }
        match t {
            Tok::Cmd("right") => err("`\\right` without a matching `\\left` in this group", r),
            Tok::Amp => err("`&` is only allowed inside an environment such as `aligned` or `matrix`", r),
            _ => err("`{` is never closed", open),
        }
    }

    /// Raw text of a `{...}` argument (for `\text`, names and colours).
    fn raw_arg(&mut self, owner: Range<usize>) -> Result<(String, Range<usize>), Error> {
        self.skip_ws();
        let start = self.pos;
        let rest = &self.s[start..];
        if !rest.starts_with('{') {
            return match rest.chars().next() {
                Some(c) if c != '}' => {
                    self.pos += c.len_utf8();
                    Ok((c.to_string(), start..self.pos))
                }
                _ => err("missing argument", owner),
            };
        }
        let mut depth = 0;
        let mut esc = false;
        for (i, c) in rest.char_indices() {
            if esc {
                esc = false;
                continue;
            }
            match c {
                '\\' => esc = true,
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        self.pos = start + i + 1;
                        return Ok((rest[1..i].to_string(), start + 1..start + i));
                    }
                }
                _ => {}
            }
        }
        err("`{` is never closed", start..start + 1)
    }

    fn name_arg(&mut self, owner: Range<usize>) -> Result<(String, Range<usize>), Error> {
        let (s, r) = self.raw_arg(owner)?;
        Ok((s.trim().to_string(), r))
    }

    fn delim(&mut self, owner: Range<usize>) -> Result<Option<char>, Error> {
        let (t, r) = self.next();
        let c = match t {
            Tok::Char('.') => return Ok(None),
            Tok::Char('<') => '⟨',
            Tok::Char('>') => '⟩',
            Tok::Char(c @ ('(' | ')' | '[' | ']' | '|' | '/' | '⟨' | '⟩' | '‖' | '⌊' | '⌋' | '⌈' | '⌉' | '↑' | '↓')) => c,
            Tok::Cmd(name) => match DELIM_NAMES.iter().find(|(n, _)| *n == name) {
                Some(&(_, c)) => c,
                None => return err(format!("`\\{name}` is not a delimiter"), r),
            },
            Tok::End => return err("missing delimiter", owner),
            _ => return err("not a delimiter; use one of ( ) [ ] \\{ \\} | \\| \\langle \\rangle or `.` for none", r),
        };
        Ok(Some(c))
    }

    fn sym(&self, ch: char, class: Class) -> Node {
        Node::Sym { ch, class, var: self.var }
    }

    fn atom(&mut self) -> Result<Node, Error> {
        let (t, r) = self.next();
        match t {
            Tok::Open => {
                let inner = self.list()?;
                self.expect_close(r)?;
                Ok(Node::Group(inner))
            }
            Tok::Tilde => Ok(Node::Space(6.0)),
            Tok::Char(c) => Ok(match c {
                '-' => self.sym('−', Class::Bin),
                '*' => self.sym('∗', Class::Bin),
                c => self.sym(c, symbols::char_class(c)),
            }),
            Tok::Cmd(name) => self.command(name, r),
            Tok::Close => err("unmatched `}`", r),
            Tok::Amp => err("`&` is only allowed inside an environment such as `aligned` or `matrix`", r),
            Tok::Sup | Tok::Sub | Tok::Prime | Tok::End => err("unexpected token", r),
        }
    }

    fn with_variant(&mut self, v: Variant, owner: Range<usize>) -> Result<Vec<Node>, Error> {
        let saved = self.var;
        self.var = v;
        let r = self.arg(owner);
        self.var = saved;
        r
    }

    fn command(&mut self, name: &'a str, r: Range<usize>) -> Result<Node, Error> {
        if let Some((ch, class)) = symbols::symbol(name) {
            // Bold Greek and the like follow the surrounding alphabet.
            return Ok(self.sym(ch, class));
        }
        if let Some((ch, display_limits)) = symbols::big_operator(name) {
            return Ok(Node::Op { text: ch.to_string(), big: true, display_limits, limits: None });
        }
        if let Some((text, display_limits)) = symbols::named_operator(name) {
            return Ok(Node::Op { text: text.to_string(), big: false, display_limits, limits: None });
        }
        if let Some((ch, stretch)) = symbols::accent(name) {
            let body = self.arg(r)?;
            return Ok(Node::Accent { ch, stretch, body });
        }
        let space = match name {
            "," | "thinspace" => Some(3.0),
            ":" | ">" | "medspace" => Some(4.0),
            ";" | "thickspace" => Some(5.0),
            "!" | "negthinspace" => Some(-3.0),
            "negmedspace" => Some(-4.0),
            "negthickspace" => Some(-5.0),
            " " => Some(6.0),
            "enspace" => Some(9.0),
            "quad" => Some(18.0),
            "qquad" => Some(36.0),
            _ => None,
        };
        if let Some(mu) = space {
            return Ok(Node::Space(mu));
        }
        let variant = match name {
            "mathrm" | "mathup" | "rm" => Some(Variant::Upright),
            "mathbf" | "bf" => Some(Variant::Bold),
            "mathit" | "it" => Some(Variant::Italic),
            "boldsymbol" | "bm" | "mathbfit" => Some(Variant::BoldItalic),
            "mathbb" => Some(Variant::DoubleStruck),
            "mathcal" | "mathscr" => Some(Variant::Script),
            "mathfrak" => Some(Variant::Fraktur),
            "mathsf" => Some(Variant::Sans),
            "mathbfsf" | "mathsfbf" => Some(Variant::SansBold),
            "mathtt" => Some(Variant::Mono),
            _ => None,
        };
        if let Some(v) = variant {
            return Ok(Node::Group(self.with_variant(v, r)?));
        }
        let class = match name {
            "mathord" => Some(Class::Ord),
            "mathop" => Some(Class::Op),
            "mathbin" => Some(Class::Bin),
            "mathrel" => Some(Class::Rel),
            "mathopen" => Some(Class::Open),
            "mathclose" => Some(Class::Close),
            "mathpunct" => Some(Class::Punct),
            "mathinner" => Some(Class::Inner),
            _ => None,
        };
        if let Some(c) = class {
            return Ok(Node::Classed(c, self.arg(r)?));
        }
        let big = match name {
            "big" | "bigl" | "bigr" | "bigm" => Some(1),
            "Big" | "Bigl" | "Bigr" | "Bigm" => Some(2),
            "bigg" | "biggl" | "biggr" | "biggm" => Some(3),
            "Bigg" | "Biggl" | "Biggr" | "Biggm" => Some(4),
            _ => None,
        };
        if let Some(size) = big {
            let ch = self.delim(r)?;
            let class = match name.as_bytes()[name.len() - 1] {
                b'l' => Class::Open,
                b'r' => Class::Close,
                b'm' => Class::Rel,
                _ => ch.map_or(Class::Ord, symbols::char_class),
            };
            return Ok(Node::Big { ch, size, class });
        }
        let level = match name {
            "displaystyle" => Some(Level::Display),
            "textstyle" => Some(Level::Text),
            "scriptstyle" => Some(Level::Script),
            "scriptscriptstyle" => Some(Level::ScriptScript),
            _ => None,
        };
        if let Some(l) = level {
            return Ok(Node::Style(l));
        }
        match name {
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" => {
                let num = self.arg(r.clone())?;
                let den = self.arg(r)?;
                let level = match name.as_bytes()[0] {
                    b'd' | b'c' => Some(Level::Display),
                    b't' => Some(Level::Text),
                    _ => None,
                };
                let binom = name.ends_with("binom");
                Ok(Node::Frac { num, den, rule: !binom, level, delims: binom.then_some(('(', ')')) })
            }
            "sqrt" => {
                self.skip_ws();
                let index = if self.s[self.pos..].starts_with('[') {
                    self.pos += 1;
                    let saved = self.in_opt;
                    self.in_opt = true;
                    let idx = self.list()?;
                    self.in_opt = saved;
                    match self.next() {
                        (Tok::Char(']'), _) => {}
                        (_, rr) => return err("`[` of `\\sqrt[...]` is never closed", rr),
                    }
                    Some(idx)
                } else {
                    None
                };
                let body = self.arg(r)?;
                Ok(Node::Sqrt { index, body })
            }
            "left" => {
                let left = self.delim(r.clone())?;
                let mut parts = vec![self.list()?];
                let mut middles = Vec::new();
                loop {
                    match self.next() {
                        (Tok::Cmd("middle"), mr) => {
                            middles.push(self.delim(mr)?);
                            parts.push(self.list()?);
                        }
                        (Tok::Cmd("right"), rr) => {
                            let right = self.delim(rr)?;
                            return Ok(Node::Delimited { left, right, parts, middles });
                        }
                        (Tok::Close, cr) => return err("`}` before the `\\right` of this `\\left`", cr),
                        _ => return err("`\\left` without a matching `\\right`", r),
                    }
                }
            }
            "right" => err("`\\right` without a matching `\\left`", r),
            "middle" => err("`\\middle` outside `\\left ... \\right`", r),
            "overline" | "underline" => Ok(Node::Bar { over: name == "overline", body: self.arg(r)? }),
            "overbrace" | "underbrace" => Ok(Node::Brace { over: name == "overbrace", body: self.arg(r)? }),
            "overset" | "underset" | "stackrel" => {
                let a = self.arg(r.clone())?;
                let b = self.arg(r)?;
                Ok(match name {
                    "underset" => Node::Stack { base: b, over: None, under: Some(a), class: None },
                    "stackrel" => Node::Stack { base: b, over: Some(a), under: None, class: Some(Class::Rel) },
                    _ => Node::Stack { base: b, over: Some(a), under: None, class: None },
                })
            }
            "xrightarrow" | "xleftarrow" | "xRightarrow" | "xLeftarrow" | "xleftrightarrow" | "xmapsto" => {
                self.skip_ws();
                let under = if self.s[self.pos..].starts_with('[') {
                    self.pos += 1;
                    let saved = self.in_opt;
                    self.in_opt = true;
                    let u = self.list()?;
                    self.in_opt = saved;
                    match self.next() {
                        (Tok::Char(']'), _) => {}
                        (_, rr) => return err("`[` is never closed", rr),
                    }
                    Some(u)
                } else {
                    None
                };
                let over = self.arg(r)?;
                let ch = match name {
                    "xrightarrow" => '→',
                    "xleftarrow" => '←',
                    "xRightarrow" => '⇒',
                    "xLeftarrow" => '⇐',
                    "xleftrightarrow" => '↔',
                    _ => '↦',
                };
                Ok(Node::XArrow { ch, over, under })
            }
            "text" | "textrm" | "textnormal" | "textup" | "textit" | "textsf" | "mbox" | "hbox" | "textbf" | "texttt" => {
                let (raw, _) = self.raw_arg(r)?;
                let font = match name {
                    "textbf" => TextFont::Bold,
                    "texttt" => TextFont::Mono,
                    _ => TextFont::Regular,
                };
                Ok(Node::Text { text: unescape_text(&raw), font })
            }
            "operatorname" | "operatornamewithlimits" => {
                let star = self.s[self.pos..].starts_with('*');
                if star {
                    self.pos += 1;
                }
                let (raw, _) = self.raw_arg(r)?;
                Ok(Node::Op { text: unescape_text(&raw).trim().to_string(), big: false, display_limits: star || name.ends_with("limits"), limits: None })
            }
            "color" => {
                let (c, cr) = self.name_arg(r)?;
                Ok(Node::SetColor(parse_color(&c, cr)?))
            }
            "textcolor" => {
                let (c, cr) = self.name_arg(r.clone())?;
                let color = parse_color(&c, cr)?;
                Ok(Node::Color(color, self.arg(r)?))
            }
            "hspace" | "kern" | "mkern" | "mskip" | "hskip" => {
                let (d, dr) = if self.s[self.pos..].trim_start().starts_with('{') { self.name_arg(r)? } else { self.dimen_word() };
                Ok(Node::Space(parse_dimen(&d, dr)?))
            }
            "not" => {
                let (t, nr) = self.peek();
                let inner = match t {
                    Tok::End => return err("`\\not` needs a symbol after it", r),
                    _ => self.atom()?,
                };
                match inner {
                    Node::Sym { ch, class, var } => match symbols::negate(ch) {
                        Some(n) => Ok(Node::Sym { ch: n, class, var }),
                        None => err(format!("`\\not` is not available for `{ch}`"), r.start..nr.end),
                    },
                    _ => err("`\\not` needs a symbol after it", r.start..nr.end),
                }
            }
            "begin" => self.environment(r),
            "end" => err("`\\end` without a matching `\\begin`", r),
            "\\" | "cr" => err("line breaks need an environment such as `aligned`", r),
            "limits" | "nolimits" => err(format!("`\\{name}` must follow an operator such as `\\sum`"), r),
            _ => err(format!("unknown command `\\{name}`"), r),
        }
    }

    /// A dimension written without braces, as in `\kern3mu`.
    fn dimen_word(&mut self) -> (String, Range<usize>) {
        self.skip_ws();
        let start = self.pos;
        let rest = &self.s[start..];
        let n = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')).unwrap_or(rest.len());
        self.pos += n;
        (rest[..n].to_string(), start..start + n)
    }

    fn environment(&mut self, r: Range<usize>) -> Result<Node, Error> {
        let (name, nr) = self.name_arg(r.clone())?;
        let (kind, delims) = match name.as_str() {
            "matrix" | "smallmatrix" => (ArrayKind::Matrix, (None, None)),
            "pmatrix" => (ArrayKind::Matrix, (Some('('), Some(')'))),
            "bmatrix" => (ArrayKind::Matrix, (Some('['), Some(']'))),
            "Bmatrix" => (ArrayKind::Matrix, (Some('{'), Some('}'))),
            "vmatrix" => (ArrayKind::Matrix, (Some('|'), Some('|'))),
            "Vmatrix" => (ArrayKind::Matrix, (Some('‖'), Some('‖'))),
            "array" => (ArrayKind::Matrix, (None, None)),
            "cases" => (ArrayKind::Cases, (Some('{'), None)),
            "rcases" => (ArrayKind::Cases, (None, Some('}'))),
            "aligned" | "align" | "align*" | "alignat" | "alignat*" | "alignedat" | "split" | "eqnarray" | "eqnarray*" | "flalign" | "flalign*" => (ArrayKind::Aligned, (None, None)),
            "gathered" | "gather" | "gather*" | "multline" | "multline*" | "equation" | "equation*" => (ArrayKind::Gathered, (None, None)),
            _ => return err(format!("unknown environment `{name}`"), nr),
        };
        let mut aligns = Vec::new();
        if name == "array" {
            let (spec, _) = self.name_arg(r.clone())?;
            aligns = spec.chars().filter(|c| matches!(c, 'l' | 'c' | 'r')).collect();
        }
        if name.starts_with("alignat") || name == "alignedat" {
            self.name_arg(r.clone())?;
        }
        let (rows, end) = self.cells(Some((&name, r)))?;
        let _ = end;
        Ok(Node::Array { kind, aligns, rows, delims })
    }

    /// Rows of `&`-separated cells, up to `\end{name}` (or the end of input).
    #[allow(clippy::type_complexity)]
    fn cells(&mut self, env: Option<(&str, Range<usize>)>) -> Result<(Vec<Vec<Vec<Node>>>, usize), Error> {
        let mut rows: Vec<Vec<Vec<Node>>> = Vec::new();
        let mut row: Vec<Vec<Node>> = Vec::new();
        loop {
            let cell = self.list()?;
            let (t, tr) = self.next();
            match t {
                Tok::Amp => row.push(cell),
                Tok::Cmd("\\" | "cr") => {
                    row.push(cell);
                    rows.push(std::mem::take(&mut row));
                    // Optional extra space: `\\[4pt]`.
                    self.skip_ws();
                    if self.s[self.pos..].starts_with('[') {
                        if let Some(e) = self.s[self.pos..].find(']') {
                            self.pos += e + 1;
                        }
                    }
                }
                Tok::Cmd("end") => {
                    let Some((name, _)) = &env else { return err("`\\end` without a matching `\\begin`", tr) };
                    let (got, gr) = self.name_arg(tr)?;
                    if got != *name {
                        return err(format!("`\\begin{{{name}}}` is closed by `\\end{{{got}}}`"), gr);
                    }
                    row.push(cell);
                    rows.push(row);
                    break;
                }
                Tok::End => {
                    if let Some((name, br)) = env {
                        return err(format!("`\\begin{{{name}}}` is never closed"), br);
                    }
                    row.push(cell);
                    rows.push(row);
                    break;
                }
                Tok::Close => return err("unmatched `}`", tr),
                Tok::Cmd("right") => return err("`\\right` without a matching `\\left`", tr),
                Tok::Cmd("middle") => return err("`\\middle` outside `\\left ... \\right`", tr),
                Tok::Char(']') => return err("unmatched `]`", tr),
                _ => unreachable!("list() stops only at these"),
            }
        }
        // `a \\ b \\` ends with an empty row.
        if rows.len() > 1 && rows.last().map_or(false, |r| r.len() == 1 && r[0].is_empty()) {
            rows.pop();
        }
        Ok((rows, self.pos))
    }
}

fn unescape_text(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some(d @ ('{' | '}' | '$' | '%' | '&' | '#' | '_' | '\\')) => out.push(d),
                Some(' ') => out.push(' '),
                Some(d) => {
                    out.push('\\');
                    out.push(d);
                }
                None => out.push('\\'),
            },
            '~' => out.push('\u{a0}'),
            '{' | '}' => {}
            c => out.push(c),
        }
    }
    out
}

fn parse_color(s: &str, at: Range<usize>) -> Result<Color, Error> {
    let hex = symbols::named_color(s).map(str::to_string).unwrap_or_else(|| if s.starts_with('#') { s.to_string() } else { format!("#{s}") });
    match Color::hex(&hex) {
        Some(c) => Ok(c),
        None => err(format!("unknown colour `{s}`; use a name like `red` or a hex colour like `#d62728`"), at),
    }
}

/// A dimension in mu.
fn parse_dimen(s: &str, at: Range<usize>) -> Result<f32, Error> {
    let s = s.trim();
    let n = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let (num, unit) = s.split_at(n);
    let Ok(v) = num.trim().parse::<f32>() else { return err(format!("`{s}` is not a length"), at) };
    let mu = match unit.trim() {
        "mu" => 1.0,
        "em" => 18.0,
        "ex" => 18.0 * 0.45,
        // 1em is 10pt in TeX's default size.
        "pt" => 1.8,
        "px" => 1.8 * 0.75,
        "" if v == 0.0 => 0.0,
        u => return err(format!("unknown unit `{u}`; use em, ex, pt or mu"), at),
    };
    Ok(v * mu)
}
