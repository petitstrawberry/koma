//! A font cut down to the characters a deck uses, as a TrueType font, for a
//! PPTX to carry. PowerPoint embeds only TrueType outlines, and the Japanese
//! faces mekuru uses are CFF: their cubic curves are turned into quadratic
//! ones here, finely enough that the difference is below a unit of the em.
//! The font is wrapped as Embedded OpenType, the form PowerPoint reads.

use rustybuzz::ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};
use std::collections::BTreeMap;

/// The font in `data` (face `index`) with only `chars`, named `family`; or
/// `None` when it may not be embedded (its licence says so) or cannot be read.
pub fn subset(data: &[u8], index: u32, chars: &[char], family: &str) -> Option<Vec<u8>> {
    let face = Face::parse(data, index).ok()?;
    let raw = face.raw_face();
    let os2 = raw.table(Tag::from_bytes(b"OS/2"))?;
    // Restricted licence embedding: not ours to carry.
    let fs_type = u16::from_be_bytes([*os2.get(8)?, *os2.get(9)?]);
    if fs_type & 0x000F == 0x0002 {
        return None;
    }
    let upem = face.units_per_em();
    let cff = raw.table(Tag::from_bytes(b"CFF ")).is_some();

    // The glyphs: .notdef first, then each character's, once.
    let mut gids: Vec<u16> = vec![0];
    let mut map: BTreeMap<u32, u16> = BTreeMap::new();
    for &c in chars {
        let Some(g) = face.glyph_index(c) else { continue };
        let new = match gids.iter().position(|&x| x == g.0) {
            Some(i) => i as u16,
            None => {
                gids.push(g.0);
                (gids.len() - 1) as u16
            }
        };
        map.insert(c as u32, new);
    }

    let mut glyf = Vec::new();
    let mut loca: Vec<u32> = Vec::new();
    let mut hmtx = Vec::new();
    let (mut max_points, mut max_contours) = (0u16, 0u16);
    let (mut x_min, mut y_min, mut x_max, mut y_max) = (i16::MAX, i16::MAX, i16::MIN, i16::MIN);
    let mut adv_max = 0u16;
    let (mut min_lsb, mut min_rsb, mut max_extent) = (i16::MAX, i16::MAX, i16::MIN);
    for &g in &gids {
        loca.push(glyf.len() as u32);
        let adv = face.glyph_hor_advance(GlyphId(g)).unwrap_or(0);
        adv_max = adv_max.max(adv);
        let mut q = Quads { contours: Vec::new(), tol: upem as f32 / 1000.0 };
        face.outline_glyph(GlyphId(g), &mut q);
        let mut contours: Vec<Vec<(i16, i16, bool)>> = q.contours.into_iter().filter(|c| c.len() > 1).collect();
        // CFF runs outer contours counter-clockwise, TrueType clockwise.
        if cff {
            for c in &mut contours {
                c[1..].reverse();
            }
        }
        let mut lsb = 0;
        if !contours.is_empty() {
            let pts = contours.iter().flatten();
            let bx0 = pts.clone().map(|p| p.0).min().unwrap();
            let by0 = pts.clone().map(|p| p.1).min().unwrap();
            let bx1 = pts.clone().map(|p| p.0).max().unwrap();
            let by1 = pts.clone().map(|p| p.1).max().unwrap();
            (x_min, y_min, x_max, y_max) = (x_min.min(bx0), y_min.min(by0), x_max.max(bx1), y_max.max(by1));
            lsb = bx0;
            min_lsb = min_lsb.min(bx0);
            min_rsb = min_rsb.min(adv as i16 - bx1);
            max_extent = max_extent.max(bx1);
            let n_pts: usize = contours.iter().map(|c| c.len()).sum();
            max_points = max_points.max(n_pts as u16);
            max_contours = max_contours.max(contours.len() as u16);
            put16(&mut glyf, contours.len() as u16);
            for v in [bx0, by0, bx1, by1] {
                put16(&mut glyf, v as u16);
            }
            let mut end = 0usize;
            for c in &contours {
                end += c.len();
                put16(&mut glyf, (end - 1) as u16);
            }
            put16(&mut glyf, 0); // no instructions
            for p in contours.iter().flatten() {
                glyf.push(p.2 as u8);
            }
            // Coordinates as 16-bit deltas, x then y.
            let (mut px, mut py) = (0i32, 0i32);
            let mut ys = Vec::new();
            for p in contours.iter().flatten() {
                put16(&mut glyf, (p.0 as i32 - px) as i16 as u16);
                put16(&mut ys, (p.1 as i32 - py) as i16 as u16);
                (px, py) = (p.0 as i32, p.1 as i32);
            }
            glyf.extend(ys);
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
        put16(&mut hmtx, adv);
        put16(&mut hmtx, lsb as u16);
    }
    loca.push(glyf.len() as u32);
    if x_min > x_max {
        (x_min, y_min, x_max, y_max) = (0, 0, 0, 0);
        (min_lsb, min_rsb, max_extent) = (0, 0, 0);
    }
    let n = gids.len() as u16;

    let mut head = raw.table(Tag::from_bytes(b"head"))?.to_vec();
    if head.len() < 54 {
        return None;
    }
    head[8..12].copy_from_slice(&[0; 4]); // checkSumAdjustment, set last
    for (i, v) in [x_min, y_min, x_max, y_max].into_iter().enumerate() {
        head[36 + i * 2..38 + i * 2].copy_from_slice(&v.to_be_bytes());
    }
    head[50..52].copy_from_slice(&1u16.to_be_bytes()); // long loca

    let mut hhea = raw.table(Tag::from_bytes(b"hhea"))?.to_vec();
    if hhea.len() < 36 {
        return None;
    }
    hhea[10..12].copy_from_slice(&adv_max.to_be_bytes());
    hhea[12..14].copy_from_slice(&min_lsb.to_be_bytes());
    hhea[14..16].copy_from_slice(&min_rsb.to_be_bytes());
    hhea[16..18].copy_from_slice(&max_extent.to_be_bytes());
    hhea[34..36].copy_from_slice(&n.to_be_bytes());

    let mut maxp = Vec::new();
    put32(&mut maxp, 0x0001_0000);
    put16(&mut maxp, n);
    put16(&mut maxp, max_points);
    put16(&mut maxp, max_contours);
    // Composite points and contours, zones, then nothing for hinting.
    for v in [0u16, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
        put16(&mut maxp, v);
    }
    debug_assert_eq!(maxp.len(), 32);

    let mut loca_t = Vec::new();
    for o in &loca {
        put32(&mut loca_t, *o);
    }

    let weight = u16::from_be_bytes([os2[4], os2[5]]);
    let style = if weight >= 600 { "Bold" } else { "Regular" };
    let ps: String = format!("{family}-{style}").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    let name = name_table(&[(1, family.to_string()), (2, style.to_string()), (4, format!("{family} {style}")), (6, ps)]);

    let mut post = Vec::new();
    put32(&mut post, 0x0003_0000);
    put32(&mut post, 0); // italic angle
    put16(&mut post, face.underline_metrics().map_or(-100, |m| m.position) as u16);
    put16(&mut post, face.underline_metrics().map_or(50, |m| m.thickness) as u16);
    put32(&mut post, face.is_monospaced() as u32);
    post.extend([0u8; 16]);

    let tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"OS/2", os2.to_vec()),
        (*b"cmap", cmap(&map)),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca_t),
        (*b"maxp", maxp),
        (*b"name", name),
        (*b"post", post),
    ];
    Some(sfnt(tables))
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend(x.to_be_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend(x.to_be_bytes());
}

