//! koma — a compiler for fixed-canvas, step-animated documents (slides).
//!
//!   source ──parse──▶ Semantic IR ──theme──▶ view tree ──layout──▶ Layout IR ──▶ PDF / HTML / SVG / PNG / JSON

mod base;
mod embedded;
mod highlight;
mod layout;
mod lint;
mod lir;
mod math;
mod out_json;
mod out_pdf;
mod out_svg;
mod parse;
mod sem;
mod source;
mod text;
mod theme;
mod view;

use base::Rect;
use lir::{LDeck, LSlide};
use source::{Diags, Severity, SourceFile};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Args {
    cmd: String,
    input: PathBuf,
    out: Option<PathBuf>,
    formats: Vec<String>,
    handout: bool,
    force: bool,
}

const FORMATS: &[&str] = &["pdf", "html", "svg", "png", "json"];

fn usage() -> ExitCode {
    eprintln!(
        "usage: koma <build|check> <deck.md> [-o DIR] [--pdf] [--html] [--svg] [--png] [--json] [--handout] [--force]\n\n\
         build   compile the deck (default outputs: pdf, html, json)\n\
         check   report diagnostics only\n\n\
         --handout  one page per slide (its final step) in PDF/SVG/PNG\n\
         --force    write outputs even when there are errors"
    );
    ExitCode::from(2)
}

fn parse_args() -> Option<Args> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next()?;
    let mut a = Args { cmd, input: PathBuf::new(), out: None, formats: vec![], handout: false, force: false };
    while let Some(x) = it.next() {
        match x.as_str() {
            "-o" => a.out = Some(PathBuf::from(it.next()?)),
            "--handout" => a.handout = true,
            "--force" => a.force = true,
            f if f.starts_with("--") && FORMATS.contains(&&f[2..]) => a.formats.push(f[2..].to_string()),
            f if f.starts_with('-') => return None,
            f => a.input = PathBuf::from(f),
        }
    }
    if a.input.as_os_str().is_empty() {
        return None;
    }
    if a.formats.is_empty() {
        a.formats = vec!["pdf".into(), "html".into(), "json".into()];
    }
    Some(a)
}

