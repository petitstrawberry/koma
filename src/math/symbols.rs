//! Names and characters of TeX math: what `\alpha` or `+` is, and how it spaces.

/// TeX's atom classes; they decide the space between neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}

use Class::*;

/// A control word that stands for one character.
pub fn symbol(name: &str) -> Option<(char, Class)> {
    let s = |c: char, k: Class| Some((c, k));
    match name {
        // Greek, lower case (italic by default)
        "alpha" => s('α', Ord),
        "beta" => s('β', Ord),
        "gamma" => s('γ', Ord),
        "delta" => s('δ', Ord),
        "epsilon" => s('ϵ', Ord),
        "varepsilon" => s('ε', Ord),
        "zeta" => s('ζ', Ord),
        "eta" => s('η', Ord),
        "theta" => s('θ', Ord),
        "vartheta" => s('ϑ', Ord),
        "iota" => s('ι', Ord),
        "kappa" => s('κ', Ord),
        "varkappa" => s('ϰ', Ord),
        "lambda" => s('λ', Ord),
        "mu" => s('μ', Ord),
        "nu" => s('ν', Ord),
        "xi" => s('ξ', Ord),
        "omicron" => s('ο', Ord),
        "pi" => s('π', Ord),
        "varpi" => s('ϖ', Ord),
        "rho" => s('ρ', Ord),
        "varrho" => s('ϱ', Ord),
        "sigma" => s('σ', Ord),
        "varsigma" => s('ς', Ord),
        "tau" => s('τ', Ord),
        "upsilon" => s('υ', Ord),
        "phi" => s('ϕ', Ord),
        "varphi" => s('φ', Ord),
        "chi" => s('χ', Ord),
        "psi" => s('ψ', Ord),
        "omega" => s('ω', Ord),
        // Greek, upper case (upright)
        "Gamma" => s('Γ', Ord),
        "Delta" => s('Δ', Ord),
        "Theta" => s('Θ', Ord),
        "Lambda" => s('Λ', Ord),
        "Xi" => s('Ξ', Ord),
        "Pi" => s('Π', Ord),
        "Sigma" => s('Σ', Ord),
        "Upsilon" => s('Υ', Ord),
        "Phi" => s('Φ', Ord),
        "Psi" => s('Ψ', Ord),
        "Omega" => s('Ω', Ord),
        // Letter-like
        "infty" => s('∞', Ord),
        "partial" => s('∂', Ord),
        "nabla" => s('∇', Ord),
        "emptyset" | "varnothing" => s('∅', Ord),
        "forall" => s('∀', Ord),
        "exists" => s('∃', Ord),
        "nexists" => s('∄', Ord),
        "neg" | "lnot" => s('¬', Ord),
        "hbar" | "hslash" => s('ℏ', Ord),
        "ell" => s('ℓ', Ord),
        "Re" => s('ℜ', Ord),
        "Im" => s('ℑ', Ord),
        "aleph" => s('ℵ', Ord),
        "beth" => s('ℶ', Ord),
        "wp" => s('℘', Ord),
        "imath" => s('ı', Ord),
        "jmath" => s('ȷ', Ord),
        "angle" => s('∠', Ord),
        "measuredangle" => s('∡', Ord),
        "triangle" => s('△', Ord),
        "square" | "Box" => s('□', Ord),
        "blacksquare" => s('■', Ord),
        "Diamond" => s('◇', Ord),
        "top" => s('⊤', Ord),
        "bot" => s('⊥', Ord),
        "prime" => s('′', Ord),
        "backprime" => s('‵', Ord),
        "flat" => s('♭', Ord),
        "natural" => s('♮', Ord),
        "sharp" => s('♯', Ord),
        "clubsuit" => s('♣', Ord),
        "diamondsuit" => s('♢', Ord),
        "heartsuit" => s('♡', Ord),
        "spadesuit" => s('♠', Ord),
        "checkmark" => s('✓', Ord),
        "dagger" => s('†', Bin),
        "ddagger" => s('‡', Bin),
        "S" => s('§', Ord),
        "P" => s('¶', Ord),
        "degree" => s('°', Ord),
        "ldots" | "dots" | "dotsc" | "dotso" => s('…', Inner),
        "cdots" | "dotsb" | "dotsm" | "dotsi" => s('⋯', Inner),
        "vdots" => s('⋮', Ord),
        "ddots" => s('⋱', Inner),
        "%" => s('%', Ord),
        "#" => s('#', Ord),
        "&" => s('&', Ord),
        "$" => s('$', Ord),
        "_" => s('_', Ord),
        // Binary operators
        "pm" => s('±', Bin),
        "mp" => s('∓', Bin),
        "times" => s('×', Bin),
        "div" => s('÷', Bin),
        "cdot" => s('⋅', Bin),
        "circ" => s('∘', Bin),
        "bullet" => s('∙', Bin),
        "ast" => s('∗', Bin),
        "star" => s('⋆', Bin),
        "cap" => s('∩', Bin),
        "cup" => s('∪', Bin),
        "wedge" | "land" => s('∧', Bin),
        "vee" | "lor" => s('∨', Bin),
        "oplus" => s('⊕', Bin),
        "ominus" => s('⊖', Bin),
        "otimes" => s('⊗', Bin),
        "oslash" => s('⊘', Bin),
        "odot" => s('⊙', Bin),
        "setminus" | "smallsetminus" => s('∖', Bin),
        "sqcap" => s('⊓', Bin),
        "sqcup" => s('⊔', Bin),
        "uplus" => s('⊎', Bin),
        "amalg" => s('⨿', Bin),
        "diamond" => s('⋄', Bin),
        "bigtriangleup" => s('△', Bin),
        "bigtriangledown" => s('▽', Bin),
        "triangleleft" => s('◁', Bin),
        "triangleright" => s('▷', Bin),
        "wr" => s('≀', Bin),
        "bigcirc" => s('◯', Bin),
        // Relations
        "neq" | "ne" => s('≠', Rel),
        "le" | "leq" => s('≤', Rel),
        "ge" | "geq" => s('≥', Rel),
        "leqq" => s('≦', Rel),
        "geqq" => s('≧', Rel),
        "leqslant" => s('⩽', Rel),
        "geqslant" => s('⩾', Rel),
        "ll" => s('≪', Rel),
        "gg" => s('≫', Rel),
        "lll" => s('⋘', Rel),
        "ggg" => s('⋙', Rel),
        "approx" => s('≈', Rel),
        "sim" => s('∼', Rel),
        "simeq" => s('≃', Rel),
        "cong" => s('≅', Rel),
        "equiv" => s('≡', Rel),
        "propto" | "varpropto" => s('∝', Rel),
        "in" => s('∈', Rel),
        "notin" => s('∉', Rel),
        "ni" | "owns" => s('∋', Rel),
        "subset" => s('⊂', Rel),
        "supset" => s('⊃', Rel),
        "subseteq" => s('⊆', Rel),
        "supseteq" => s('⊇', Rel),
        "subsetneq" => s('⊊', Rel),
        "supsetneq" => s('⊋', Rel),
        "sqsubseteq" => s('⊑', Rel),
        "sqsupseteq" => s('⊒', Rel),
        "mid" => s('∣', Rel),
        "nmid" => s('∤', Rel),
        "parallel" => s('∥', Rel),
        "nparallel" => s('∦', Rel),
        "perp" => s('⟂', Rel),
        "vdash" => s('⊢', Rel),
        "dashv" => s('⊣', Rel),
        "models" => s('⊨', Rel),
        "prec" => s('≺', Rel),
        "succ" => s('≻', Rel),
        "preceq" => s('⪯', Rel),
        "succeq" => s('⪰', Rel),
        "doteq" => s('≐', Rel),
        "asymp" => s('≍', Rel),
        "bowtie" | "Join" => s('⋈', Rel),
        "coloneqq" | "coloneq" => s('≔', Rel),
        "eqqcolon" | "eqcolon" => s('≕', Rel),
        "triangleq" => s('≜', Rel),
        "smile" => s('⌣', Rel),
        "frown" => s('⌢', Rel),
        "nsim" => s('≁', Rel),
        "ncong" => s('≇', Rel),
        "nleq" => s('≰', Rel),
        "ngeq" => s('≱', Rel),
        "nless" => s('≮', Rel),
        "ngtr" => s('≯', Rel),
        "nsubseteq" => s('⊈', Rel),
        "nsupseteq" => s('⊉', Rel),
        "lessgtr" => s('≶', Rel),
        "gtrless" => s('≷', Rel),
        "lesssim" => s('≲', Rel),
        "gtrsim" => s('≳', Rel),
        "therefore" => s('∴', Rel),
        "because" => s('∵', Rel),
        // Arrows
        "to" | "rightarrow" => s('→', Rel),
        "gets" | "leftarrow" => s('←', Rel),
        "leftrightarrow" => s('↔', Rel),
        "Rightarrow" => s('⇒', Rel),
        "Leftarrow" => s('⇐', Rel),
        "Leftrightarrow" => s('⇔', Rel),
        "mapsto" => s('↦', Rel),
        "longmapsto" => s('⟼', Rel),
        "longrightarrow" => s('⟶', Rel),
        "longleftarrow" => s('⟵', Rel),
        "longleftrightarrow" => s('⟷', Rel),
        "Longrightarrow" | "implies" => s('⟹', Rel),
        "Longleftarrow" | "impliedby" => s('⟸', Rel),
        "Longleftrightarrow" | "iff" => s('⟺', Rel),
        "uparrow" => s('↑', Rel),
        "downarrow" => s('↓', Rel),
        "updownarrow" => s('↕', Rel),
        "Uparrow" => s('⇑', Rel),
        "Downarrow" => s('⇓', Rel),
        "Updownarrow" => s('⇕', Rel),
        "nearrow" => s('↗', Rel),
        "searrow" => s('↘', Rel),
        "swarrow" => s('↙', Rel),
        "nwarrow" => s('↖', Rel),
        "hookrightarrow" => s('↪', Rel),
        "hookleftarrow" => s('↩', Rel),
        "leftharpoonup" => s('↼', Rel),
        "leftharpoondown" => s('↽', Rel),
        "rightharpoonup" => s('⇀', Rel),
        "rightharpoondown" => s('⇁', Rel),
        "rightleftharpoons" => s('⇌', Rel),
        "leftrightharpoons" => s('⇋', Rel),
        "leadsto" | "rightsquigarrow" => s('⇝', Rel),
        "twoheadrightarrow" => s('↠', Rel),
        "rightrightarrows" => s('⇉', Rel),
        "leftleftarrows" => s('⇇', Rel),
        "rightleftarrows" => s('⇄', Rel),
        "circlearrowright" => s('↻', Rel),
        "circlearrowleft" => s('↺', Rel),
        "nrightarrow" => s('↛', Rel),
        "nleftarrow" => s('↚', Rel),
        "nRightarrow" => s('⇏', Rel),
        // Delimiters as ordinary symbols
        "lbrace" | "{" => s('{', Open),
        "rbrace" | "}" => s('}', Close),
        "langle" => s('⟨', Open),
        "rangle" => s('⟩', Close),
        "lfloor" => s('⌊', Open),
        "rfloor" => s('⌋', Close),
        "lceil" => s('⌈', Open),
        "rceil" => s('⌉', Close),
        "lbrack" => s('[', Open),
        "rbrack" => s(']', Close),
        "vert" | "lvert" | "rvert" => s('|', Ord),
        "Vert" | "lVert" | "rVert" | "|" => s('‖', Ord),
        "backslash" => s('∖', Ord),
        "colon" => s(':', Punct),
        _ => None,
    }
}

