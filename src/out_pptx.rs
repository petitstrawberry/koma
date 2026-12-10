//! PowerPoint backend: a deck to open, present and keep editing in PowerPoint
//! (or Keynote, LibreOffice, Google Slides).
//!
//! Each line of text becomes a text box of its own at the place the layout
//! engine gave it, in the fonts koma used, so the words stay words: they can
//! be corrected, searched and read aloud. PowerPoint shapes the text again,
//! so a line may come out a little longer or shorter than in the PDF; nothing
//! wraps or moves because of it. Formulas are drawn as outlines, which
//! PowerPoint cannot set. Rectangles, ellipses, lines and polygons become
//! PowerPoint shapes; pictures become pictures (SVG with a PNG beside it for
//! older readers); speaker notes become the slide's notes.
//!
//! Steps become click animations: what appears at a step appears on that
//! click, what fades (code lines a highlight leaves) takes that transparency.
//! Elements with the same id on consecutive slides are named `!!id` and the
//! later slide gets the Morph transition, which moves them as the HTML does.

use crate::base::{Color, Rect};
use crate::lir::*;
use crate::source::Diags;
use crate::text::Fonts;
use crate::view::{ImageData, ImageFormat, Role, Timeline};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::io::Write as _;

/// The canvas is in CSS pixels (1280 × 720 for 16:9), PowerPoint counts in
/// EMU: 914400 to the inch, 96 px to the inch, so 16:9 is PowerPoint's own
/// 13.333 × 7.5 in.
const EMU: f32 = 9525.0;

fn emu(v: f32) -> i64 {
    (v * EMU).round() as i64
}

/// Point size in hundredths, from px.
fn sz(px: f32) -> i64 {
    ((px * 0.75 * 100.0).round() as i64).clamp(100, 400000)
}

fn hex(c: Color) -> String {
    format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // XML 1.0 has no place for the other control characters.
            '\t' | '\n' | '\r' => o.push(ch),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => o.push(c),
        }
    }
    o
}

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

