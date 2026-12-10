//! PDF backend: real, selectable text with embedded font subsets, a document
//! outline from slide titles, and a tagged structure tree built from roles.
//!
//! Steps become pages. Only the last page of each slide is tagged; the earlier
//! build-up pages are marked as artifacts so assistive technology reads each
//! slide once.

use crate::base::{Color, Rect};
use crate::lir::*;
use crate::source::Diags;
use crate::text::Fonts;
use crate::view::{ImageFormat, Role};
use krilla::action::LinkAction;
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::surface::Surface;
use krilla::tagging::{Artifact, TableHeaderScope, ArtifactType, ContentTag, ListNumbering, Node as TNode, SpanTag, Tag, TagGroup, TagKind, TagTree};
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::Document;
use std::num::NonZeroU16;

pub struct PdfOptions {
    pub handout: bool,
}

pub fn pdf(deck: &LDeck, fonts: &Fonts, opts: &PdfOptions, diags: &mut Diags) -> Result<Vec<u8>, String> {
    let mut doc = Document::new();
    let kfonts: Vec<Font> = fonts.list.iter().map(|f| Font::new(f.data.into(), f.index).expect("font")).collect();
    let mut outline = Outline::new();
    let mut tree = TagTree::new().with_lang(Some("ja".into()));
    let mut page_index = 0;
    let mut expanded = 0;
    let mut morphs = 0;

    for (si, s) in deck.slides.iter().enumerate() {
        let steps: Vec<u32> = if opts.handout { vec![s.steps] } else { (0..=s.steps).collect() };
        expanded += steps.len().saturating_sub(1);
        if si > 0 {
            morphs += count_shared_keys(&deck.slides[si - 1].root, &s.root);
        }
        outline.push_child(OutlineNode::new(
            s.title.clone().unwrap_or_else(|| format!("Slide {}", s.number)),
            XyzDestination::new(page_index, Point::from_xy(0.0, 0.0)),
        ));
        for &step in &steps {
            let canonical = step == s.steps;
            let mut page = doc.start_page_with(PageSettings::from_wh(deck.size.w, deck.size.h).unwrap());
            let mut surface = page.surface();
            let mut ctx = Ctx { fonts: &kfonts, step, tagged: canonical, links: Vec::new() };
            let nodes = ctx.node(&mut surface, &s.root, 1.0, false);
            surface.finish();
            for (r, url) in ctx.links {
                if let Some(rect) = krilla::geom::Rect::from_xywh(r.x, r.y, r.w, r.h) {
                    let link = LinkAnnotation::new(rect, Target::Action(LinkAction::new(url.clone()).into()));
                    page.add_annotation(Annotation::new_link(link, Some(url)));
                }
            }
            page.finish();
            if canonical {
                let mut sec = TagGroup::new(Tag::Section);
                for n in nodes {
                    sec.push(n);
                }
                tree.push(sec);
            }
            page_index += 1;
        }
    }

    doc.set_outline(outline);
    doc.set_tag_tree(tree);
    let mut md = Metadata::new().language("ja".into());
    if !deck.title.is_empty() {
        md = md.title(deck.title.clone());
    }
    if !deck.meta.author.is_empty() {
        md = md.authors(vec![deck.meta.author.clone()]);
    }
    if !deck.meta.description.is_empty() {
        md = md.description(deck.meta.description.clone());
    }
    if !deck.meta.event.is_empty() {
        md = md.keywords(vec![deck.meta.event.clone()]);
    }
    if let Some(d) = deck.meta.date {
        md = md.creation_date(krilla::metadata::DateTime::new(d.year).month(d.month).day(d.day));
    }
    doc.set_metadata(md);
    if expanded > 0 {
        diags.note(None, format!("pdf: {expanded} build steps were expanded into extra pages{}", if opts.handout { "" } else { " (use --handout for one page per slide)" }));
    }
    if morphs > 0 && !opts.handout {
        diags.note(None, format!("pdf: {morphs} shared-id transition(s) become plain page changes; PDF cannot animate them"));
    }
    doc.finish().map_err(|e| format!("pdf: {e:?}"))
}

fn count_shared_keys(a: &LNode, b: &LNode) -> usize {
    let mut ka = Vec::new();
    a.walk(&mut |n, _| {
        if let Some(k) = &n.key {
            ka.push(k.clone());
        }
    });
    let mut c = 0;
    b.walk(&mut |n, _| {
        if n.key.as_ref().map_or(false, |k| ka.contains(k)) {
            c += 1;
        }
    });
    c
}

struct Ctx<'a> {
    fonts: &'a [Font],
    step: u32,
    tagged: bool,
    /// The links on the page drawn so far: their areas and where they lead.
    links: Vec<(Rect, String)>,
}

fn rgbc(c: Color) -> rgb::Color {
    rgb::Color::new(c.r, c.g, c.b)
}