/// Class of a character written directly in math.
pub fn char_class(c: char) -> Class {
    match c {
        '+' | '−' | '*' | '±' | '∓' | '×' | '÷' | '⋅' | '∘' | '∙' | '∗' | '∩' | '∪' | '∧' | '∨' | '⊕' | '⊗' => Bin,
        '=' | '<' | '>' | ':' | '≠' | '≤' | '≥' | '≈' | '≡' | '∼' | '∈' | '∉' | '⊂' | '⊃' | '⊆' | '⊇' | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔'
        | '↑' | '↓' | '∝' | '≪' | '≫' => Rel,
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => Open,
        ')' | ']' | '}' | '⟩' | '⌋' | '⌉' | '!' | '?' => Close,
        ',' | ';' => Punct,
        '∑' | '∏' | '∐' | '∫' | '∬' | '∭' | '∮' | '⋃' | '⋂' | '⋁' | '⋀' => Op,
        _ => Ord,
    }
}

/// Large operators: character, and whether limits go above and below in display style.
pub fn big_operator(name: &str) -> Option<(char, bool)> {
    Some(match name {
        "sum" => ('∑', true),
        "prod" => ('∏', true),
        "coprod" => ('∐', true),
        "bigcup" => ('⋃', true),
        "bigcap" => ('⋂', true),
        "bigvee" => ('⋁', true),
        "bigwedge" => ('⋀', true),
        "bigoplus" => ('⨁', true),
        "bigotimes" => ('⨂', true),
        "bigodot" => ('⨀', true),
        "biguplus" => ('⨄', true),
        "bigsqcup" => ('⨆', true),
        "int" => ('∫', false),
        "iint" => ('∬', false),
        "iiint" => ('∭', false),
        "oint" => ('∮', false),
        "oiint" => ('∯', false),
        _ => return None,
    })
}

