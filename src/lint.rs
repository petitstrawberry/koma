//! Checks are plain queries over the Layout IR.

use crate::base::Color;
use crate::lir::*;
use crate::source::Diags;

pub fn run(deck: &LDeck, diags: &mut Diags) {
    for s in &deck.slides {
        walk(&s.root, s.bg, s, diags);
    }
}

fn walk(n: &LNode, mut bg: Color, s: &LSlide, diags: &mut Diags) {
    for p in &n.prims {
        match p {
            // A filled rect that covers this node becomes the background for what is inside it.
            Prim::Rect { r, fill: Some(c), .. } if (r.w - n.rect.w).abs() < 1.0 && (r.h - n.rect.h).abs() < 1.0 => bg = *c,
            Prim::Glyphs(run) => {
                if run.text.trim().is_empty() {
                    continue;
                }
                let span = n.span;
                if run.size < 16.0 && !run.math && n.role != crate::view::Role::Marker {
                    diags.warn(span, format!("slide {}: {:.0}px text is hard to read when projected", s.number, run.size)).hint("keep text at 16px or more on a 1280px-wide slide");
                }
                let ratio = run.color.contrast(bg);
                let large = run.size >= 24.0;
                let need = if large { 3.0 } else { 4.5 };
                if ratio < need {
                    diags
                        .warn(span, format!("slide {}: text contrast is {:.1}:1 against its background (needs {need}:1)", s.number, ratio))
                        .hint(format!("text {} on {}", run.color.css(), bg.css()));
                }
            }
            _ => {}
        }
    }
    for c in &n.children {
        walk(c, bg, s, diags);
    }
}
