//! Formulas as Office Math (OMML), the equations PowerPoint and Word edit
//! themselves. The tree is the one mekuru sets; PowerPoint sets it again in its
//! own math font, so the look is PowerPoint's.

use crate::base::Color;
use crate::math::{styled, ArrayKind, Class, Node, TextFont, Variant};
use std::fmt::Write;

/// `tex` as `<m:oMath>` (inline) or `<m:oMathPara>` (display), its runs at
/// `size` px in `color`; `None` when it does not parse.
pub fn omml(tex: &str, size: f32, color: Color, display: bool) -> Option<String> {
    let nodes = crate::math::parse(tex).ok()?;
    let mut w = W { out: String::new(), color, size, display };
    w.seq(&nodes);
    let ns = format!(" xmlns:m=\"{NS}\"");
    let (outer, inner) = if display { (ns.as_str(), "") } else { ("", ns.as_str()) };
    let body = format!("<m:oMath{inner}>{}</m:oMath>", w.out);
    Some(if display { format!("<m:oMathPara{outer}><m:oMathParaPr><m:jc m:val=\"centerGroup\"/></m:oMathParaPr>{body}</m:oMathPara>") } else { body })
}

/// The namespace the `m:` elements use.
pub const NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn chr(c: Option<char>) -> String {
    esc(&c.map(String::from).unwrap_or_default())
}

struct W {
    out: String,
    color: Color,
    size: f32,
    display: bool,
}

impl W {
    fn run(&mut self, text: &str, upright: bool, italic: bool) {
        if text.is_empty() {
            return;
        }
        let sty = if upright { "<m:rPr><m:sty m:val=\"p\"/></m:rPr>" } else { "" };
        let c = self.color;
        write!(
            self.out,
            "<m:r>{sty}<a:rPr lang=\"en-US\" sz=\"{}\" i=\"{}\"><a:solidFill><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:solidFill><a:latin typeface=\"Cambria Math\"/><a:ea typeface=\"Cambria Math\"/></a:rPr><m:t>{}</m:t></m:r>",
            ((self.size * 75.0).round() as i64).max(100),
            italic as u8,
            c.r,
            c.g,
            c.b,
            esc(text)
        )
        .unwrap();
    }

    /// `<tag>` around what `f` writes.
    fn wrap(&mut self, tag: &str, f: impl FnOnce(&mut W)) {
        write!(self.out, "<m:{tag}>").unwrap();
        f(self);
        write!(self.out, "</m:{tag}>").unwrap();
    }

    fn e(&mut self, nodes: &[Node]) {
        self.wrap("e", |w| w.seq(nodes));
    }

    fn arg(&mut self, tag: &str, nodes: &[Node]) {
        self.wrap(tag, |w| w.seq(nodes));
    }

    fn seq(&mut self, nodes: &[Node]) {
        let mut i = 0;
        while i < nodes.len() {
            // A big operator takes what follows, up to a relation, as its body.
            let big = match &nodes[i] {
                Node::Op { text, big: true, display_limits, limits } => Some((text.clone(), None, None, *display_limits, *limits)),
                Node::Scripts { base, sup, sub } => match base.as_ref() {
                    Node::Op { text, big: true, display_limits, limits } => Some((text.clone(), sub.clone(), sup.clone(), *display_limits, *limits)),
                    _ => None,
                },
                _ => None,
            };
            if let Some((op, sub, sup, dl, limits)) = big {
                let end = nodes[i + 1..].iter().position(|n| matches!(n, Node::Sym { class: Class::Rel | Class::Punct, .. })).map_or(nodes.len(), |p| i + 1 + p);
                let under = limits.unwrap_or(self.display && dl) && !op.starts_with(['∫', '∬', '∭', '∮']);
                write!(
                    self.out,
                    "<m:nary><m:naryPr><m:chr m:val=\"{}\"/><m:limLoc m:val=\"{}\"/>{}{}</m:naryPr>",
                    esc(&op),
                    if under { "undOvr" } else { "subSup" },
                    if sub.is_none() { "<m:subHide m:val=\"1\"/>" } else { "" },
                    if sup.is_none() { "<m:supHide m:val=\"1\"/>" } else { "" }
                )
                .unwrap();
                self.arg("sub", sub.as_deref().unwrap_or(&[]));
                self.arg("sup", sup.as_deref().unwrap_or(&[]));
                self.e(&nodes[i + 1..end]);
                self.out.push_str("</m:nary>");
                i = end;
                continue;
            }
            if let Node::SetColor(c) = &nodes[i] {
                self.color = *c;
            } else {
                self.node(&nodes[i]);
            }
            i += 1;
        }
    }