/// Named operators set upright: text, and whether limits go above and below in display style.
pub fn named_operator(name: &str) -> Option<(&'static str, bool)> {
    Some(match name {
        "sin" => ("sin", false),
        "cos" => ("cos", false),
        "tan" => ("tan", false),
        "cot" => ("cot", false),
        "sec" => ("sec", false),
        "csc" => ("csc", false),
        "arcsin" => ("arcsin", false),
        "arccos" => ("arccos", false),
        "arctan" => ("arctan", false),
        "sinh" => ("sinh", false),
        "cosh" => ("cosh", false),
        "tanh" => ("tanh", false),
        "coth" => ("coth", false),
        "log" => ("log", false),
        "ln" => ("ln", false),
        "lg" => ("lg", false),
        "exp" => ("exp", false),
        "deg" => ("deg", false),
        "dim" => ("dim", false),
        "hom" => ("hom", false),
        "ker" => ("ker", false),
        "arg" => ("arg", false),
        "lim" => ("lim", true),
        "liminf" => ("lim inf", true),
        "limsup" => ("lim sup", true),
        "max" => ("max", true),
        "min" => ("min", true),
        "sup" => ("sup", true),
        "inf" => ("inf", true),
        "det" => ("det", true),
        "gcd" => ("gcd", true),
        "Pr" => ("Pr", true),
        "argmax" => ("arg max", true),
        "argmin" => ("arg min", true),
        _ => return None,
    })
}