fn rounded(r: Rect, rad: f32) -> Option<krilla::geom::Path> {
    let mut pb = PathBuilder::new();
    let rad = rad.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    if rad <= 0.01 {
        pb.push_rect(krilla::geom::Rect::from_xywh(r.x, r.y, r.w.max(0.01), r.h.max(0.01))?);
    } else {
        let k = 0.5523 * rad;
        let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
        pb.move_to(x0 + rad, y0);
        pb.line_to(x1 - rad, y0);
        pb.cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad);
        pb.line_to(x1, y1 - rad);
        pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
        pb.line_to(x0 + rad, y1);
        pb.cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad);
        pb.line_to(x0, y0 + rad);
        pb.cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0);
        pb.close();
    }
    pb.finish()
}

fn ellipse(r: Rect) -> Option<krilla::geom::Path> {
    let (cx, cy, rx, ry) = (r.cx(), r.cy(), r.w / 2.0, r.h / 2.0);
    let (kx, ky) = (0.5523 * rx, 0.5523 * ry);
    let mut pb = PathBuilder::new();
    pb.move_to(cx + rx, cy);
    pb.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    pb.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    pb.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    pb.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    pb.close();
    pb.finish()
}

fn fill(c: Color) -> Fill {
    Fill { paint: rgbc(c).into(), opacity: NormalizedF32::ONE, rule: Default::default() }
}

fn stroke(c: Color, w: f32) -> Stroke {
    Stroke { paint: rgbc(c).into(), width: w, ..Default::default() }
}

/// What a role becomes in the PDF structure tree.
enum Map {
    Group(TagKind),
    /// Contributes its content to the parent group.
    Transparent,
    /// Decoration: drawn, never read.
    Artifact,
}

fn map_role(n: &LNode) -> Map {
    match n.role {
        Role::Title => Map::Group(Tag::Hn(NonZeroU16::new(1).unwrap(), n.text.clone()).into()),
        Role::Heading(l) => Map::Group(Tag::Hn(NonZeroU16::new(l as u16).unwrap(), n.text.clone()).into()),
        Role::Paragraph | Role::Subtitle | Role::Label | Role::Footnote => Map::Group(Tag::P.into()),
        Role::Caption => Map::Group(Tag::Caption.into()),
        Role::List => Map::Group(Tag::L(ListNumbering::None).into()),
        Role::ListItem => Map::Group(Tag::LI.into()),
        Role::Marker => Map::Group(Tag::Lbl.into()),
        Role::Code => Map::Group(Tag::Code.into()),
        Role::Table => Map::Group(Tag::Table.into()),
        Role::TableHead | Role::TableRow => Map::Group(Tag::TR.into()),
        Role::TableHeaderCell => Map::Group(Tag::TH(TableHeaderScope::Column).into()),
        Role::TableCell => Map::Group(Tag::TD.into()),
        Role::Quote => Map::Group(Tag::BlockQuote.into()),
        Role::Callout => Map::Group(Tag::Note.into()),
        Role::Figure | Role::Diagram => Map::Group(Tag::Figure(Some(alt_text(n))).into()),
        Role::Formula => Map::Group(Tag::Formula(Some(alt_text(n))).into()),
        Role::Decoration => Map::Artifact,
        _ => Map::Transparent,
    }
}

fn alt_text(n: &LNode) -> String {
    let mut parts = Vec::new();
    n.walk(&mut |c, _| {
        if let Some(t) = &c.text {
            parts.push(t.clone());
        }
    });
    parts.join(" / ")
}

