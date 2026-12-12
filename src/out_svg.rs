//! SVG and HTML backends. Glyphs are emitted as outlines placed exactly where
//! the layout engine put them, so the browser never re-shapes or re-wraps text.

use crate::base::Color;
use crate::lir::*;
use crate::text::Fonts;
use crate::view::ImageFormat;
use base64::Engine as _;
use std::collections::BTreeSet;
use std::fmt::Write;

type GlyphSet = BTreeSet<(usize, u16)>;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// One frame, opacities evaluated at `step`.
    Static(u32),
    /// Every step present, timelines kept as data for the player.
    Player,
}

fn f(v: f32) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn render_node(n: &LNode, mode: Mode, out: &mut String, glyphs: &mut GlyphSet, parent_op: f32) {
    let (own, wrap) = match mode {
        Mode::Static(step) => {
            let o = n.op.at(step);
            if o * parent_op <= 0.001 {
                return;
            }
            (o, o < 0.999 || n.key.is_some())
        }
        Mode::Player => (1.0, !n.op.is_constant() || n.key.is_some()),
    };
    if wrap {
        out.push_str("<g");
        if let Some(k) = &n.key {
            let r = n.rect;
            write!(out, " data-key=\"{}\" data-rect=\"{},{},{},{}\"", esc(k), f(r.x), f(r.y), f(r.w), f(r.h)).unwrap();
        }
        match mode {
            Mode::Static(_) if own < 0.999 => write!(out, " opacity=\"{}\"", f(own)).unwrap(),
            Mode::Player if !n.op.is_constant() => {
                let tl: Vec<String> = n.op.0.iter().map(|(s, v)| format!("{s}:{}", f(*v))).collect();
                write!(out, " data-op=\"{}\" style=\"opacity:{}\"", tl.join(","), f(n.op.at(0))).unwrap();
            }
            _ => {}
        }
        out.push('>');
    }
    for p in &n.prims {
        prim(p, out, glyphs);
    }
    for c in &n.children {
        render_node(c, mode, out, glyphs, parent_op * own);
    }
    if wrap {
        out.push_str("</g>");
    }
}

fn paint(fill: Option<Color>, stroke: Option<(Color, f32)>) -> String {
    let mut s = String::new();
    match fill {
        Some(c) => write!(s, " fill=\"{}\"", c.css()).unwrap(),
        None => s.push_str(" fill=\"none\""),
    }
    if let Some((c, w)) = stroke {
        write!(s, " stroke=\"{}\" stroke-width=\"{}\"", c.css(), f(w)).unwrap();
    }
    s
}