/// Accents: combining character, and whether it stretches over its base.
pub fn accent(name: &str) -> Option<(char, bool)> {
    Some(match name {
        "hat" => ('\u{302}', false),
        "widehat" => ('\u{302}', true),
        "check" => ('\u{30C}', false),
        "widecheck" => ('\u{30C}', true),
        "tilde" => ('\u{303}', false),
        "widetilde" => ('\u{303}', true),
        "bar" => ('\u{304}', false),
        "acute" => ('\u{301}', false),
        "grave" => ('\u{300}', false),
        "breve" => ('\u{306}', false),
        "dot" => ('\u{307}', false),
        "ddot" => ('\u{308}', false),
        "dddot" => ('\u{20DB}', false),
        "mathring" => ('\u{30A}', false),
        "vec" => ('\u{20D7}', false),
        "overrightarrow" => ('\u{20D7}', true),
        "overleftarrow" => ('\u{20D6}', true),
        "overleftrightarrow" => ('\u{20E1}', true),
        _ => return None,
    })
}

/// `\not\in` and friends.
pub fn negate(c: char) -> Option<char> {
    Some(match c {
        '=' => '≠',
        '<' => '≮',
        '>' => '≯',
        '≤' => '≰',
        '≥' => '≱',
        '∈' => '∉',
        '∋' => '∌',
        '⊂' => '⊄',
        '⊃' => '⊅',
        '⊆' => '⊈',
        '⊇' => '⊉',
        '≡' => '≢',
        '∼' => '≁',
        '≃' => '≄',
        '≅' => '≇',
        '≈' => '≉',
        '∣' => '∤',
        '∥' => '∦',
        '→' => '↛',
        '←' => '↚',
        '⇒' => '⇏',
        '∃' => '∄',
        '⊢' => '⊬',
        '⊨' => '⊭',
        '≺' => '⊀',
        '≻' => '⊁',
        _ => return None,
    })
}

/// Alphabets of the Mathematical Alphanumeric Symbols block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Letters italic, digits and capital Greek upright: TeX's default.
    Default,
    Upright,
    Bold,
    Italic,
    BoldItalic,
    Script,
    Fraktur,
    DoubleStruck,
    Sans,
    SansBold,
    Mono,
}

const GREEK_UPPER: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ";
const GREEK_LOWER: &str = "αβγδεζηθικλμνξοπρςστυφχψω";
const GREEK_LOWER_EXTRA: &str = "∂ϵϑϰϕϱϖ";