impl Ctx<'_> {
    /// Draw `n` and return the structure nodes it contributes.
    fn node(&mut self, s: &mut Surface, n: &LNode, parent: f32, in_artifact: bool) -> Vec<TNode> {
        let o = parent * n.op.at(self.step);
        if o <= 0.001 {
            return Vec::new();
        }
        let local = n.op.at(self.step);
        if local < 0.999 {
            s.push_opacity(NormalizedF32::new(local.clamp(0.0, 1.0)).unwrap());
        }
        let map = if self.tagged && !in_artifact { map_role(n) } else { Map::Artifact };
        let artifact = in_artifact || matches!(map, Map::Artifact) || !self.tagged;
        let mut leaves = Vec::new();
        for p in &n.prims {
            if let Some(id) = self.prim(s, p, artifact, n.role) {
                leaves.push(TNode::Leaf(id));
            }
        }
        let mut kids = Vec::new();
        for c in &n.children {
            kids.extend(self.node(s, c, o, artifact));
        }
        if local < 0.999 {
            s.pop();
        }
        match map {
            Map::Artifact => Vec::new(),
            Map::Transparent => leaves.into_iter().chain(kids).collect(),
            Map::Group(tag) => {
                let mut g = TagGroup::new(tag);
                if n.role == Role::ListItem {
                    // LI = Lbl + LBody
                    let mut body = TagGroup::new(Tag::LBody);
                    for k in kids {
                        match &k {
                            TNode::Group(g2) if matches!(g2.tag, TagKind::Lbl(_)) => g.push(k),
                            _ => body.push(k),
                        }
                    }
                    for l in leaves {
                        body.push(l);
                    }
                    g.push(body);
                } else {
                    for l in leaves.into_iter().chain(kids) {
                        g.push(l);
                    }
                }
                vec![TNode::Group(g)]
            }
        }
    }

    fn prim(&mut self, s: &mut Surface, p: &Prim, artifact: bool, role: Role) -> Option<krilla::tagging::Identifier> {
        if let Prim::Link { r, url } = p {
            // Drawn nothing: an annotation over the page, added once the page is drawn.
            self.links.push((*r, url.to_string()));
            return None;
        }
        // Backgrounds and shapes are decoration unless they belong to a figure.
        let shape_is_content = matches!(role, Role::DiagramNode | Role::Connector | Role::Figure | Role::Diagram);
        let tag = match p {
            Prim::Glyphs(_) if !artifact => Some(ContentTag::Span(SpanTag::empty())),
            Prim::Image { .. } if !artifact => Some(ContentTag::Other),
            Prim::Rect { .. } | Prim::Ellipse { .. } | Prim::Line { .. } | Prim::Poly { .. } if !artifact && shape_is_content => Some(ContentTag::Other),
            _ => None,
        };
        let id = match tag {
            Some(t) => Some(s.start_tagged(t)),
            None => {
                s.start_tagged(ContentTag::Artifact(Artifact::with_kind(ArtifactType::Other)));
                None
            }
        };
        match p {
            Prim::Rect { r, fill: f, stroke: st, radius } => {
                if let Some(path) = rounded(*r, *radius) {
                    s.set_fill(f.map(fill));
                    s.set_stroke(st.map(|(c, w)| stroke(c, w)));
                    s.draw_path(&path);
                }
            }
            Prim::Ellipse { r, fill: f, stroke: st } => {
                if let Some(path) = ellipse(*r) {
                    s.set_fill(f.map(fill));
                    s.set_stroke(st.map(|(c, w)| stroke(c, w)));
                    s.draw_path(&path);
                }
            }
            Prim::Line { a, b, color, width } => {
                let mut pb = PathBuilder::new();
                pb.move_to(a.0, a.1);
                pb.line_to(b.0, b.1);
                if let Some(path) = pb.finish() {
                    s.set_fill(None);
                    s.set_stroke(Some(Stroke { line_cap: krilla::paint::LineCap::Round, ..stroke(*color, *width) }));
                    s.draw_path(&path);
                }
            }
            Prim::Poly { pts, fill: c } => {
                let mut pb = PathBuilder::new();
                for (i, (x, y)) in pts.iter().enumerate() {
                    if i == 0 { pb.move_to(*x, *y) } else { pb.line_to(*x, *y) }
                }
                pb.close();
                if let Some(path) = pb.finish() {
                    s.set_stroke(None);
                    s.set_fill(Some(fill(*c)));
                    s.draw_path(&path);
                }
            }
            Prim::Image { r, img } if img.svg.is_some() => {
                use krilla_svg::{SurfaceExt, SvgSettings};
                if let Some(sz) = Size::from_wh(r.w, r.h) {
                    s.push_transform(&Transform::from_translate(r.x, r.y));
                    s.draw_svg(img.svg.as_ref().unwrap(), sz, SvgSettings::default());
                    s.pop();
                }
            }
            Prim::Image { r, img } => {
                let data: krilla::Data = img.bytes.clone().into();
                let im = match img.format {
                    ImageFormat::Png => Image::from_png(data, true),
                    ImageFormat::Jpeg => Image::from_jpeg(data, true),
                    ImageFormat::Gif => Image::from_gif(data, true),
                    ImageFormat::Webp => Image::from_webp(data, true),
                    ImageFormat::Svg => unreachable!("svg images carry a tree"),
                };
                if let (Ok(im), Some(sz)) = (im, Size::from_wh(r.w, r.h)) {
                    s.push_transform(&Transform::from_translate(r.x, r.y));
                    s.draw_image(im, sz);
                    s.pop();
                }
            }
            Prim::Link { .. } => unreachable!("links are annotations"),
            Prim::Glyphs(run) => {
                let gs: Vec<KrillaGlyph> = run
                    .glyphs
                    .iter()
                    .map(|g| KrillaGlyph {
                        glyph_id: GlyphId::new(g.id as u32),
                        text_range: g.range.clone(),
                        x_advance: g.adv / run.size,
                        x_offset: g.dx / run.size,
                        y_offset: g.dy / run.size,
                        y_advance: 0.0,
                        location: None,
                    })
                    .collect();
                s.set_stroke(None);
                s.set_fill(Some(fill(run.color)));
                s.draw_glyphs(Point::from_xy(run.x, run.y), &gs, self.fonts[run.font].clone(), &run.text, run.size, false);
            }
        }
        s.end_tagged();
        id
    }
}
