//! Layout IR as JSON: the structure every other backend starts from.

use crate::lir::*;
use crate::source::SourceFile;
use serde_json::{json, Value};

pub fn json(deck: &LDeck, src: &SourceFile, fonts: &crate::text::Fonts) -> String {
    let slides: Vec<Value> = deck
        .slides
        .iter()
        .map(|s| {
            json!({
                "number": s.number,
                "layout": s.layout,
                "title": s.title,
                "steps": s.steps,
                "source": loc(src, Some(s.span.start)),
                "notes": s.notes,
                "tree": node(&s.root, src),
            })
        })
        .collect();
    let v = json!({
        "canvas": {"w": deck.size.w, "h": deck.size.h},
        "title": deck.title,
        "author": deck.meta.author,
        "description": deck.meta.description,
        "event": deck.meta.event,
        "draft": deck.meta.draft,
        "date": deck.meta.date.map(|d| d.iso()),
        "fonts": fonts.resolved.iter().map(|r| json!({"role": r.role, "family": r.family, "file": r.file, "index": r.index})).collect::<Vec<_>>(),
        "slides": slides,
    });
    serde_json::to_string_pretty(&v).unwrap()
}

fn loc(src: &SourceFile, off: Option<usize>) -> Value {
    match off {
        Some(o) => {
            let l = src.line_of(o.min(src.text.len()));
            json!(format!("{}:{}", src.name, l + 1))
        }
        None => Value::Null,
    }
}

fn node(n: &LNode, src: &SourceFile) -> Value {
    let r = n.rect;
    let mut o = serde_json::Map::new();
    o.insert("role".into(), json!(n.role.name()));
    if let Some(k) = &n.key {
        o.insert("id".into(), json!(k));
    }
    o.insert("rect".into(), json!([round(r.x), round(r.y), round(r.w), round(r.h)]));
    if !n.op.is_constant() {
        o.insert("opacity".into(), json!(n.op.0.iter().map(|(s, v)| json!([s, v])).collect::<Vec<_>>()));
    }
    if let Some(t) = &n.text {
        o.insert("text".into(), json!(t));
        let runs: usize = n.prims.iter().filter(|p| matches!(p, Prim::Glyphs(_))).count();
        let glyphs: usize = n.prims.iter().map(|p| if let Prim::Glyphs(g) = p { g.glyphs.len() } else { 0 }).sum();
        o.insert("shaped".into(), json!({"runs": runs, "glyphs": glyphs}));
    }
    if n.span.is_some() {
        o.insert("source".into(), loc(src, n.span.map(|s| s.start)));
    }
    if !n.children.is_empty() {
        o.insert("children".into(), json!(n.children.iter().map(|c| node(c, src)).collect::<Vec<_>>()));
    }
    Value::Object(o)
}

fn round(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}