    fn node(&mut self, n: &Node) {
        match n {
            Node::Sym { ch, var, .. } => match var {
                Variant::Default => {
                    let letter = ch.is_alphabetic();
                    self.run(&ch.to_string(), !letter, letter);
                }
                Variant::Upright => self.run(&ch.to_string(), true, false),
                v => self.run(&styled(*ch, *v).to_string(), true, false),
            },
            Node::Text { text, font } => {
                let c = self.color;
                write!(
                    self.out,
                    "<m:r><m:rPr><m:nor/></m:rPr><a:rPr lang=\"ja-JP\" sz=\"{}\"{}><a:solidFill><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:solidFill></a:rPr><m:t xml:space=\"preserve\">{}</m:t></m:r>",
                    ((self.size * 75.0).round() as i64).max(100),
                    if *font == TextFont::Bold { " b=\"1\"" } else { "" },
                    c.r,
                    c.g,
                    c.b,
                    esc(text)
                )
                .unwrap();
            }
            Node::Op { text, .. } => self.run(text, true, false),
            Node::Group(v) | Node::Classed(_, v) => self.seq(v),
            Node::Scripts { base, sup, sub } => {
                // `\lim_{x}` in display: the limit under the name.
                if let (Node::Op { text, display_limits, limits, .. }, None, Some(sub)) = (base.as_ref(), sup, sub)
                    && limits.unwrap_or(self.display && *display_limits)
                {
                    self.wrap("limLow", |w| {
                        w.wrap("e", |w| w.run(text, true, false));
                        w.arg("lim", sub);
                    });
                    return;
                }
                let base = std::slice::from_ref(base.as_ref());
                match (sub, sup) {
                    (Some(b), Some(p)) => self.wrap("sSubSup", |w| {
                        w.e(base);
                        w.arg("sub", b);
                        w.arg("sup", p);
                    }),
                    (None, Some(p)) => self.wrap("sSup", |w| {
                        w.e(base);
                        w.arg("sup", p);
                    }),
                    (Some(b), None) => self.wrap("sSub", |w| {
                        w.e(base);
                        w.arg("sub", b);
                    }),
                    (None, None) => self.seq(base),
                }
            }
            Node::Frac { num, den, rule, delims, .. } => {
                let frac = |w: &mut W| {
                    w.wrap("f", |w| {
                        if !rule {
                            w.out.push_str("<m:fPr><m:type m:val=\"noBar\"/></m:fPr>");
                        }
                        w.arg("num", num);
                        w.arg("den", den);
                    })
                };
                match delims {
                    Some((l, r)) => self.delimited(Some(*l), Some(*r), None, |w| w.wrap("e", frac)),
                    None => frac(self),
                }
            }
            Node::Sqrt { index, body } => self.wrap("rad", |w| {
                if index.is_none() {
                    w.out.push_str("<m:radPr><m:degHide m:val=\"1\"/></m:radPr>");
                }
                w.arg("deg", index.as_deref().unwrap_or(&[]));
                w.e(body);
            }),
            Node::Delimited { left, right, parts, middles } => {
                let sep = middles.iter().flatten().next().copied();
                self.delimited(*left, *right, Some(sep), |w| {
                    for p in parts {
                        w.e(p);
                    }
                });
            }
            Node::Big { ch, .. } => self.run(&chr(*ch), true, false),
            Node::Accent { ch, body, .. } => self.wrap("acc", |w| {
                write!(w.out, "<m:accPr><m:chr m:val=\"{}\"/></m:accPr>", esc(&ch.to_string())).unwrap();
                w.e(body);
            }),
            Node::Bar { over, body } => self.wrap("bar", |w| {
                write!(w.out, "<m:barPr><m:pos m:val=\"{}\"/></m:barPr>", if *over { "top" } else { "bot" }).unwrap();
                w.e(body);
            }),
            Node::Brace { over, body } => self.wrap("groupChr", |w| {
                let (c, pos) = if *over { ('⏞', "top") } else { ('⏟', "bot") };
                write!(w.out, "<m:groupChrPr><m:chr m:val=\"{c}\"/><m:pos m:val=\"{pos}\"/><m:vertJc m:val=\"{}\"/></m:groupChrPr>", if *over { "bot" } else { "top" }).unwrap();
                w.e(body);
            }),
            Node::Stack { base, over, under, .. } => {
                let low = |w: &mut W| match under {
                    Some(u) => w.wrap("limLow", |w| {
                        w.e(base);
                        w.arg("lim", u);
                    }),
                    None => w.seq(base),
                };
                match over {
                    Some(o) => self.wrap("limUpp", |w| {
                        w.wrap("e", low);
                        w.arg("lim", o);
                    }),
                    None => low(self),
                }
            }
            Node::XArrow { ch, over, under } => {
                let arrow = Node::Sym { ch: *ch, class: Class::Rel, var: Variant::Upright };
                self.node(&Node::Stack { base: vec![arrow], over: Some(over.clone()), under: under.clone(), class: None });
            }
            Node::Space(mu) => {
                let s = match *mu {
                    m if m <= 0.0 => "",
                    m if m <= 3.5 => "\u{2009}",
                    m if m <= 5.5 => "\u{205F}",
                    m if m <= 18.0 => "\u{2003}",
                    _ => "\u{2003}\u{2003}",
                };
                self.run(s, true, false);
            }
            Node::Style(_) => {}
            Node::Color(c, v) => {
                let old = std::mem::replace(&mut self.color, *c);
                self.seq(v);
                self.color = old;
            }
            Node::SetColor(c) => self.color = *c,
            Node::Array { kind, rows, delims, .. } => {
                let one_column = matches!(kind, ArrayKind::Aligned | ArrayKind::Gathered);
                if one_column {
                    // Lines of a formula: one equation per row.
                    self.wrap("eqArr", |w| {
                        for row in rows {
                            w.wrap("e", |w| {
                                for cell in row {
                                    w.seq(cell);
                                }
                            });
                        }
                    });
                    return;
                }
                let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
                let left = *kind == ArrayKind::Cases;
                let matrix = |w: &mut W| {
                    w.wrap("m", |w| {
                        write!(w.out, "<m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val=\"{cols}\"/><m:mcJc m:val=\"{}\"/></m:mcPr></m:mc></m:mcs></m:mPr>", if left { "left" } else { "center" }).unwrap();
                        for row in rows {
                            w.wrap("mr", |w| {
                                for k in 0..cols {
                                    w.e(row.get(k).map(|c| c.as_slice()).unwrap_or(&[]));
                                }
                            });
                        }
                    })
                };
                match delims {
                    (None, None) => matrix(self),
                    (l, r) => self.delimited(*l, *r, None, |w| w.wrap("e", matrix)),
                }
            }
        }
    }