fn main() -> ExitCode {
    let Some(args) = parse_args() else { return usage() };
    if args.cmd != "build" && args.cmd != "check" {
        return usage();
    }
    let text = match std::fs::read_to_string(&args.input) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: cannot read {}: {e}", args.input.display());
            return ExitCode::from(1);
        }
    };
    let name = args.input.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let src = SourceFile::new(name, text);
    let mut diags = Diags::default();

    // Front end
    let deck = parse::parse(&src, &mut diags);
    let tokens = theme::tokens_from_config(&deck, &mut diags);
    let base_dir = args.input.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut req = text::FontRequest {
        sans: tokens.font.clone(),
        mono: tokens.font_mono.clone(),
        math: tokens.font_math.clone(),
        serif: tokens.font_serif.clone(),
        regular_file: tokens.font_regular.as_ref().map(|p| base_dir.join(p)),
        bold_file: tokens.font_bold.as_ref().map(|p| base_dir.join(p)),
        dirs: vec![],
    };
    let deck_fonts = base_dir.join("fonts");
    if deck_fonts.is_dir() {
        req.dirs.push(deck_fonts);
    }
    if let Some(v) = std::env::var_os("KOMA_FONT_PATH") {
        req.dirs.extend(std::env::split_paths(&v));
    }
    let fonts = match text::Fonts::load(&req, &mut diags) {
        Ok(f) => f,
        Err(e) => {
            eprint!("{}", diags.render(&src, std::io::stderr().is_terminal()));
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };

    // Middle: build view trees and lay them out
    let size = tokens.canvas;
    let title = if tokens.title.is_empty() { args.input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { tokens.title.clone() };
    let mut builder = theme::Builder::new(tokens, &mut diags, base_dir, fonts.svg_fontdb());
    let mut built = Vec::new();
    for (i, s) in deck.slides.iter().enumerate() {
        built.push((builder.build_slide(s, i + 1), s));
    }
    drop(builder);
    let mut slides = Vec::new();
    for (i, (b, s)) in built.into_iter().enumerate() {
        let mut eng = layout::Engine::new(&fonts, &mut diags, i + 1);
        let root = eng.place(&b.root, Rect::new(0.0, 0.0, size.w, size.h));
        slides.push(LSlide { number: i + 1, layout: b.layout, title: b.title, steps: s.steps, bg: b.bg, notes: s.notes.clone(), span: s.span, root });
    }
    let ldeck = LDeck { size, title, slides };
    lint::run(&ldeck, &mut diags);

    let color = std::io::stderr().is_terminal();
    let mut produced = Vec::new();
    let blocked = diags.has_errors() && !args.force;
    if args.cmd == "build" && !blocked {
        let out_dir = args.out.clone().unwrap_or_else(|| PathBuf::from("out"));
        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            eprintln!("error: cannot create {}: {e}", out_dir.display());
            return ExitCode::from(1);
        }
        let stem = args.input.file_stem().unwrap().to_string_lossy().to_string();
        let frames = |s: &LSlide| -> Vec<u32> { if args.handout { vec![s.steps] } else { (0..=s.steps).collect() } };
        for f in &args.formats {
            match f.as_str() {
                "pdf" => match out_pdf::pdf(&ldeck, &fonts, &out_pdf::PdfOptions { handout: args.handout }, &mut diags) {
                    Ok(bytes) => {
                        let p = out_dir.join(format!("{stem}.pdf"));
                        std::fs::write(&p, bytes).unwrap();
                        produced.push(p);
                    }
                    Err(e) => {
                        diags.error(None, e);
                    }
                },
                "html" => {
                    let p = out_dir.join(format!("{stem}.html"));
                    std::fs::write(&p, out_svg::html(&ldeck, &fonts)).unwrap();
                    produced.push(p);
                    let morphs = ldeck.slides.windows(2).filter(|w| shares_key(&w[0], &w[1])).count();
                    if morphs > 0 {
                        diags.note(None, format!("html: {morphs} slide transition(s) morph elements that share an id"));
                    }
                }
                "json" => {
                    let p = out_dir.join(format!("{stem}.layout.json"));
                    std::fs::write(&p, out_json::json(&ldeck, &src, &fonts)).unwrap();
                    produced.push(p);
                }
                "svg" | "png" => {
                    let dir = out_dir.join(if f == "svg" { "svg" } else { "png" });
                    std::fs::create_dir_all(&dir).unwrap();
                    for s in &ldeck.slides {
                        for st in frames(s) {
                            let base = format!("{stem}-{:02}-{st}", s.number);
                            let svg = out_svg::frame_svg(&ldeck, &fonts, s, st);
                            if f == "svg" {
                                std::fs::write(dir.join(format!("{base}.svg")), svg).unwrap();
                            } else {
                                let tmp = std::env::temp_dir().join(format!("koma-{base}.svg"));
                                std::fs::write(&tmp, svg).unwrap();
                                let png = dir.join(format!("{base}.png"));
                                let ok = std::process::Command::new("rsvg-convert").arg("-o").arg(&png).arg(&tmp).status().map_or(false, |s| s.success());
                                let _ = std::fs::remove_file(&tmp);
                                if !ok {
                                    diags.error(None, "png: rendering needs `rsvg-convert` on PATH");
                                    break;
                                }
                            }
                        }
                    }
                    produced.push(dir);
                }
                _ => unreachable!(),
            }
        }
    }

    eprint!("{}", diags.render(&src, color));
    let (e, w) = (diags.count(Severity::Error), diags.count(Severity::Warning));
    let steps: u32 = ldeck.slides.iter().map(|s| s.steps + 1).sum();
    eprintln!("{} slides, {} frames · {} error(s), {} warning(s)", ldeck.slides.len(), steps, e, w);
    if blocked && args.cmd == "build" {
        eprintln!("no output written (fix the errors, or pass --force)");
    }
    for p in &produced {
        eprintln!("  wrote {}", p.display());
    }
    if e > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn shares_key(a: &LSlide, b: &LSlide) -> bool {
    let mut ka = Vec::new();
    a.root.walk(&mut |n, _| ka.extend(n.key.clone()));
    let mut found = false;
    b.root.walk(&mut |n, _| found |= n.key.as_ref().map_or(false, |k| ka.contains(k)));
    found
}
