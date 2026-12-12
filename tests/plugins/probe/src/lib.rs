//! A test plugin written with ordinary `std` for WASI: it reads a file,
//! the clock and hashed randomness, tries the network, prints and sleeps,
//! so the tests can check what mekuru grants plugins and what it refuses.

wit_bindgen::generate!({ path: "../../../wit/mekuru-plugin.wit", world: "plugin" });
use mekuru::plugin::types::*;
struct P;
fn text(s: String) -> Tree {
    let e = Edges { top: 0.0, right: 0.0, bottom: 0.0, left: 0.0 };
    let t = Text { markdown: s, size: TextSize::Body, scale: 1.0, color: None, bold: false, align: TextAlign::Left };
    Tree { nodes: vec![Node { content: Content::Text(t), children: vec![], width: None, height: None, fill: None, stroke: None, radius: 0.0, padding: e, grow: false }], root: 0, warnings: vec![] }
}
impl Guest for P {
    fn components() -> Vec<Component> {
        vec![Component { name: "probe".into(), flags: vec!["sleep".into(), "read".into(), "time".into(), "net".into(), "hash".into(), "escape".into()], keys: vec![], files: vec![] }]
    }
    fn render(input: Input) -> Result<Tree, String> {
        let has = |f: &str| input.flags.iter().any(|x| x == f);
        eprintln!("probe: flags {:?}", input.flags);
        if has("sleep") { std::thread::sleep(std::time::Duration::from_secs(60)); return Ok(text("woke".into())); }
        if has("read") { return std::fs::read_to_string("data/hello.txt").map(text).map_err(|e| format!("read: {e}")); }
        if has("escape") { return std::fs::read_to_string("/etc/hosts").map(|s| text(s[..10].into())).map_err(|e| format!("escape: {e}")); }
        if has("time") { let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(); return Ok(text(format!("t={t}"))); }
        if has("net") { return std::net::TcpStream::connect("1.1.1.1:80").map(|_| text("connected".into())).map_err(|e| format!("net: {e}")); }
        if has("hash") { use std::hash::{BuildHasher}; let h = std::collections::hash_map::RandomState::new().hash_one(1u8); return Ok(text(format!("h={h}"))); }
        Ok(text("hello".into()))
    }
}
export!(P);