fn checksum(b: &[u8]) -> u32 {
    b.chunks(4).fold(0u32, |s, c| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        s.wrapping_add(u32::from_be_bytes(w))
    })
}

/// The tables, sorted by tag, behind their directory.
fn sfnt(mut tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    tables.sort_by_key(|t| t.0);
    let n = tables.len() as u16;
    let pow = 1u16 << (15 - n.leading_zeros() as u16);
    let mut out = Vec::new();
    put32(&mut out, 0x0001_0000);
    put16(&mut out, n);
    put16(&mut out, pow * 16);
    put16(&mut out, pow.trailing_zeros() as u16);
    put16(&mut out, n * 16 - pow * 16);
    let mut offset = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, data) in &tables {
        if tag == b"head" {
            head_at = offset;
        }
        out.extend(tag);
        put32(&mut out, checksum(data));
        put32(&mut out, offset as u32);
        put32(&mut out, data.len() as u32);
        offset += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        out.extend(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&adj.to_be_bytes());
    out
}

/// Format 4 for the Basic Multilingual Plane, format 12 for all of it.
fn cmap(map: &BTreeMap<u32, u16>) -> Vec<u8> {
    // Format 4: one segment per character, and the closing 0xFFFF.
    let bmp: Vec<(u16, u16)> = map.iter().filter(|(c, _)| **c < 0xFFFF).map(|(c, g)| (*c as u16, *g)).collect();
    let segs = bmp.len() as u16 + 1;
    let pow = 1u16 << (15 - segs.leading_zeros() as u16);
    let mut f4 = Vec::new();
    put16(&mut f4, 4);
    put16(&mut f4, 16 + segs * 8);
    put16(&mut f4, 0);
    put16(&mut f4, segs * 2);
    put16(&mut f4, pow * 2);
    put16(&mut f4, pow.trailing_zeros() as u16);
    put16(&mut f4, segs * 2 - pow * 2);
    for (c, _) in &bmp {
        put16(&mut f4, *c);
    }
    put16(&mut f4, 0xFFFF);
    put16(&mut f4, 0);
    for (c, _) in &bmp {
        put16(&mut f4, *c);
    }
    put16(&mut f4, 0xFFFF);
    for (c, g) in &bmp {
        put16(&mut f4, g.wrapping_sub(*c));
    }
    put16(&mut f4, 1);
    for _ in 0..segs {
        put16(&mut f4, 0);
    }
    let mut f12 = Vec::new();
    put16(&mut f12, 12);
    put16(&mut f12, 0);
    put32(&mut f12, 16 + 12 * map.len() as u32);
    put32(&mut f12, 0);
    put32(&mut f12, map.len() as u32);
    for (c, g) in map {
        put32(&mut f12, *c);
        put32(&mut f12, *c);
        put32(&mut f12, *g as u32);
    }
    let mut out = Vec::new();
    put16(&mut out, 0);
    put16(&mut out, 2);
    put16(&mut out, 3);
    put16(&mut out, 1);
    put32(&mut out, 4 + 16);
    put16(&mut out, 3);
    put16(&mut out, 10);
    put32(&mut out, 4 + 16 + f4.len() as u32);
    out.extend(f4);
    out.extend(f12);
    out
}

