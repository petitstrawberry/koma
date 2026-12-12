//! `::: qr {data="https://example.com"}`: a QR code, drawn as SVG in the
//! deck's text colour.

wit_bindgen::generate!({ path: "../../../wit/mekuru-plugin.wit", world: "plugin" });

use mekuru::plugin::types::*;

struct Qr;

impl Guest for Qr {
    fn components() -> Vec<Component> {
        vec![Component { name: "qr".into(), flags: vec![], keys: vec!["data".into(), "size".into()], files: vec![] }]
    }

    fn render(input: Input) -> Result<Tree, String> {
        let get = |k: &str| input.attrs.iter().find(|a| a.key == k).map(|a| a.value.as_str());
        let data = get("data").ok_or("give the text to encode with `data`, like `{data=\"https://example.com\"}`")?;
        let size = match get("size") {
            None => (input.theme.body * 7.0).min(input.width),
            Some(s) => s.parse::<f32>().map_err(|_| format!("`size` expects a size in px, got `{s}`"))?,
        };
        let code = qrcode::QrCode::new(data.as_bytes()).map_err(|e| format!("cannot encode `{data}`: {e}"))?;
        let w = code.width();
        let quiet = 1;
        let n = w + 2 * quiet;
        let fg = input.theme.fg;
        let mut path = String::new();
        for (i, c) in code.to_colors().iter().enumerate() {
            if *c == qrcode::Color::Dark {
                path.push_str(&format!("M{} {}h1v1h-1z", i % w + quiet, i / w + quiet));
            }
        }
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {n}\" width=\"{n}\" height=\"{n}\" shape-rendering=\"crispEdges\"><path fill=\"#{:02x}{:02x}{:02x}\" d=\"{path}\"/></svg>",
            fg.r, fg.g, fg.b
        );
        let node = Node {
            content: Content::Svg(svg),
            children: vec![],
            width: Some(size),
            height: None,
            fill: None,
            stroke: None,
            radius: 0.0,
            padding: Edges { top: 0.0, right: 0.0, bottom: 0.0, left: 0.0 },
            grow: false,
        };
        Ok(Tree { nodes: vec![node], root: 0, warnings: vec![] })
    }
}

export!(Qr);