pub fn pptx(deck: &LDeck, fonts: &Fonts, diags: &mut Diags) -> Result<Vec<u8>, String> {
    let mut media = Media::default();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut used_fonts = BTreeSet::new();
    let mut morphs = 0;
    let mut clicks = 0;

    for (i, s) in deck.slides.iter().enumerate() {
        let n = i + 1;
        let morph = i > 0 && shares_key(&deck.slides[i - 1].root, &s.root);
        morphs += morph as usize;
        let mut w = SlideWriter { fonts, next_id: 2, rels: Vec::new(), media: &mut media, effects: Vec::new(), used_fonts: &mut used_fonts };
        let tree = w.slide(&s.root);
        clicks += w.effects.iter().filter(|e| e.step > 0).map(|e| e.step).collect::<BTreeSet<_>>().len();
        let timing = timing(&w.effects);
        let mut rels = String::new();
        rels.push_str("<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>");
        rels.push_str(&format!("<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide\" Target=\"../notesSlides/notesSlide{n}.xml\"/>"));
        for (id, target) in &w.rels {
            rels.push_str(&format!("<Relationship Id=\"{id}\" Type=\"{REL_IMAGE}\" Target=\"../media/{target}\"/>"));
        }
        let name = s.title.as_deref().map(|t| format!(" name=\"{}\"", esc(t))).unwrap_or_default();
        let xml = format!(
            "{XML}<p:sld {NS}><p:cSld{name}><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"{bg}\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{trans}{timing}</p:sld>",
            bg = hex(s.bg),
            trans = if morph { MORPH } else { "" },
        );
        parts.push((format!("ppt/slides/slide{n}.xml"), xml.into_bytes()));
        parts.push((format!("ppt/slides/_rels/slide{n}.xml.rels"), rels_doc(&rels).into_bytes()));
        parts.push((format!("ppt/notesSlides/notesSlide{n}.xml"), notes_slide(&s.notes).into_bytes()));
        parts.push((
            format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"),
            rels_doc(&format!("<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster\" Target=\"../notesMasters/notesMaster1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"../slides/slide{n}.xml\"/>")).into_bytes(),
        ));
    }

    let count = deck.slides.len();
    let (cx, cy) = (emu(deck.size.w), emu(deck.size.h));
    let sans = fonts.list.first().map(|f| f.name.clone()).unwrap_or_else(|| "Noto Sans JP".into());
    let theme = theme(&sans);

    // The package, its parts in the order readers expect.
    let mut ct = String::from("<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/><Default Extension=\"svg\" ContentType=\"image/svg+xml\"/>");
    let mut over = |part: &str, t: &str| write!(ct, "<Override PartName=\"/{part}\" ContentType=\"application/vnd.openxmlformats-{t}\"/>").unwrap();
    over("ppt/presentation.xml", "officedocument.presentationml.presentation.main+xml");
    over("ppt/presProps.xml", "officedocument.presentationml.presProps+xml");
    over("ppt/viewProps.xml", "officedocument.presentationml.viewProps+xml");
    over("ppt/tableStyles.xml", "officedocument.presentationml.tableStyles+xml");
    over("ppt/slideMasters/slideMaster1.xml", "officedocument.presentationml.slideMaster+xml");
    over("ppt/slideLayouts/slideLayout1.xml", "officedocument.presentationml.slideLayout+xml");
    over("ppt/notesMasters/notesMaster1.xml", "officedocument.presentationml.notesMaster+xml");
    over("ppt/theme/theme1.xml", "officedocument.theme+xml");
    over("ppt/theme/theme2.xml", "officedocument.theme+xml");
    for n in 1..=count {
        over(&format!("ppt/slides/slide{n}.xml"), "officedocument.presentationml.slide+xml");
        over(&format!("ppt/notesSlides/notesSlide{n}.xml"), "officedocument.presentationml.notesSlide+xml");
    }
    over("docProps/core.xml", "package.core-properties+xml");
    over("docProps/app.xml", "officedocument.extended-properties+xml");

    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), format!("{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">{ct}</Types>").into_bytes()),
        (
            "_rels/.rels".into(),
            rels_doc("<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"ppt/presentation.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/>").into_bytes(),
        ),
        ("docProps/core.xml".into(), core(deck).into_bytes()),
        ("docProps/app.xml".into(), format!("{XML}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>koma</Application><Slides>{count}</Slides><Notes>{count}</Notes></Properties>").into_bytes()),
    ];
    let mut prels = String::from("<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster\" Target=\"notesMasters/notesMaster1.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"theme/theme1.xml\"/><Relationship Id=\"rId4\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/presProps\" Target=\"presProps.xml\"/><Relationship Id=\"rId5\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/viewProps\" Target=\"viewProps.xml\"/><Relationship Id=\"rId6\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles\" Target=\"tableStyles.xml\"/>");
    let mut ids = String::new();
    for n in 1..=count {
        write!(prels, "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{n}.xml\"/>", n + 10).unwrap();
        write!(ids, "<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + n, n + 10).unwrap();
    }
    files.push((
        "ppt/presentation.xml".into(),
        format!("{XML}<p:presentation {NS} saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id=\"rId2\"/></p:notesMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"{cx}\" cy=\"{cy}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>").into_bytes(),
    ));
    files.push(("ppt/_rels/presentation.xml.rels".into(), rels_doc(&prels).into_bytes()));
    files.push(("ppt/presProps.xml".into(), format!("{XML}<p:presentationPr {NS}/>").into_bytes()));
    files.push(("ppt/viewProps.xml".into(), format!("{XML}<p:viewPr {NS}><p:normalViewPr><p:restoredLeft sz=\"15620\"/><p:restoredTop sz=\"94660\"/></p:normalViewPr><p:gridSpacing cx=\"76200\" cy=\"76200\"/></p:viewPr>").into_bytes()));
    files.push(("ppt/tableStyles.xml".into(), format!("{XML}<a:tblStyleLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" def=\"{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}\"/>").into_bytes()));
    files.push(("ppt/slideMasters/slideMaster1.xml".into(), MASTER.replace("{NS}", NS).into_bytes()));
    files.push((
        "ppt/slideMasters/_rels/slideMaster1.xml.rels".into(),
        rels_doc("<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"../theme/theme1.xml\"/>").into_bytes(),
    ));
    files.push(("ppt/slideLayouts/slideLayout1.xml".into(), format!("{XML}<p:sldLayout {NS} type=\"blank\" preserve=\"1\"><p:cSld name=\"Blank\">{EMPTY_TREE}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>").into_bytes()));
    files.push(("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), rels_doc("<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/>").into_bytes()));
    files.push(("ppt/notesMasters/notesMaster1.xml".into(), NOTES_MASTER.replace("{NS}", NS).into_bytes()));
    files.push(("ppt/notesMasters/_rels/notesMaster1.xml.rels".into(), rels_doc("<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"../theme/theme2.xml\"/>").into_bytes()));
    files.push(("ppt/theme/theme1.xml".into(), theme.clone().into_bytes()));
    files.push(("ppt/theme/theme2.xml".into(), theme.into_bytes()));
    files.extend(parts);
    for (name, bytes) in media.files {
        files.push((format!("ppt/media/{name}"), bytes));
    }

    let families: Vec<String> = used_fonts.into_iter().collect();
    if !families.is_empty() {
        diags.note(None, format!("pptx: text is set in {}; PowerPoint uses these where they are installed, and draws the lines again itself", families.join(", "))).hint("install the same fonts on the machine that shows the deck");
    }
    if clicks > 0 {
        diags.note(None, format!("pptx: {clicks} build step(s) became click animations"));
    }
    if morphs > 0 {
        diags.note(None, format!("pptx: {morphs} slide(s) morph elements that share an id"));
    }
    if !media.failed.is_empty() {
        diags.warn(None, format!("pptx: {} picture(s) could not be converted and were left out: {}", media.failed.len(), media.failed.join("; ")));
    }
    zip(&files).map_err(|e| format!("pptx: {e}"))
}

fn rels_doc(body: &str) -> String {
    format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{body}</Relationships>")
}

fn core(deck: &LDeck) -> String {
    let m = &deck.meta;
    let mut s = format!("{XML}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">");
    if !deck.title.is_empty() {
        write!(s, "<dc:title>{}</dc:title>", esc(&deck.title)).unwrap();
    }
    if !m.author.is_empty() {
        write!(s, "<dc:creator>{}</dc:creator>", esc(&m.author)).unwrap();
    }
    if !m.description.is_empty() {
        write!(s, "<dc:description>{}</dc:description>", esc(&m.description)).unwrap();
    }
    if !m.event.is_empty() {
        write!(s, "<cp:keywords>{}</cp:keywords>", esc(&m.event)).unwrap();
    }
    if let Some(d) = m.date {
        write!(s, "<dcterms:created xsi:type=\"dcterms:W3CDTF\">{}T00:00:00Z</dcterms:created>", d.iso()).unwrap();
    }
    s.push_str("<dc:language>ja-JP</dc:language></cp:coreProperties>");
    s
}

fn notes_slide(notes: &str) -> String {
    let mut paras = String::new();
    for line in notes.trim().lines() {
        if line.is_empty() {
            paras.push_str("<a:p><a:endParaRPr lang=\"ja-JP\"/></a:p>");
        } else {
            write!(paras, "<a:p><a:r><a:rPr lang=\"ja-JP\"/><a:t>{}</a:t></a:r></a:p>", esc(line)).unwrap();
        }
    }
    if paras.is_empty() {
        paras.push_str("<a:p><a:endParaRPr lang=\"ja-JP\"/></a:p>");
    }
    format!(
        "{XML}<p:notes {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"
    )
}

fn shares_key(a: &LNode, b: &LNode) -> bool {
    let mut ka = Vec::new();
    a.walk(&mut |n, _| ka.extend(n.key.clone()));
    let mut found = false;
    b.walk(&mut |n, _| found |= n.key.as_ref().is_some_and(|k| ka.contains(k)));
    found
}

/// Opacity of `a` and `b` together, at every step either changes.
fn compose(a: &Timeline, b: &Timeline) -> Timeline {
    let steps: BTreeSet<u32> = a.0.iter().chain(&b.0).map(|x| x.0).chain([0]).collect();
    let mut out: Vec<(u32, f32)> = Vec::new();
    for s in steps {
        let v = a.at(s) * b.at(s);
        if out.last().is_none_or(|l| (l.1 - v).abs() > 1e-4) {
            out.push((s, v));
        }
    }
    Timeline(out)
}

fn animated(t: &Timeline) -> bool {
    t.0.iter().any(|&(_, v)| (v - 1.0).abs() > 1e-4)
}

fn subtree_animated(n: &LNode) -> bool {
    n.children.iter().any(|c| animated(&c.op) || subtree_animated(c))
}

/// One change of one shape's visibility, on a click (`step` > 0) or as the
/// slide begins (0).
struct Effect {
    step: u32,
    spid: u32,
    kind: Kind,
}

enum Kind {
    Appear(f32),
    Hide,
    Opacity(f32),
}

fn effects_for(spid: u32, t: &Timeline, out: &mut Vec<Effect>) {
    let start = t.at(0);
    if start > 0.0 && start < 0.999 {
        out.push(Effect { step: 0, spid, kind: Kind::Opacity(start) });
    }
    let mut prev = start;
    for &(s, v) in &t.0 {
        if s == 0 || (v - prev).abs() < 1e-4 {
            continue;
        }
        let kind = if prev <= 0.001 {
            Kind::Appear(v)
        } else if v <= 0.001 {
            Kind::Hide
        } else {
            Kind::Opacity(v)
        };
        out.push(Effect { step: s, spid, kind });
        prev = v;
    }
}

/// The slide's animation: one click for each step, everything of that step
/// together. A shape hidden at the start has an entrance effect, which is
/// what keeps it hidden until its click.
fn timing(effects: &[Effect]) -> String {
    if effects.is_empty() {
        return String::new();
    }
    let mut id = 2;
    let mut next = || {
        id += 1;
        id
    };
    let steps: BTreeSet<u32> = effects.iter().map(|e| e.step).collect();
    let mut groups = String::new();
    for step in steps {
        let auto = step == 0;
        let outer = next();
        let inner = next();
        let mut body = String::new();
        for (i, e) in effects.iter().filter(|e| e.step == step).enumerate() {
            let node = match (auto, i) {
                (true, _) => "withEffect",
                (false, 0) => "clickEffect",
                _ => "withEffect",
            };
            let (preset, class, sets) = match e.kind {
                Kind::Appear(v) => {
                    let mut s = set(next(), e.spid, "style.visibility", "visible", "1");
                    if v < 0.999 {
                        s.push_str(&set(next(), e.spid, "style.opacity", &format!("{v:.2}"), "indefinite"));
                    }
                    (1, "entr", s)
                }
                Kind::Hide => (1, "exit", set(next(), e.spid, "style.visibility", "hidden", "1")),
                Kind::Opacity(v) => (9, "emph", set(next(), e.spid, "style.opacity", &format!("{v:.2}"), "indefinite")),
            };
            let eid = next();
            write!(
                body,
                "<p:par><p:cTn id=\"{eid}\" presetID=\"{preset}\" presetClass=\"{class}\" presetSubtype=\"0\" fill=\"hold\" nodeType=\"{node}\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>{sets}</p:childTnLst></p:cTn></p:par>"
            )
            .unwrap();
        }
        let start = if auto { "<p:cond delay=\"indefinite\"/><p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"2\"/></p:cond>" } else { "<p:cond delay=\"indefinite\"/>" };
        write!(
            groups,
            "<p:par><p:cTn id=\"{outer}\" fill=\"hold\"><p:stCondLst>{start}</p:stCondLst><p:childTnLst><p:par><p:cTn id=\"{inner}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>{body}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"
        )
        .unwrap();
    }
    format!(
        "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst><p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"2\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst>{groups}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt=\"onPrev\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt=\"onNext\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
    )
}

fn set(id: u32, spid: u32, attr: &str, val: &str, dur: &str) -> String {
    format!(
        "<p:set><p:cBhvr><p:cTn id=\"{id}\" dur=\"{dur}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"{spid}\"/></p:tgtEl><p:attrNameLst><p:attrName>{attr}</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val=\"{val}\"/></p:to></p:set>"
    )
}

/// Pictures, each stored once however often it is used.
#[derive(Default)]
struct Media {
    files: Vec<(String, Vec<u8>)>,
    /// Content hash → the stored names (the picture, and its SVG if any).
    seen: HashMap<u64, (String, Option<String>)>,
    failed: Vec<String>,
}

impl Media {
    fn add(&mut self, img: &ImageData, r: Rect) -> Option<(String, Option<String>)> {
        let key = fnv1a(&img.bytes) ^ (r.w.to_bits() as u64) << 7 ^ (r.h.to_bits() as u64) << 31;
        if let Some(v) = self.seen.get(&key) {
            return Some(v.clone());
        }
        let n = self.files.len() + 1;
        let stored = match img.format {
            ImageFormat::Png => Some((format!("image{n}.png"), img.bytes.to_vec(), None)),
            ImageFormat::Jpeg => Some((format!("image{n}.jpeg"), img.bytes.to_vec(), None)),
            ImageFormat::Gif => Some((format!("image{n}.gif"), img.bytes.to_vec(), None)),
            ImageFormat::Webp => match webp_to_png(&img.bytes) {
                Ok(png) => Some((format!("image{n}.png"), png, None)),
                Err(e) => {
                    self.failed.push(format!("webp: {e}"));
                    None
                }
            },
            ImageFormat::Svg => {
                let tree = img.svg.as_ref()?;
                match svg_to_png(tree, r) {
                    Ok(png) => Some((format!("image{n}.png"), png, Some(tree.to_string(&usvg::WriteOptions::default()).into_bytes()))),
                    Err(e) => {
                        self.failed.push(format!("svg: {e}"));
                        None
                    }
                }
            }
        }?;
        let (name, bytes, svg) = stored;
        self.files.push((name.clone(), bytes));
        let svg_name = svg.map(|b| {
            let s = format!("image{n}.svg");
            self.files.push((s.clone(), b));
            s
        });
        self.seen.insert(key, (name.clone(), svg_name.clone()));
        Some((name, svg_name))
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The picture for readers without SVG, at twice the size it is drawn.
fn svg_to_png(tree: &usvg::Tree, r: Rect) -> Result<Vec<u8>, String> {
    let scale = (2.0f32).min(4096.0 / r.w.max(r.h).max(1.0));
    let (w, h) = (((r.w * scale).round() as u32).max(1), ((r.h * scale).round() as u32).max(1));
    let mut pix = resvg::tiny_skia::Pixmap::new(w, h).ok_or("empty picture")?;
    let ts = tree.size();
    let t = resvg::tiny_skia::Transform::from_scale(w as f32 / ts.width(), h as f32 / ts.height());
    resvg::render(tree, t, &mut pix.as_mut());
    pix.encode_png().map_err(|e| e.to_string())
}

fn webp_to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (w, h) = d.dimensions();
    let alpha = d.has_alpha();
    let mut buf = vec![0; d.output_buffer_size().ok_or("too large")?];
    d.read_image(&mut buf).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&buf).map_err(|e| e.to_string())?;
    wr.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// The extent of what has been drawn, to size the groups around it.
#[derive(Clone, Copy)]
struct Bounds(f32, f32, f32, f32);

impl Bounds {
    const NONE: Bounds = Bounds(f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    fn add(&mut self, r: Rect) {
        self.0 = self.0.min(r.x);
        self.1 = self.1.min(r.y);
        self.2 = self.2.max(r.right());
        self.3 = self.3.max(r.bottom());
    }
    fn join(&mut self, b: Bounds) {
        if !b.empty() {
            self.add(b.rect());
        }
    }
    fn empty(&self) -> bool {
        self.0 > self.2
    }
    fn rect(&self) -> Rect {
        Rect::new(self.0, self.1, self.2 - self.0, self.3 - self.1)
    }
}

fn xfrm(r: Rect) -> String {
    format!("<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>", emu(r.x), emu(r.y), emu(r.w).max(1), emu(r.h).max(1))
}

fn solid(c: Color) -> String {
    format!("<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>", hex(c))
}

fn line(stroke: Option<(Color, f32)>) -> String {
    match stroke {
        Some((c, w)) => format!("<a:ln w=\"{}\">{}</a:ln>", emu(w), solid(c)),
        None => "<a:ln><a:noFill/></a:ln>".into(),
    }
}

struct SlideWriter<'a> {
    fonts: &'a Fonts,
    next_id: u32,
    /// The slide's pictures: relationship id, file under media/.
    rels: Vec<(String, String)>,
    media: &'a mut Media,
    effects: Vec<Effect>,
    used_fonts: &'a mut BTreeSet<String>,
}

impl SlideWriter<'_> {
    fn id(&mut self) -> u32 {
        let i = self.next_id;
        self.next_id += 1;
        i
    }

    fn rel(&mut self, target: &str) -> String {
        if let Some((id, _)) = self.rels.iter().find(|(_, t)| t == target) {
            return id.clone();
        }
        let id = format!("rId{}", self.rels.len() + 3);
        self.rels.push((id.clone(), target.to_string()));
        id
    }

    fn slide(&mut self, root: &LNode) -> String {
        let mut out = String::new();
        let mut b = Bounds::NONE;
        self.node(root, &Timeline::constant(), &mut out, &mut b, None);
        out
    }

    /// Draw `n`, which shows with opacity `inherited` × its own. A node whose
    /// opacity changes, or that has an id, becomes a group, so one effect
    /// (or one Morph name) covers all of it; PowerPoint cannot animate inside
    /// a group, so a node with animated parts lends its timeline to them
    /// instead.
    fn node(&mut self, n: &LNode, inherited: &Timeline, out: &mut String, bounds: &mut Bounds, alt: Option<&str>) {
        let eff = compose(inherited, &n.op);
        let figure_alt;
        let alt = if matches!(n.role, Role::Figure | Role::Diagram | Role::Formula) {
            figure_alt = alt_text(n);
            Some(figure_alt.as_str())
        } else {
            alt
        };
        let whole = !subtree_animated(n);
        if eff.0.iter().all(|&(_, v)| v <= 0.001) {
            return;
        }
        let group = (whole && (animated(&eff) || n.key.is_some())) || (!whole && animated(&eff) && !n.prims.is_empty());
        if !group {
            self.prims(n, out, bounds, alt);
            for c in &n.children {
                self.node(c, &eff, out, bounds, alt);
            }
            return;
        }
        let gid = self.id();
        let mut inner = String::new();
        let mut b = Bounds::NONE;
        self.prims(n, &mut inner, &mut b, alt);
        if whole {
            let constant = Timeline::constant();
            for c in &n.children {
                self.node(c, &constant, &mut inner, &mut b, alt);
            }
        }
        if !b.empty() {
            let name = match (&n.key, whole) {
                (Some(k), true) => format!("!!{k}"),
                _ => format!("{} {gid}", n.role.name()),
            };
            let descr = alt.filter(|a| !a.is_empty()).map(|a| format!(" descr=\"{}\"", esc(a))).unwrap_or_default();
            let r = b.rect();
            let (off, ext) = (format!("<a:off x=\"{}\" y=\"{}\"/>", emu(r.x), emu(r.y)), format!("<a:ext cx=\"{}\" cy=\"{}\"/>", emu(r.w).max(1), emu(r.h).max(1)));
            write!(
                out,
                "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{gid}\" name=\"{}\"{descr}/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm>{off}{ext}<a:chOff x=\"{}\" y=\"{}\"/><a:chExt cx=\"{}\" cy=\"{}\"/></a:xfrm></p:grpSpPr>{inner}</p:grpSp>",
                esc(&name),
                emu(r.x),
                emu(r.y),
                emu(r.w).max(1),
                emu(r.h).max(1)
            )
            .unwrap();
            bounds.join(b);
            effects_for(gid, &eff, &mut self.effects);
        }
        if !whole {
            for c in &n.children {
                self.node(c, &eff, out, bounds, alt);
            }
        }
    }

    fn prims(&mut self, n: &LNode, out: &mut String, b: &mut Bounds, alt: Option<&str>) {
        let mut i = 0;
        while i < n.prims.len() {
            match &n.prims[i] {
                Prim::Glyphs(run) if run.math => {
                    // A formula's glyphs in one shape per colour.
                    let mut j = i;
                    let mut runs = Vec::new();
                    while let Some(Prim::Glyphs(r)) = n.prims.get(j) {
                        if !r.math || r.color != run.color {
                            break;
                        }
                        runs.push(r);
                        j += 1;
                    }
                    self.outlines(&runs, out, b, alt);
                    i = j;
                }
                Prim::Glyphs(_) => {
                    // Runs that continue one another on a line share a box.
                    let mut line: Vec<&GlyphRun> = Vec::new();
                    let mut j = i;
                    while let Some(Prim::Glyphs(r)) = n.prims.get(j) {
                        if r.math {
                            break;
                        }
                        if line.last().is_some_and(|last| (last.y - r.y).abs() > 0.01 || (last.x + run_width(last) - r.x).abs() > 0.5) {
                            self.text(&line, out, b);
                            line.clear();
                        }
                        line.push(r);
                        j += 1;
                    }
                    self.text(&line, out, b);
                    i = j;
                }
                p => {
                    self.prim(p, out, b, alt);
                    i += 1;
                }
            }
        }
    }

    fn text(&mut self, runs: &[&GlyphRun], out: &mut String, b: &mut Bounds) {
        let runs: Vec<&&GlyphRun> = runs.iter().collect();
        if runs.iter().all(|r| r.text.trim().is_empty()) {
            return;
        }
        let first = runs[0];
        let asc = runs.iter().map(|r| self.fonts.list[r.font].ascent * r.size).fold(0.0, f32::max);
        let desc = runs.iter().map(|r| self.fonts.list[r.font].descent * r.size).fold(0.0, f32::max);
        let w: f32 = runs.iter().map(|r| run_width(r)).sum();
        let r = Rect::new(first.x, first.y - asc, w.max(1.0), asc + desc);
        let id = self.id();
        let mut body = String::new();
        for run in &runs {
            let fe = &self.fonts.list[run.font];
            self.used_fonts.insert(fe.name.clone());
            let bold = if fe.face.weight().to_number() >= 600 { " b=\"1\"" } else { "" };
            let face = esc(&fe.name);
            write!(
                body,
                "<a:r><a:rPr lang=\"ja-JP\" altLang=\"en-US\" sz=\"{}\"{bold} dirty=\"0\">{}<a:latin typeface=\"{face}\"/><a:ea typeface=\"{face}\"/><a:cs typeface=\"{face}\"/></a:rPr><a:t>{}</a:t></a:r>",
                sz(run.size),
                solid(run.color),
                esc(&run.text)
            )
            .unwrap();
        }
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let name: String = text.trim().chars().take(30).collect();
        write!(
            out,
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" rtlCol=\"0\" anchor=\"t\"><a:noAutofit/></a:bodyPr><a:lstStyle/><a:p><a:pPr><a:lnSpc><a:spcPct val=\"100000\"/></a:lnSpc></a:pPr>{body}</a:p></p:txBody></p:sp>",
            esc(&name),
            xfrm(r)
        )
        .unwrap();
        b.add(r);
    }

    /// Glyphs as filled outlines, exactly where the layout put them.
    fn outlines(&mut self, runs: &[&GlyphRun], out: &mut String, b: &mut Bounds, alt: Option<&str>) {
        let mut segs: Vec<Seg> = Vec::new();
        let mut ext = Bounds::NONE;
        for run in runs {
            let fe = &self.fonts.list[run.font];
            let k = run.size / fe.upem;
            for g in &run.glyphs {
                let (ox, oy) = (run.x + g.pen + g.dx, run.y - g.dy);
                let mut p = Outline { segs: Vec::new(), ox, oy, k };
                if fe.face.outline_glyph(rustybuzz::ttf_parser::GlyphId(g.id), &mut p).is_some() {
                    for s in &p.segs {
                        for (x, y) in s.points() {
                            ext.add(Rect::new(x, y, 0.0, 0.0));
                        }
                    }
                    segs.extend(p.segs);
                }
            }
        }
        if segs.is_empty() || ext.empty() {
            return;
        }
        let r = ext.rect();
        let (w, h) = (emu(r.w).max(1), emu(r.h).max(1));
        let pt = |x: f32, y: f32| format!("<a:pt x=\"{}\" y=\"{}\"/>", emu(x - r.x), emu(y - r.y));
        let mut path = String::new();
        for s in &segs {
            match *s {
                Seg::Move(x, y) => write!(path, "<a:moveTo>{}</a:moveTo>", pt(x, y)),
                Seg::Line(x, y) => write!(path, "<a:lnTo>{}</a:lnTo>", pt(x, y)),
                Seg::Quad(x1, y1, x, y) => write!(path, "<a:quadBezTo>{}{}</a:quadBezTo>", pt(x1, y1), pt(x, y)),
                Seg::Cubic(x1, y1, x2, y2, x, y) => write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(x1, y1), pt(x2, y2), pt(x, y)),
                Seg::Close => write!(path, "<a:close/>"),
            }
            .unwrap();
        }
        let id = self.id();
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let descr = alt.unwrap_or(&text);
        write!(
            out,
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"formula {id}\" descr=\"{}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst><a:path w=\"{w}\" h=\"{h}\">{path}</a:path></a:pathLst></a:custGeom>{}<a:ln><a:noFill/></a:ln></p:spPr></p:sp>",
            esc(descr),
            xfrm(r),
            solid(runs[0].color)
        )
        .unwrap();
        b.add(r);
    }

    #[allow(clippy::too_many_arguments)]
    fn shape(&mut self, name: &str, r: Rect, geom: &str, fill: Option<Color>, stroke: Option<(Color, f32)>, out: &mut String, b: &mut Bounds) {
        let id = self.id();
        let fill = fill.map(solid).unwrap_or_else(|| "<a:noFill/>".into());
        write!(out, "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}{geom}{fill}{}</p:spPr></p:sp>", xfrm(r), line(stroke)).unwrap();
        let grow = stroke.map_or(0.0, |s| s.1 / 2.0);
        b.add(Rect::new(r.x - grow, r.y - grow, r.w + 2.0 * grow, r.h + 2.0 * grow));
    }

    fn prim(&mut self, p: &Prim, out: &mut String, b: &mut Bounds, alt: Option<&str>) {
        match p {
            Prim::Rect { r, fill, stroke, radius } => {
                if r.w <= 0.0 || r.h <= 0.0 {
                    return;
                }
                let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
                let geom = if rad > 0.01 {
                    format!("<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val {}\"/></a:avLst></a:prstGeom>", ((rad / r.w.min(r.h)) * 100000.0).round().min(50000.0) as i64)
                } else {
                    "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>".into()
                };
                self.shape("rect", *r, &geom, *fill, *stroke, out, b);
            }
            Prim::Ellipse { r, fill, stroke } => self.shape("ellipse", *r, "<a:prstGeom prst=\"ellipse\"><a:avLst/></a:prstGeom>", *fill, *stroke, out, b),
            Prim::Line { a, b: e, color, width } => {
                let r = Rect::new(a.0.min(e.0), a.1.min(e.1), (a.0 - e.0).abs(), (a.1 - e.1).abs());
                let flip = format!("{}{}", if e.0 < a.0 { " flipH=\"1\"" } else { "" }, if e.1 < a.1 { " flipV=\"1\"" } else { "" });
                let id = self.id();
                write!(
                    out,
                    "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"{id}\" name=\"line {id}\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm{flip}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"line\"><a:avLst/></a:prstGeom><a:ln w=\"{}\" cap=\"rnd\">{}</a:ln></p:spPr></p:cxnSp>",
                    emu(r.x),
                    emu(r.y),
                    emu(r.w),
                    emu(r.h),
                    emu(*width),
                    solid(*color)
                )
                .unwrap();
                let g = width / 2.0;
                b.add(Rect::new(r.x - g, r.y - g, r.w + 2.0 * g, r.h + 2.0 * g));
            }
            Prim::Poly { pts, fill } => {
                if pts.len() < 3 {
                    return;
                }
                let mut ext = Bounds::NONE;
                for &(x, y) in pts {
                    ext.add(Rect::new(x, y, 0.0, 0.0));
                }
                let r = ext.rect();
                let mut path = String::new();
                for (i, &(x, y)) in pts.iter().enumerate() {
                    let tag = if i == 0 { "moveTo" } else { "lnTo" };
                    write!(path, "<a:{tag}><a:pt x=\"{}\" y=\"{}\"/></a:{tag}>", emu(x - r.x), emu(y - r.y)).unwrap();
                }
                let geom = format!("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst><a:path w=\"{}\" h=\"{}\">{path}<a:close/></a:path></a:pathLst></a:custGeom>", emu(r.w).max(1), emu(r.h).max(1));
                self.shape("shape", r, &geom, Some(*fill), None, out, b);
            }
            Prim::Image { r, img } => {
                let Some((png, svg)) = self.media.add(img, *r) else { return };
                let rid = self.rel(&png);
                let ext = match svg {
                    Some(s) => format!("<a:extLst><a:ext uri=\"{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}\"><asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"{}\"/></a:ext></a:extLst>", self.rel(&s)),
                    None => String::new(),
                };
                let id = self.id();
                let descr = alt.filter(|a| !a.is_empty()).map(|a| format!(" descr=\"{}\"", esc(a))).unwrap_or_default();
                write!(
                    out,
                    "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"picture {id}\"{descr}/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{rid}\">{ext}</a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
                    xfrm(*r)
                )
                .unwrap();
                b.add(*r);
            }
            Prim::Glyphs(_) => unreachable!("glyphs are drawn by runs"),
        }
    }
}

fn run_width(r: &GlyphRun) -> f32 {
    r.glyphs.last().map_or(0.0, |g| g.pen + g.adv)
}

fn alt_text(n: &LNode) -> String {
    let mut parts = Vec::new();
    n.walk(&mut |c, _| parts.extend(c.text.clone()));
    parts.join(" / ")
}

enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

impl Seg {
    /// Every point, control points too: the outline stays inside them.
    fn points(&self) -> Vec<(f32, f32)> {
        match *self {
            Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
            Seg::Quad(a, b, x, y) => vec![(a, b), (x, y)],
            Seg::Cubic(a, b, c, d, x, y) => vec![(a, b), (c, d), (x, y)],
            Seg::Close => Vec::new(),
        }
    }
}

struct Outline {
    segs: Vec<Seg>,
    ox: f32,
    oy: f32,
    k: f32,
}

impl Outline {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        (self.ox + x * self.k, self.oy - y * self.k)
    }
}

impl rustybuzz::ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.segs.push(Seg::Move(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.segs.push(Seg::Line(x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b) = self.p(x1, y1);
        let (x, y) = self.p(x, y);
        self.segs.push(Seg::Quad(a, b, x, y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b) = self.p(x1, y1);
        let (c, d) = self.p(x2, y2);
        let (x, y) = self.p(x, y);
        self.segs.push(Seg::Cubic(a, b, c, d, x, y));
    }
    fn close(&mut self) {
        self.segs.push(Seg::Close);
    }
}

const EMPTY_TREE: &str = "<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr></p:spTree>";

const MORPH: &str = "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:p159=\"http://schemas.microsoft.com/office/powerpoint/2015/09/main\" Requires=\"p159\"><p:transition spd=\"slow\"><p159:morph option=\"byObject\"/></p:transition></mc:Choice><mc:Fallback><p:transition spd=\"slow\"><p:fade/></p:transition></mc:Fallback></mc:AlternateContent>";

const MASTER: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>",
    "<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld>",
    "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>",
    "<p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst>",
    "<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr lang=\"ja-JP\"/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr lang=\"ja-JP\"/></a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr lang=\"ja-JP\"/></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"
);

const NOTES_MASTER: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:notesMaster {NS}><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg><p:spTree>",
    "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>",
    "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr>",
    "<p:spPr><a:xfrm><a:off x=\"381000\" y=\"685800\"/><a:ext cx=\"6096000\" cy=\"3429000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln w=\"12700\"><a:solidFill><a:prstClr val=\"black\"/></a:solidFill></a:ln></p:spPr></p:sp>",
    "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" sz=\"quarter\" idx=\"3\"/></p:nvPr></p:nvSpPr>",
    "<p:spPr><a:xfrm><a:off x=\"685800\" y=\"4400550\"/><a:ext cx=\"5486400\" cy=\"3600450\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr>",
    "<p:txBody><a:bodyPr vert=\"horz\" lIns=\"91440\" tIns=\"45720\" rIns=\"91440\" bIns=\"45720\" rtlCol=\"0\"/><a:lstStyle/><a:p><a:endParaRPr lang=\"ja-JP\"/></a:p></p:txBody></p:sp></p:spTree></p:cSld>",
    "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>",
    "<p:notesStyle><a:lvl1pPr marL=\"0\" algn=\"l\" rtl=\"0\"><a:defRPr sz=\"1200\" kern=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/></a:defRPr></a:lvl1pPr></p:notesStyle></p:notesMaster>"
);

fn theme(sans: &str) -> String {
    let f = esc(sans);
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let ln = |w: u32| format!("<a:ln w=\"{w}\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:prstDash val=\"solid\"/><a:miter lim=\"800000\"/></a:ln>");
    format!(
        "{XML}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"koma\"><a:themeElements>\
<a:clrScheme name=\"koma\"><a:dk1><a:srgbClr val=\"000000\"/></a:dk1><a:lt1><a:srgbClr val=\"FFFFFF\"/></a:lt1><a:dk2><a:srgbClr val=\"44546A\"/></a:dk2><a:lt2><a:srgbClr val=\"E7E6E6\"/></a:lt2>\
<a:accent1><a:srgbClr val=\"4472C4\"/></a:accent1><a:accent2><a:srgbClr val=\"ED7D31\"/></a:accent2><a:accent3><a:srgbClr val=\"A5A5A5\"/></a:accent3><a:accent4><a:srgbClr val=\"FFC000\"/></a:accent4><a:accent5><a:srgbClr val=\"5B9BD5\"/></a:accent5><a:accent6><a:srgbClr val=\"70AD47\"/></a:accent6>\
<a:hlink><a:srgbClr val=\"0563C1\"/></a:hlink><a:folHlink><a:srgbClr val=\"954F72\"/></a:folHlink></a:clrScheme>\
<a:fontScheme name=\"koma\"><a:majorFont><a:latin typeface=\"{f}\"/><a:ea typeface=\"{f}\"/><a:cs typeface=\"\"/></a:majorFont><a:minorFont><a:latin typeface=\"{f}\"/><a:ea typeface=\"{f}\"/><a:cs typeface=\"\"/></a:minorFont></a:fontScheme>\
<a:fmtScheme name=\"koma\"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{}{}{}</a:lnStyleLst>\
<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>\
<a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>",
        ln(6350),
        ln(12700),
        ln(19050)
    )
}

/// A ZIP archive of `files`, deflated, with fixed dates so the same deck
/// gives the same bytes.
fn zip(files: &[(String, Vec<u8>)]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let crc = crc32fast::hash(data);
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(data)?;
        let packed = enc.finish()?;
        let (method, body): (u16, &[u8]) = if packed.len() < data.len() { (8, &packed) } else { (0, data) };
        let offset = out.len() as u32;
        let head = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend(sig.to_le_bytes());
            if central {
                h.extend(20u16.to_le_bytes());
            }
            h.extend(20u16.to_le_bytes()); // version needed
            h.extend(0x0800u16.to_le_bytes()); // names in UTF-8
            h.extend(method.to_le_bytes());
            h.extend(0u16.to_le_bytes()); // time
            h.extend(0x21u16.to_le_bytes()); // 1980-01-01
            h.extend(crc.to_le_bytes());
            h.extend((body.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes()); // extra
            if central {
                h.extend(0u16.to_le_bytes()); // comment
                h.extend(0u16.to_le_bytes()); // disk
                h.extend(0u16.to_le_bytes()); // internal attributes
                h.extend(0u32.to_le_bytes()); // external attributes
                h.extend(offset.to_le_bytes());
            }
            h.extend(name.as_bytes());
            h
        };
        out.extend(head(0x0403_4b50, false));
        out.extend(body);
        central.extend(head(0x0201_4b50, true));
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}
