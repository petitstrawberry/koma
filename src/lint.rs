//! Checks are plain queries over the Layout IR.

use crate::base::Color;
use crate::lir::*;
use crate::source::Diags;
use crate::view::Role;

pub fn run(deck: &LDeck, diags: &mut Diags) {
    for s in &deck.slides {
        walk(&s.root, s.bg, s, diags);
        s.root.walk(&mut |n, _| {
            if n.role == Role::Diagram {
                overlaps(n, s, diags);
            }
        });
    }
}

/// Boxes and text placed in a canvas may cover each other. One that lies
/// wholly inside another (a label on a box) is meant; a partial overlap is not.
fn overlaps(canvas: &LNode, s: &LSlide, diags: &mut Diags) {
    let items: Vec<&LNode> = canvas.children.iter().filter(|c| matches!(c.role, Role::DiagramNode | Role::Label)).collect();
    for (i, a) in items.iter().enumerate() {
        for b in &items[i + 1..] {
            let (ra, rb) = (a.rect, b.rect);
            let w = (ra.x + ra.w).min(rb.x + rb.w) - ra.x.max(rb.x);
            let h = (ra.y + ra.h).min(rb.y + rb.h) - ra.y.max(rb.y);
            if w <= 2.0 || h <= 2.0 || inside(ra, rb) || inside(rb, ra) {
                continue;
            }
            diags
                .warn(b.span, format!("slide {}: {} overlaps {} by {:.0}×{:.0}px", s.number, name(b), name(a), w, h))
                .hint("move one of them, or place one wholly inside the other");
        }
    }
}

fn inside(a: crate::base::Rect, b: crate::base::Rect) -> bool {
    a.x >= b.x - 1.0 && a.y >= b.y - 1.0 && a.x + a.w <= b.x + b.w + 1.0 && a.y + a.h <= b.y + b.h + 1.0
}

fn name(n: &LNode) -> String {
    if let Some(k) = &n.key {
        return format!("`#{k}`");
    }
    let mut text = String::new();
    n.walk(&mut |c, _| {
        if text.is_empty() {
            if let Some(t) = &c.text {
                text = t.chars().take(16).collect();
            }
        }
    });
    let kind = if n.role == Role::DiagramNode { "box" } else { "text" };
    if text.is_empty() { kind.to_string() } else { format!("{kind} “{text}”") }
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
