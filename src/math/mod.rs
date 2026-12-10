//! Math typesetting: LaTeX math notation, set with an OpenType MATH font.
//!
//! The source is parsed once in the front end (so errors point into the
//! deck), and laid out here into glyphs and rules relative to a baseline,
//! which text layout then places like any other glyph.

mod layout;
mod parse;
mod symbols;

pub use layout::{Item, MathBox};
pub use parse::{ArrayKind, Error, Node, TextFont};
pub use symbols::{styled, Class, Variant};

use crate::text::Fonts;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// The formula as a tree, for outputs that set formulas themselves (PPTX).
pub fn parse(tex: &str) -> Result<Vec<Node>, Error> {
    parse::parse(tex)
}

/// Check the source; the error's range is a byte range in `tex`.
pub fn check(tex: &str) -> Result<(), Error> {
    parse::parse(tex).map(|_| ())
}

thread_local! {
    static CACHE: RefCell<HashMap<(String, u32, bool), Arc<MathBox>>> = RefCell::new(HashMap::new());
}

/// Lay out `tex` at font size `size`. Display style sets limits above and
/// below operators and full-size fractions. Source that does not parse is
/// shown as it is (the error was reported when the deck was read).
pub fn layout(fonts: &Fonts, tex: &str, size: f32, display: bool) -> Arc<MathBox> {
    let key = (tex.to_string(), size.to_bits(), display);
    if let Some(b) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return b;
    }
    let mut ctx = layout::Ctx::new(fonts, size);
    let b = match parse::parse(tex) {
        Ok(nodes) => ctx.layout(&nodes, display),
        Err(_) => ctx.plain(tex),
    };
    let b = Arc::new(b);
    CACHE.with(|c| c.borrow_mut().insert(key, b.clone()));
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Diags;
    use crate::text::{FontRequest, Fonts};

    #[test]
    fn parses_what_decks_use() {
        for t in [r"_{[1]}", r"\rightarrow", r"\downarrow", r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}", r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}", r"\left\{ x \middle| x > 0 \right\}", r"f'(x) \not= 0"] {
            check(t).unwrap_or_else(|e| panic!("{t}: {}", e.msg));
        }
    }

    #[test]
    fn errors_point_at_the_problem() {
        let e = check(r"a + \foo b").unwrap_err();
        assert_eq!(e.at, 4..8);
        assert!(check(r"\frac{a}").is_err());
        assert!(check(r"\left( x").is_err());
        assert!(check(r"x^a^b").is_err());
        assert!(check(r"\begin{matrix} a \end{pmatrix}").is_err());
    }

    #[test]
    fn aligned_relations_line_up() {
        let f = Fonts::load(&FontRequest::default(), &mut Diags::default()).unwrap();
        let b = layout(&f, r"\begin{aligned} \nabla \cdot E &= 1 \\ x &= 22 \end{aligned}", 40.0, true);
        let xs: Vec<f32> = b.items.iter().filter_map(|it| match it {
            Item::Glyph { x, text, .. } if text == "=" => Some(*x),
            _ => None,
        }).collect();
        assert_eq!(xs.len(), 2);
        assert!((xs[0] - xs[1]).abs() < 0.01);
    }
}