fn prim(p: &Prim, out: &mut String, glyphs: &mut GlyphSet) {
    match p {
        Prim::Rect { r, fill, stroke, radius } => {
            let rad = radius.min(r.w / 2.0).min(r.h / 2.0);
            write!(out, "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"", f(r.x), f(r.y), f(r.w), f(r.h)).unwrap();
            if rad > 0.0 {
                write!(out, " rx=\"{}\"", f(rad)).unwrap();
            }
            write!(out, "{}/>", paint(*fill, *stroke)).unwrap();
        }
        Prim::Ellipse { r, fill, stroke } => {
            write!(out, "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"{}/>", f(r.cx()), f(r.cy()), f(r.w / 2.0), f(r.h / 2.0), paint(*fill, *stroke)).unwrap();
        }
        Prim::Line { a, b, color, width } => {
            write!(out, "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>", f(a.0), f(a.1), f(b.0), f(b.1), color.css(), f(*width)).unwrap();
        }
        Prim::Poly { pts, fill } => {
            let p: Vec<String> = pts.iter().map(|(x, y)| format!("{},{}", f(*x), f(*y))).collect();
            write!(out, "<polygon points=\"{}\" fill=\"{}\"/>", p.join(" "), fill.css()).unwrap();
        }
        Prim::Image { r, img } => {
            let mime = match img.format {
                ImageFormat::Png => "image/png",
                ImageFormat::Jpeg => "image/jpeg",
                ImageFormat::Gif => "image/gif",
                ImageFormat::Webp => "image/webp",
                ImageFormat::Svg => "image/svg+xml",
            };
            let b64 = match &img.svg {
                // The resolved tree, with text already turned into outlines.
                Some(tree) => base64::engine::general_purpose::STANDARD.encode(tree.to_string(&usvg::WriteOptions::default())),
                None => base64::engine::general_purpose::STANDARD.encode(img.bytes.as_slice()),
            };
            write!(out, "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" href=\"data:{mime};base64,{b64}\"/>", f(r.x), f(r.y), f(r.w), f(r.h)).unwrap();
        }
        Prim::Glyphs(run) => {
            // The run's text rides along for search and screen readers.
            write!(out, "<g aria-label=\"{}\" fill=\"{}\">", esc(&run.text), run.color.css()).unwrap();
            for g in &run.glyphs {
                if g.id == 0 && run.text[g.range.clone()].trim().is_empty() {
                    continue;
                }
                glyphs.insert((run.font, g.id));
                let x = run.x + g.pen + g.dx;
                let y = run.y - g.dy;
                write!(out, "<use href=\"#g{}_{}\" transform=\"translate({} {}) scale({})\"/>", run.font, g.id, f(x), f(y), fsz(run.size)).unwrap();
            }
            out.push_str("</g>");
        }
        Prim::Link { r, url } => {
            // Clear, over the text it covers: the text stays drawn as outlines.
            write!(
                out,
                "<a href=\"{}\" target=\"_blank\" rel=\"noopener\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" pointer-events=\"all\"/></a>",
                esc(url),
                f(r.x),
                f(r.y),
                f(r.w),
                f(r.h)
            )
            .unwrap();
        }
    }
}

fn fsz(size: f32) -> String {
    // glyph defs are normalised to 1px = 1em/1000; see `glyph_defs`
    let s = format!("{:.4}", size / 1000.0);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

struct PathOut(String, f32);

impl rustybuzz::ttf_parser::OutlineBuilder for PathOut {
    fn move_to(&mut self, x: f32, y: f32) {
        write!(self.0, "M{} {}", f(x * self.1), f(-y * self.1)).unwrap();
    }
    fn line_to(&mut self, x: f32, y: f32) {
        write!(self.0, "L{} {}", f(x * self.1), f(-y * self.1)).unwrap();
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        write!(self.0, "Q{} {} {} {}", f(x1 * self.1), f(-y1 * self.1), f(x * self.1), f(-y * self.1)).unwrap();
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        write!(self.0, "C{} {} {} {} {} {}", f(x1 * self.1), f(-y1 * self.1), f(x2 * self.1), f(-y2 * self.1), f(x * self.1), f(-y * self.1)).unwrap();
    }
    fn close(&mut self) {
        self.0.push('Z');
    }
}

/// `<path>` definitions for every glyph used, normalised to a 1000-unit em, y down.
pub fn glyph_defs(fonts: &Fonts, set: &GlyphSet) -> String {
    let mut s = String::new();
    for &(font, gid) in set {
        let fe = &fonts.list[font];
        let mut p = PathOut(String::new(), 1000.0 / fe.upem);
        fe.face.outline_glyph(rustybuzz::ttf_parser::GlyphId(gid), &mut p);
        write!(s, "<path id=\"g{font}_{gid}\" d=\"{}\"/>", p.0).unwrap();
    }
    s
}

/// One static SVG file for one frame.
pub fn frame_svg(deck: &LDeck, fonts: &Fonts, slide: &LSlide, step: u32) -> String {
    let mut body = String::new();
    let mut set = GlyphSet::new();
    render_node(&slide.root, Mode::Static(step), &mut body, &mut set, 1.0);
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\"><defs>{}</defs>{body}</svg>\n",
        glyph_defs(fonts, &set),
        w = f(deck.size.w),
        h = f(deck.size.h)
    )
}

/// A single self-contained HTML file with a player.
pub fn html(deck: &LDeck, fonts: &Fonts) -> String {
    let mut set = GlyphSet::new();
    let mut slides = String::new();
    for s in &deck.slides {
        let mut body = String::new();
        render_node(&s.root, Mode::Player, &mut body, &mut set, 1.0);
        write!(
            slides,
            "<svg class=\"slide\" viewBox=\"0 0 {} {}\" data-steps=\"{}\" data-layout=\"{}\" aria-label=\"slide {}\">{body}</svg>\n",
            f(deck.size.w),
            f(deck.size.h),
            s.steps,
            esc(&s.layout),
            s.number
        )
        .unwrap();
    }
    let notes: Vec<String> = deck.slides.iter().map(|s| serde_json::to_string(&s.notes).unwrap()).collect();
    let mut html = String::from(PLAYER_HTML);
    html = html.replace("{{TITLE}}", &esc(&deck.title));
    let m = &deck.meta;
    let mut meta = String::new();
    for (name, v) in [("author", m.author.clone()), ("description", m.description.clone()), ("mekuru:event", m.event.clone()), ("mekuru:date", m.date.map(|d| d.iso()).unwrap_or_default()), ("mekuru:draft", if m.draft { "true".to_string() } else { String::new() })] {
        if !v.is_empty() {
            write!(meta, "\n<meta name=\"{name}\" content=\"{}\">", esc(&v)).unwrap();
        }
    }
    html = html.replace("{{META}}", &meta);
    html = html.replace("{{RATIO}}", &f(deck.size.w / deck.size.h));
    html = html.replace("{{DEFS}}", &glyph_defs(fonts, &set));
    html = html.replace("{{SLIDES}}", &slides);
    html = html.replace("{{NOTES}}", &format!("[{}]", notes.join(",")));
    html
}

/// The HTML with its photos and other raster images as files beside it, in
/// the folder `dir`, as a web page has them: a big picture no longer makes
/// the page big. Each file is named by its content, once however often it is
/// used, so the same deck gives the same files. SVG pictures stay inside,
/// drawn from their resolved trees. The files: their paths under the HTML's
/// folder, and their bytes.
pub fn link_images(html: &str, dir: &str) -> (String, Vec<(String, Vec<u8>)>) {
    const AT: &str = "href=\"data:image/";
    let mut out = String::with_capacity(html.len().min(1 << 20));
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(AT) {
        let after = &rest[i + AT.len()..];
        let found = ["png", "jpeg", "gif", "webp"].into_iter().find_map(|ext| {
            let data = after.strip_prefix(ext)?.strip_prefix(";base64,")?;
            let end = data.find('"')?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(&data[..end]).ok()?;
            Some((ext, bytes, after.len() - data.len() + end + 1))
        });
        let Some((ext, bytes, used)) = found else {
            out.push_str(&rest[..i + AT.len()]);
            rest = after;
            continue;
        };
        let name = format!("{dir}/{:016x}.{}", fnv1a(&bytes), if ext == "jpeg" { "jpg" } else { ext });
        out.push_str(&rest[..i]);
        write!(out, "href=\"{}\"", esc(&url_path(&name))).unwrap();
        if !files.iter().any(|(n, _)| *n == name) {
            files.push((name, bytes));
        }
        rest = &after[used..];
    }
    out.push_str(rest);
    (out, files)
}

/// FNV-1a: the same name for the same bytes, on every machine and with every
/// compiler.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// A relative path as a URL path: what is not plainly safe, percent-encoded.
fn url_path(p: &str) -> String {
    let mut s = String::new();
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            s.push(b as char);
        } else {
            write!(s, "%{b:02X}").unwrap();
        }
    }
    s
}