    fn delimited(&mut self, l: Option<char>, r: Option<char>, sep: Option<Option<char>>, f: impl FnOnce(&mut W)) {
        self.wrap("d", |w| {
            write!(w.out, "<m:dPr><m:begChr m:val=\"{}\"/>", chr(l)).unwrap();
            if let Some(s) = sep {
                write!(w.out, "<m:sepChr m:val=\"{}\"/>", chr(s)).unwrap();
            }
            write!(w.out, "<m:endChr m:val=\"{}\"/></m:dPr>", chr(r)).unwrap();
            f(w);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_become_office_math() {
        let m = omml(r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}", 30.0, Color::WHITE, true).unwrap();
        assert!(m.starts_with("<m:oMathPara xmlns:m="), "{m}");
        for part in ["<m:nary>", "<m:chr m:val=\"∫\"/>", "<m:sSup>", "<m:f>", "<m:rad>", "<m:degHide m:val=\"1\"/>"] {
            assert!(m.contains(part), "{part}: {m}");
        }
        // The integral's body runs up to the equals sign, not past it.
        let body = &m[m.find("</m:sup>").unwrap()..];
        assert!(body.find("</m:nary>").unwrap() < body.find(">=<").unwrap(), "{m}");
        let c = omml(r"f(x) = \begin{cases} x & (x \ge 0) \\ -x & (x < 0) \end{cases}", 30.0, Color::WHITE, false).unwrap();
        assert!(c.starts_with("<m:oMath xmlns:m=") && c.contains("<m:m>") && c.contains("<m:mcJc m:val=\"left\"/>"), "{c}");
        assert!(omml(r"\frac{", 30.0, Color::WHITE, false).is_none());
    }
}
