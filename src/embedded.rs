//! Fonts compiled into the binary: the last place a family is looked for.
//! See `fonts/README.md` for their licences.

#[cfg(feature = "embed-fonts")]
pub const FONTS: &[(&str, &[u8])] = &[
    ("NotoSansJP-Regular.otf", include_bytes!("../fonts/NotoSansJP-Regular.otf")),
    ("NotoSansJP-Bold.otf", include_bytes!("../fonts/NotoSansJP-Bold.otf")),
    ("NotoSansMono-Regular.ttf", include_bytes!("../fonts/NotoSansMono-Regular.ttf")),
    ("NotoSansMono-Bold.ttf", include_bytes!("../fonts/NotoSansMono-Bold.ttf")),
    ("NotoSerifJP-Regular.otf", include_bytes!("../fonts/NotoSerifJP-Regular.otf")),
    ("NewCMMath-Book.otf", include_bytes!("../fonts/NewCMMath-Book.otf")),
];

#[cfg(not(feature = "embed-fonts"))]
pub const FONTS: &[(&str, &[u8])] = &[];