/// Windows names in UTF-16.
fn name_table(names: &[(u16, String)]) -> Vec<u8> {
    let mut strings = Vec::new();
    let mut recs = Vec::new();
    for (id, s) in names {
        let utf16: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        for v in [3u16, 1, 0x409, *id, utf16.len() as u16, strings.len() as u16] {
            put16(&mut recs, v);
        }
        strings.extend(utf16);
    }
    let mut out = Vec::new();
    put16(&mut out, 0);
    put16(&mut out, names.len() as u16);
    put16(&mut out, 6 + recs.len() as u16);
    out.extend(recs);
    out.extend(strings);
    out
}

/// A glyph's outline as TrueType contours: points in font units, on or off
/// the curve. Cubic curves are split until one quadratic each stays within
/// `tol` units of them.
struct Quads {
    contours: Vec<Vec<(i16, i16, bool)>>,
    tol: f32,
}

impl Quads {
    fn pt(&mut self, x: f32, y: f32, on: bool) {
        if let Some(c) = self.contours.last_mut() {
            c.push((x.round() as i16, y.round() as i16, on));
        }
    }
    fn last(&self) -> (f32, f32) {
        self.contours.last().and_then(|c| c.last()).map_or((0.0, 0.0), |p| (p.0 as f32, p.1 as f32))
    }
}

impl OutlineBuilder for Quads {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(Vec::new());
        self.pt(x, y, true);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pt(x, y, true);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.pt(x1, y1, false);
        self.pt(x, y, true);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = self.last();
        let (p1, p2, p3) = ((x1, y1), (x2, y2), (x, y));
        // The error of one quadratic for a cubic is at most √3/36 of the
        // third difference; n pieces divide it by n³.
        let dx = p3.0 - 3.0 * p2.0 + 3.0 * p1.0 - p0.0;
        let dy = p3.1 - 3.0 * p2.1 + 3.0 * p1.1 - p0.1;
        let err = (dx * dx + dy * dy).sqrt() * 3f32.sqrt() / 36.0;
        let n = ((err / self.tol).cbrt().ceil() as usize).clamp(1, 16);
        let at = |t: f32| {
            let u = 1.0 - t;
            let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            (f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1))
        };
        let d = |t: f32| {
            let u = 1.0 - t;
            let f = |a: f32, b: f32, c: f32, d: f32| 3.0 * (u * u * (b - a) + 2.0 * u * t * (c - b) + t * t * (d - c));
            (f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1))
        };
        for i in 0..n {
            let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
            let (a, b) = (at(t0), at(t1));
            let (da, db) = (d(t0), d(t1));
            let h = (t1 - t0) / 3.0;
            // The cubic piece's control points, and the quadratic between them.
            let c1 = (a.0 + da.0 * h, a.1 + da.1 * h);
            let c2 = (b.0 - db.0 * h, b.1 - db.1 * h);
            let q = ((3.0 * (c1.0 + c2.0) - a.0 - b.0) / 4.0, (3.0 * (c1.1 + c2.1) - a.1 - b.1) / 4.0);
            self.pt(q.0, q.1, false);
            self.pt(b.0, b.1, true);
        }
    }
    fn close(&mut self) {
        // TrueType closes a contour itself: a last point on the first goes.
        if let Some(c) = self.contours.last_mut()
            && c.len() > 1
            && c.first().map(|p| (p.0, p.1)) == c.last().map(|p| (p.0, p.1))
            && c.last().is_some_and(|p| p.2)
        {
            c.pop();
        }
    }
}