/// The character `c` in `v`, where Unicode has it.
pub fn styled(c: char, v: Variant) -> char {
    let v = match v {
        Variant::Default => {
            if c.is_ascii_alphabetic() || GREEK_LOWER.contains(c) || GREEK_LOWER_EXTRA.contains(c) {
                Variant::Italic
            } else {
                return c;
            }
        }
        Variant::Upright => return c,
        v => v,
    };
    let from = |base: u32, i: u32| char::from_u32(base + i).unwrap_or(c);
    if c.is_ascii_alphabetic() {
        let i = if c.is_ascii_uppercase() { c as u32 - 'A' as u32 } else { 26 + c as u32 - 'a' as u32 };
        // Letters that were in Unicode before the block and left holes in it.
        let hole = match (v, c) {
            (Variant::Italic, 'h') => Some('ℎ'),
            (Variant::Script, 'B') => Some('ℬ'),
            (Variant::Script, 'E') => Some('ℰ'),
            (Variant::Script, 'F') => Some('ℱ'),
            (Variant::Script, 'H') => Some('ℋ'),
            (Variant::Script, 'I') => Some('ℐ'),
            (Variant::Script, 'L') => Some('ℒ'),
            (Variant::Script, 'M') => Some('ℳ'),
            (Variant::Script, 'R') => Some('ℛ'),
            (Variant::Script, 'e') => Some('ℯ'),
            (Variant::Script, 'g') => Some('ℊ'),
            (Variant::Script, 'o') => Some('ℴ'),
            (Variant::Fraktur, 'C') => Some('ℭ'),
            (Variant::Fraktur, 'H') => Some('ℌ'),
            (Variant::Fraktur, 'I') => Some('ℑ'),
            (Variant::Fraktur, 'R') => Some('ℜ'),
            (Variant::Fraktur, 'Z') => Some('ℨ'),
            (Variant::DoubleStruck, 'C') => Some('ℂ'),
            (Variant::DoubleStruck, 'H') => Some('ℍ'),
            (Variant::DoubleStruck, 'N') => Some('ℕ'),
            (Variant::DoubleStruck, 'P') => Some('ℙ'),
            (Variant::DoubleStruck, 'Q') => Some('ℚ'),
            (Variant::DoubleStruck, 'R') => Some('ℝ'),
            (Variant::DoubleStruck, 'Z') => Some('ℤ'),
            _ => None,
        };
        if let Some(h) = hole {
            return h;
        }
        let base = match v {
            Variant::Bold => 0x1D400,
            Variant::Italic => 0x1D434,
            Variant::BoldItalic => 0x1D468,
            Variant::Script => 0x1D49C,
            Variant::Fraktur => 0x1D504,
            Variant::DoubleStruck => 0x1D538,
            Variant::Sans => 0x1D5A0,
            Variant::SansBold => 0x1D5D4,
            Variant::Mono => 0x1D670,
            _ => return c,
        };
        return from(base, i);
    }
    if c.is_ascii_digit() {
        let i = c as u32 - '0' as u32;
        let base = match v {
            Variant::Bold | Variant::BoldItalic => 0x1D7CE,
            Variant::DoubleStruck => 0x1D7D8,
            Variant::Sans => 0x1D7E2,
            Variant::SansBold => 0x1D7EC,
            Variant::Mono => 0x1D7F6,
            _ => return c,
        };
        return from(base, i);
    }
    let greek = |set: &str| set.chars().position(|g| g == c).map(|p| p as u32);
    let (upper, lower, extra) = match v {
        Variant::Bold => (0x1D6A8, 0x1D6C2, 0x1D6DB),
        Variant::Italic => (0x1D6E2, 0x1D6FC, 0x1D715),
        Variant::BoldItalic => (0x1D71C, 0x1D736, 0x1D74F),
        Variant::SansBold => (0x1D756, 0x1D770, 0x1D789),
        _ => return c,
    };
    if let Some(i) = greek(GREEK_UPPER) {
        return from(upper, i);
    }
    if let Some(i) = greek(GREEK_LOWER) {
        return from(lower, i);
    }
    if let Some(i) = greek(GREEK_LOWER_EXTRA) {
        return from(extra, i);
    }
    c
}

/// Named colours accepted by `\color`.
pub fn named_color(name: &str) -> Option<&'static str> {
    Some(match name {
        "black" => "#000000",
        "white" => "#ffffff",
        "red" => "#d62728",
        "green" => "#2ca02c",
        "blue" => "#1f77b4",
        "orange" => "#ff7f0e",
        "purple" => "#9467bd",
        "brown" => "#8c564b",
        "gray" | "grey" => "#7f7f7f",
        "cyan" => "#17becf",
        "magenta" => "#e377c2",
        "yellow" => "#bcbd22",
        _ => return None,
    })
}