const PLAYER_HTML: &str = r##"<!doctype html>
<html lang="ja"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{{TITLE}}</title>{{META}}
<style>
html,body{margin:0;height:100%;background:#16171a;overflow:hidden;font-family:system-ui,sans-serif}
#stage{position:absolute;inset:0;display:flex;align-items:center;justify-content:center}
#frame{position:relative;aspect-ratio:{{RATIO}};width:min(100vw,calc(100vh*{{RATIO}}));box-shadow:0 10px 40px rgba(0,0,0,.45)}
svg.slide{position:absolute;inset:0;width:100%;height:100%;display:none}
svg.slide.on{display:block}
svg.slide a{cursor:pointer}
.morph{transition:transform .6s cubic-bezier(.2,.7,.2,1)!important;transform-box:view-box;transform-origin:0 0}
#bar{position:absolute;left:0;bottom:0;height:3px;background:#c8102e;transition:width .3s}
#notes{position:absolute;right:16px;bottom:16px;max-width:42vw;max-height:40vh;overflow:auto;background:rgba(20,20,24,.92);color:#eee;padding:14px 18px;border-radius:12px;font-size:15px;line-height:1.6;white-space:pre-wrap;display:none}
#notes.on{display:block}
#hud{position:absolute;left:16px;bottom:12px;color:#8a8d95;font-size:12px;opacity:.0;transition:opacity .3s}
body:hover #hud{opacity:1}
</style></head><body>
<svg width="0" height="0" style="position:absolute"><defs>{{DEFS}}</defs></svg>
<div id="stage"><div id="frame">
{{SLIDES}}
</div></div>
<div id="bar"></div><div id="notes"></div>
<div id="hud">→ / Space: next · ←: back · N: notes · F: fullscreen</div>
<script>
const NOTES={{NOTES}};
const slides=[...document.querySelectorAll('svg.slide')];
let cur=0, step=0;
function applyStep(svg, k){
  for(const g of svg.querySelectorAll('g[data-op]')){
    let v=1;
    for(const kv of g.dataset.op.split(',')){const [s,o]=kv.split(':');if(+s<=k)v=+o;}
    g.style.opacity=v;
    // What is not shown yet cannot be clicked either.
    g.style.pointerEvents=v>0?'':'none';
  }
}
function rect(g){return g.dataset.rect.split(',').map(Number)}
function show(i,k,animate){
  const prev=slides[cur]; const next=slides[i];
  const changed=i!==cur;
  if(changed){
    // Elements with the same id on both slides move instead of reappearing.
    const old=new Map([...prev.querySelectorAll('g[data-key]')].map(g=>[g.dataset.key,rect(g)]));
    prev.classList.remove('on');
    next.classList.add('on');
    applyStep(next,k);
    if(animate){
      for(const g of next.querySelectorAll('g[data-key]')){
        const a=old.get(g.dataset.key); if(!a) continue;
        const b=rect(g); if(b[2]<1||b[3]<1) continue;
        const sx=a[2]/b[2], sy=a[3]/b[3];
        g.classList.remove('morph');
        g.style.transform=`translate(${a[0]}px,${a[1]}px) scale(${sx},${sy}) translate(${-b[0]}px,${-b[1]}px)`;
        g.style.transformBox='view-box'; g.style.transformOrigin='0 0';
        g.getBoundingClientRect();
        g.classList.add('morph');
        g.style.transform='';
      }
    }
  } else applyStep(next,k);
  cur=i; step=k;
  document.getElementById('bar').style.width=((i+(k+1)/(+next.dataset.steps+1))/slides.length*100)+'%';
  document.getElementById('notes').textContent=NOTES[i]||'(no notes)';
  history.replaceState(null,'','#'+(i+1)+(k?'.'+k:''));
}
function next(){const n=+slides[cur].dataset.steps; if(step<n) show(cur,step+1,true); else if(cur<slides.length-1) show(cur+1,0,true);}
function prev(){if(step>0) show(cur,step-1,true); else if(cur>0) show(cur-1,+slides[cur-1].dataset.steps,true);}
addEventListener('keydown',e=>{
  if(['ArrowRight','ArrowDown','PageDown',' ','Enter'].includes(e.key)){e.preventDefault();next();}
  else if(['ArrowLeft','ArrowUp','PageUp','Backspace'].includes(e.key)){e.preventDefault();prev();}
  else if(e.key==='Home') show(0,0,false);
  else if(e.key==='End') show(slides.length-1,+slides[slides.length-1].dataset.steps,false);
  else if(e.key==='n'||e.key==='N') document.getElementById('notes').classList.toggle('on');
  else if(e.key==='f'||e.key==='F'){document.fullscreenElement?document.exitFullscreen():document.documentElement.requestFullscreen();}
});
document.getElementById('stage').addEventListener('click',e=>{if(e.target.closest('a'))return;(e.clientX<innerWidth/3)?prev():next();});
const m=location.hash.match(/^#(\d+)(?:\.(\d+))?/);
slides[0].classList.add('on');
if(m){const i=Math.min(slides.length-1,Math.max(0,+m[1]-1));cur=i;slides[0].classList.remove('on');slides[i].classList.add('on');show(i,Math.min(+(m[2]||0),+slides[i].dataset.steps),false);} else show(0,0,false);
</script></body></html>
"##;

#[cfg(test)]
mod link_tests {
    use super::*;

    /// Rasters go out, once each, named by their content; SVG stays in.
    #[test]
    fn rasters_become_files_beside_the_page() {
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let png = b64(b"\x89PNG fake");
        let jpg = b64(b"\xff\xd8 fake");
        let svg = b64(b"<svg/>");
        let html = format!(
            "<image href=\"data:image/png;base64,{png}\"/><image href=\"data:image/jpeg;base64,{jpg}\"/><image href=\"data:image/png;base64,{png}\"/><image href=\"data:image/svg+xml;base64,{svg}\"/>"
        );
        let (page, files) = link_images(&html, "deck 1.assets");
        assert_eq!(files.len(), 2, "{files:?}");
        assert_eq!(files[0].1, b"\x89PNG fake");
        assert!(files[0].0.starts_with("deck 1.assets/") && files[0].0.ends_with(".png"));
        assert!(files[1].0.ends_with(".jpg"));
        assert!(!page.contains("image/png") && !page.contains("image/jpeg"), "{page}");
        assert!(page.contains("data:image/svg+xml;base64,"), "{page}");
        assert_eq!(page.matches("href=\"deck%201.assets/").count(), 3, "{page}");
        // The same bytes, the same name.
        assert_eq!(link_images(&html, "deck 1.assets").1[0].0, files[0].0);
    }
}
