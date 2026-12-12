//! `::: chart.bar`: a horizontal bar chart. The data is a Markdown table
//! written inside (label, value), or a CSV file named with `data`. Other
//! blocks written inside go under the chart as its caption.
//!
//! The chart is a tree of mekuru's own boxes and text, so it takes the deck's
//! fonts and colours and is laid out like the rest of the slide. It sizes
//! itself to the width mekuru gives it, measuring its labels with mekuru.

wit_bindgen::generate!({ path: "../../../wit/mekuru-plugin.wit", world: "plugin" });

use mekuru::plugin::types::*;

struct Chart;

const NO_PAD: Edges = Edges { top: 0.0, right: 0.0, bottom: 0.0, left: 0.0 };

fn node(content: Content) -> Node {
    Node { content, children: vec![], width: None, height: None, fill: None, stroke: None, radius: 0.0, padding: NO_PAD, grow: false }
}

fn text(s: &str, size: TextSize, align: TextAlign, color: Option<Rgb>) -> Node {
    node(Content::Text(Text { markdown: s.into(), size, scale: 1.0, color, bold: false, align }))
}

/// Rows of (label, value) from tab- or comma-separated lines. A first row
/// whose value is not a number is a header and is skipped.
fn rows(src: &str) -> Result<Vec<(String, f32)>, String> {
    let mut out = Vec::new();
    for (i, line) in src.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let cells: Vec<&str> = if line.contains('\t') { line.split('\t').collect() } else { line.split(',').collect() };
        if cells.len() < 2 {
            return Err(format!("row {} needs a label and a value: `{line}`", i + 1));
        }
        let label = cells[0].trim();
        let v = cells[1].trim();
        match v.replace('_', "").parse::<f32>() {
            Ok(x) if x.is_finite() && x >= 0.0 => out.push((label.to_string(), x)),
            _ if out.is_empty() && i == 0 => {} // header
            _ => return Err(format!("row {}: `{v}` is not a number from 0 up", i + 1)),
        }
    }
    if out.is_empty() {
        return Err("there is no data: write a table inside, or name a CSV file with `data`".into());
    }
    Ok(out)
}

fn number(v: f32) -> String {
    if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v}") }
}

impl Guest for Chart {
    fn components() -> Vec<Component> {
        vec![Component { name: "bar".into(), flags: vec![], keys: vec!["data".into()], files: vec!["data".into()] }]
    }

    fn render(input: Input) -> Result<Tree, String> {
        let t = &input.theme;
        let table = input.blocks.iter().position(|b| b.kind == "table");
        let data = match (input.files.iter().find(|f| f.key == "data"), table) {
            (Some(f), _) => String::from_utf8(f.bytes.clone()).map_err(|_| format!("`{}` is not UTF-8 text", f.path))?,
            (None, Some(i)) => input.blocks[i].text.clone(),
            (None, None) => String::new(),
        };
        let rows = rows(&data)?;
        let max = rows.iter().map(|r| r.1).fold(0.0, f32::max).max(f32::MIN_POSITIVE);
        // mekuru gives the width and measures text, so the labels' column is
        // exactly as wide as the widest label.
        let width_of = |s: &str, size: TextSize| -> Result<f32, String> {
            let t = Text { markdown: s.into(), size, scale: 1.0, color: None, bold: false, align: TextAlign::Left };
            Ok(measure(&t, None)?.width)
        };
        let gap = t.gap * 0.6;
        let mut label_w: f32 = 0.0;
        let mut value_w: f32 = 0.0;
        for (label, v) in &rows {
            label_w = label_w.max(width_of(label, TextSize::Body)?);
            value_w = value_w.max(width_of(&number(*v), TextSize::Small)?);
        }
        let label_w = label_w.min(input.width * 0.4);
        let bar_w = (input.width - label_w - value_w - 2.0 * gap).max(t.body);
        let bar_h = t.body * 0.9;

        let mut nodes = vec![node(Content::Column(Stack { gap: t.gap * 0.5, align: Align::Start }))];
        let add = |n: Node, nodes: &mut Vec<Node>| -> u32 {
            nodes.push(n);
            (nodes.len() - 1) as u32
        };
        let mut lines = Vec::new();
        for (label, v) in &rows {
            let mut l = text(label, TextSize::Body, TextAlign::Right, None);
            l.width = Some(label_w);
            let mut bar = node(Content::Rect);
            bar.width = Some((v / max * bar_w).max(1.0));
            bar.height = Some(bar_h);
            bar.fill = Some(t.accent);
            bar.radius = 2.0;
            let val = text(&number(*v), TextSize::Small, TextAlign::Left, Some(t.muted));
            let (a, b, c) = (add(l, &mut nodes), add(bar, &mut nodes), add(val, &mut nodes));
            let mut row = node(Content::Row(Stack { gap, align: Align::Center }));
            row.children = vec![a, b, c];
            lines.push(add(row, &mut nodes));
        }
        nodes[0].children = lines;
        // Everything else written inside is the caption.
        let rest: Vec<u32> = (0..input.blocks.len() as u32).filter(|&i| Some(i as usize) != table).collect();
        if !rest.is_empty() {
            let cap = add(node(Content::Blocks(rest)), &mut nodes);
            nodes[0].children.push(cap);
        }
        Ok(Tree { nodes, root: 0, warnings: vec![] })
    }
}

export!(Chart);