/// `ttf` as Embedded OpenType (version 2.1, neither compressed nor
/// obscured), the form a PPTX carries its fonts in.
pub fn eot(ttf: &[u8], family: &str, bold: bool) -> Option<Vec<u8>> {
    let face = Face::parse(ttf, 0).ok()?;
    let os2 = face.raw_face().table(Tag::from_bytes(b"OS/2"))?;
    let head = face.raw_face().table(Tag::from_bytes(b"head"))?;
    let b = |i: usize| -> u8 { os2.get(i).copied().unwrap_or(0) };
    let le32 = |i: usize| u32::from_be_bytes([b(i), b(i + 1), b(i + 2), b(i + 3)]);
    let style = if bold { "Bold" } else { "Regular" };
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect() };
    let mut h = Vec::new();
    let p32 = |h: &mut Vec<u8>, v: u32| h.extend(v.to_le_bytes());
    let p16 = |h: &mut Vec<u8>, v: u16| h.extend(v.to_le_bytes());
    p32(&mut h, 0); // EOTSize, set last
    p32(&mut h, ttf.len() as u32);
    p32(&mut h, 0x0002_0001);
    p32(&mut h, 0); // flags
    h.extend((32..42).map(b)); // PANOSE
    h.push(1); // DEFAULT_CHARSET
    h.push(((u16::from_be_bytes([b(62), b(63)]) & 1) != 0) as u8); // italic
    p32(&mut h, u16::from_be_bytes([b(4), b(5)]) as u32);
    p16(&mut h, u16::from_be_bytes([b(8), b(9)]));
    p16(&mut h, 0x504C);
    for i in 0..4 {
        p32(&mut h, le32(42 + i * 4));
    }
    for i in 0..2 {
        p32(&mut h, if os2.len() >= 86 { le32(78 + i * 4) } else { 0 });
    }
    p32(&mut h, u32::from_be_bytes([head[8], head[9], head[10], head[11]]));
    for _ in 0..4 {
        p32(&mut h, 0);
    }
    p16(&mut h, 0); // padding
    for (k, s) in [family.to_string(), style.to_string(), "Version 1.0".to_string(), format!("{family} {style}")].iter().enumerate() {
        if k > 0 {
            p16(&mut h, 0);
        }
        let u = utf16(s);
        p16(&mut h, u.len() as u16);
        h.extend(u);
    }
    p16(&mut h, 0); // padding
    p16(&mut h, 0); // no root string
    let total = (h.len() + ttf.len()) as u32;
    h[0..4].copy_from_slice(&total.to_le_bytes());
    h.extend(ttf);
    Some(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cut font reads back, maps its characters, and draws them.
    #[test]
    fn a_subset_reads_back() {
        let data = include_bytes!("../fonts/NotoSansJP-Regular.otf");
        let chars: Vec<char> = "あい字A".chars().collect();
        let ttf = subset(data, 0, &chars, "Noto Sans JP").expect("a font");
        let f = Face::parse(&ttf, 0).expect("parses");
        assert_eq!(f.number_of_glyphs(), 5);
        assert_eq!(f.raw_face().table(Tag::from_bytes(b"maxp")).map(|t| t.len()), Some(32));
        let orig = Face::parse(data, 0).unwrap();
        for c in chars {
            let g = f.glyph_index(c).expect("mapped");
            assert_eq!(f.glyph_hor_advance(g), orig.glyph_hor_advance(orig.glyph_index(c).unwrap()));
            let bb = f.glyph_bounding_box(g).expect("drawn");
            let ob = orig.glyph_bounding_box(orig.glyph_index(c).unwrap()).unwrap();
            assert!((bb.x_min - ob.x_min).abs() <= 2 && (bb.y_max - ob.y_max).abs() <= 2, "{c}: {bb:?} {ob:?}");
        }
        assert!(f.glyph_index('ん').is_none());
        let e = eot(&ttf, "Noto Sans JP", false).unwrap();
        assert_eq!(u32::from_le_bytes(e[0..4].try_into().unwrap()) as usize, e.len());
        assert_eq!(&e[e.len() - ttf.len()..], ttf.as_slice());
    }
}
