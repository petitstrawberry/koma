//! Small shared value types: geometry and colour.

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn inset(&self, e: Edges) -> Rect {
        Rect {
            x: self.x + e.left,
            y: self.y + e.top,
            w: (self.w - e.left - e.right).max(0.0),
            h: (self.h - e.top - e.bottom).max(0.0),
        }
    }
    /// How far `self` sticks out of `bounds` (largest of the four sides).
    pub fn excess(&self, bounds: &Rect) -> f32 {
        (self.right() - bounds.right())
            .max(self.bottom() - bounds.bottom())
            .max(bounds.x - self.x)
            .max(bounds.y - self.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub fn all(v: f32) -> Edges {
        Edges { top: v, right: v, bottom: v, left: v }
    }
    pub fn xy(x: f32, y: f32) -> Edges {
        Edges { top: y, right: x, bottom: y, left: x }
    }
    pub fn h(&self) -> f32 {
        self.left + self.right
    }
    pub fn v(&self) -> f32 {
        self.top + self.bottom
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const WHITE: Color = Color { r: 255, g: 255, b: 255 };

    pub fn hex(s: &str) -> Option<Color> {
        let s = s.strip_prefix('#')?;
        let p = |i: usize, n: usize| u8::from_str_radix(&s[i..i + n], 16).ok();
        match s.len() {
            3 if s.is_ascii() => Some(Color { r: p(0, 1)? * 17, g: p(1, 1)? * 17, b: p(2, 1)? * 17 }),
            6 if s.is_ascii() => Some(Color { r: p(0, 2)?, g: p(2, 2)?, b: p(4, 2)? }),
            _ => None,
        }
    }

    pub fn css(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Linear mix: `t = 0` is `self`, `t = 1` is `other`.
    pub fn mix(&self, other: Color, t: f32) -> Color {
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8;
        Color { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b) }
    }

    fn luminance(&self) -> f32 {
        let f = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }

    /// WCAG contrast ratio, 1..=21.
    pub fn contrast(&self, other: Color) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}
