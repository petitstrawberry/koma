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
mod plugin;
mod project;
mod sem;
mod source;
mod text;
mod theme;
mod theme_file;
mod view;
mod watch;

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
    port: u16,
    theme: Option<String>,
}

const FORMATS: &[&str] = &["pdf", "html", "svg", "png", "json"];

fn usage() -> ExitCode {
    eprintln!(
        "usage: koma <build|check|watch> <deck.md> [-o DIR] [--pdf] [--html] [--svg] [--png] [--json] [--handout] [--force]\n\
       koma watch <deck.md> [--pdf] [--html] [--port N]\n\
       koma new <deck.md> [--theme NAME]\n\
       koma theme [NAME]\n\n\
         new     write a new deck to start from\n\
         theme   list the built-in themes, or print one as TOML to start your own from\n\
         build   compile the deck (default outputs: pdf, html, json)\n\
         check   report diagnostics only\n\
         watch   rebuild on every change and open the result (default: --pdf)\n\
                 --pdf   open the PDF in the system viewer\n\
                 --html  serve the HTML and open it in the browser; it reloads itself\n\n\
         --handout  one page per slide (its final step) in PDF/SVG/PNG\n\
         --force    write outputs even when there are errors"
    );
    ExitCode::from(2)
}

fn parse_args() -> Option<Args> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next()?;
    let mut a = Args { cmd, input: PathBuf::new(), out: None, formats: vec![], handout: false, force: false, port: 8000, theme: None };
    while let Some(x) = it.next() {
        match x.as_str() {
            "-o" => a.out = Some(PathBuf::from(it.next()?)),
            "--handout" => a.handout = true,
            "--force" => a.force = true,
            "--port" => a.port = it.next()?.parse().ok()?,
            "--theme" => a.theme = Some(it.next()?),
            f if f.starts_with("--") && FORMATS.contains(&&f[2..]) => a.formats.push(f[2..].to_string()),
            f if f.starts_with('-') => return None,
            f => a.input = PathBuf::from(f),
        }
    }
    if a.input.as_os_str().is_empty() {
        return None;
    }
    if a.formats.is_empty() {
        a.formats = if a.cmd == "watch" { vec!["pdf".into()] } else { vec!["pdf".into(), "html".into(), "json".into()] };
    }
    Some(a)
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("theme") {
        return theme_cmd(std::env::args().nth(2).as_deref());
    }
    let Some(args) = parse_args() else { return usage() };
    match args.cmd.as_str() {
        "build" | "check" => compile(&args, false).code,
        "watch" => watch::run(&args),
        "new" => new_deck(&args),
        _ => usage(),
    }
}

/// The deck `koma new` writes: short enough to keep as it is or replace.
/// Without a theme the deck takes the one its `koma.toml` names, or the default.
fn template(title: &str, theme: Option<&str>) -> String {
    let theme = theme.map(|t| format!("theme: {t}\n")).unwrap_or_default();
    format!(
        "---\n\
         koma: {}\n\
         title: {title}\n\
         {theme}\
         ---\n\
         \n\
         --- title\n\
         \n\
         # {title}\n\
         \n\
         名前\n\
         \n\
         ---\n\
         \n\
         ## はじめに\n\
         \n\
         - 箇条書きはこのように書きます\n\
         - 数式は $E = mc^2$ のように書けます\n\
         \n\
         ::: notes\n\
         発表者ノート（HTML で N キー）。書き方は https://github.com/petitstrawberry/koma/blob/main/docs/reference.md\n\
         :::\n",
        theme::KOMA_SYNTAX
    )
}

/// `koma theme`: the built-in themes, or one of them as a file.
/// `koma theme`: the themes a deck here can name, or one of them as a file.
fn theme_cmd(name: Option<&str>) -> ExitCode {
    let project = match project::load(Path::new(".")) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let found = theme_file::named_in(&project.theme_dirs);
    let about = |text: &str| text.lines().next().and_then(|l| l.strip_prefix("# ")).unwrap_or("").to_string();
    let Some(name) = name else {
        for (n, text) in theme_file::BUILTIN {
            println!("{n:10} {}", about(text));
        }
        for (n, p) in &found {
            let text = std::fs::read_to_string(p).unwrap_or_default();
            println!("{n:10} {}  ({})", about(&text), p.display());
        }
        eprintln!("\nkoma theme NAME > my.toml writes one out; then theme: ./my.toml in the deck");
        return ExitCode::SUCCESS;
    };
    if let Some((_, text)) = theme_file::BUILTIN.iter().find(|(n, _)| *n == name) {
        print!("{text}");
        return ExitCode::SUCCESS;
    }
    if let Some((_, p)) = found.iter().find(|(n, _)| n == name) {
        match std::fs::read_to_string(p) {
            Ok(text) => {
                print!("{text}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("error: cannot read {}: {e}", p.display());
                return ExitCode::from(1);
            }
        }
    }
    let mut names: Vec<&str> = theme::THEMES.to_vec();
    names.extend(found.iter().map(|(n, _)| n.as_str()));
    eprintln!("error: there is no theme `{name}`\n  = hint: {}", source::hint_for(name, &names));
    ExitCode::from(1)
}

fn new_deck(args: &Args) -> ExitCode {
    let theme = args.theme.as_deref();
    let path = &args.input;
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    if let Some(theme) = theme {
        if theme_file::is_path(theme) {
            // The deck names the file relative to itself.
            if !dir.join(theme).is_file() {
                eprintln!("error: there is no theme file {}\n  = hint: a theme file is named relative to the deck", dir.join(theme).display());
                return ExitCode::from(1);
            }
        } else if !theme::THEMES.contains(&theme) {
            let dirs = project::load(&dir).map(|p| p.theme_dirs).unwrap_or_default();
            if theme_file::find_named(theme, &dirs).is_none() {
                let found = theme_file::named_in(&dirs);
                let mut names: Vec<&str> = theme::THEMES.to_vec();
                names.extend(found.iter().map(|(n, _)| n.as_str()));
                eprintln!("error: there is no theme `{theme}`\n  = hint: {}", source::hint_for(theme, &names));
                return ExitCode::from(1);
            }
        }
    }
    let title = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(path);
    let mut file = match file {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            eprintln!("error: {} already exists; koma new never overwrites a file", path.display());
            return ExitCode::from(1);
        }
        Err(e) => {
            eprintln!("error: cannot write {}: {e}", path.display());
            return ExitCode::from(1);
        }
    };
    if let Err(e) = std::io::Write::write_all(&mut file, template(&title, theme).as_bytes()) {
        eprintln!("error: cannot write {}: {e}", path.display());
        return ExitCode::from(1);
    }
    eprintln!("wrote {}\nnext: koma watch {}", path.display(), path.display());
    ExitCode::SUCCESS
}

/// The result of one compilation.
pub struct Outcome {
    pub code: ExitCode,
    /// Whether outputs were written.
    pub wrote: bool,
    /// The report, without colour.
    pub log: String,
    /// Files the build read, to watch for changes.
    pub inputs: Vec<PathBuf>,
}

fn compile(args: &Args, live: bool) -> Outcome {
    let mut inputs = vec![args.input.clone()];
    let fail = |log: String, inputs: Vec<PathBuf>| {
        eprintln!("{log}");
        Outcome { code: ExitCode::from(1), wrote: false, log, inputs }
    };
    let text = match std::fs::read_to_string(&args.input) {
        Ok(t) => t,
        Err(e) => return fail(format!("error: cannot read {}: {e}", args.input.display()), inputs),
    };
    let name = args.input.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let src = SourceFile::new(name, text);
    let mut diags = Diags::default();

    // Front end
    let deck = parse::parse(&src, &mut diags);
    let base_dir = args.input.parent().map(Path::to_path_buf).unwrap_or_default();
    let project = match project::load(&base_dir) {
        Ok(p) => p,
        Err(e) => {
            diags.error(None, e);
            project::Project::default()
        }
    };
    inputs.extend(project::find(&base_dir));
    let (tokens, theme_files) = theme::tokens_from_config(&deck, &base_dir, &project, &mut diags);
    inputs.extend(theme_files);
    let mut req = text::FontRequest {
        sans: tokens.font.clone(),
        mono: tokens.font_mono.clone(),
        math: tokens.font_math.clone(),
        serif: tokens.font_serif.clone(),
        regular_file: tokens.font_regular.clone(),
        bold_file: tokens.font_bold.clone(),
        dirs: vec![],
    };
    let deck_fonts = base_dir.join("fonts");
    if deck_fonts.is_dir() {
        inputs.push(deck_fonts.clone());
        req.dirs.push(deck_fonts);
    }
    for d in project.font_dirs.iter().filter(|d| d.is_dir()) {
        inputs.push(d.clone());
        req.dirs.push(d.clone());
    }
    inputs.extend(req.regular_file.iter().chain(&req.bold_file).cloned());
    if let Some(v) = std::env::var_os("KOMA_FONT_PATH") {
        req.dirs.extend(std::env::split_paths(&v));
    }
    let fonts = match text::Fonts::load(&req, &mut diags) {
        Ok(f) => f,
        Err(e) => {
            eprint!("{}", diags.render(&src, std::io::stderr().is_terminal()));
            return fail(format!("{}error: {e}", diags.render(&src, false)), inputs);
        }
    };

    // Middle: build view trees and lay them out
    let size = tokens.canvas;
    let title = if tokens.title.is_empty() { args.input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { tokens.title.clone() };
    let meta = tokens.meta.clone();
    let mut builder = theme::Builder::new(tokens, &mut diags, base_dir, fonts.svg_fontdb());
    builder.plugins = plugin::Plugins::new(project.plugins.clone(), project.plugin_dirs.clone());
    builder.fonts = Some(&fonts);
    let mut built = Vec::new();
    for (i, s) in deck.slides.iter().enumerate() {
        builder.plugin_widths = None;
        let mut b = builder.build_slide(s, i + 1);
        if builder.plugin_holes > 0 {
            // Plugins are told the width they get: lay the slide out with
            // their places held, read the widths, then build it again.
            let mut scratch = source::Diags::default();
            let mut eng = layout::Engine::new(&fonts, &mut scratch, i + 1);
            let root = eng.place(&b.root, Rect::new(0.0, 0.0, size.w, size.h));
            let mut widths = std::collections::HashMap::new();
            root.walk(&mut |n, _| {
                if let Some(k) = n.key.as_deref().and_then(theme::plugin_hole_span) {
                    widths.entry(k).or_insert(n.rect.w);
                }
            });
            builder.plugin_widths = Some(widths);
            b = builder.build_slide(s, i + 1);
        }
        built.push((b, s));
    }
    builder.plugin_widths = None;
    inputs.extend(builder.image_paths());
    let used = builder.plugins.used();
    drop(builder);
    if !used.is_empty() {
        let each = |(n, p, g): &(String, PathBuf, plugin::Grants)| {
            let g = g.describe();
            if g.is_empty() { format!("{n} ({})", p.display()) } else { format!("{n} ({}; {g})", p.display()) }
        };
        diags.note(None, format!("plugins: {}", used.iter().map(each).collect::<Vec<_>>().join(", ")));
    }
    let mut slides = Vec::new();
    for (i, (b, s)) in built.into_iter().enumerate() {
        let mut eng = layout::Engine::new(&fonts, &mut diags, i + 1);
        let root = eng.place(&b.root, Rect::new(0.0, 0.0, size.w, size.h));
        slides.push(LSlide { number: i + 1, layout: b.layout, title: b.title, steps: s.steps, bg: b.bg, notes: s.notes.clone(), span: s.span, root });
    }
    let ldeck = LDeck { size, title, meta, slides };
    lint::run(&ldeck, &mut diags);

    let color = std::io::stderr().is_terminal();
    let mut produced = Vec::new();
    let blocked = diags.has_errors() && !args.force;
    let build = args.cmd != "check";
    if build && !blocked {
        let out_dir = args.out.clone().unwrap_or_else(|| PathBuf::from("out"));
        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            return fail(format!("error: cannot create {}: {e}", out_dir.display()), inputs);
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
                    let mut html = out_svg::html(&ldeck, &fonts);
                    if live {
                        html = html.replacen("</body></html>", &format!("{}</body></html>", watch::LIVE_SCRIPT), 1);
                    }
                    std::fs::write(&p, html).unwrap();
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

    let (e, w) = (diags.count(Severity::Error), diags.count(Severity::Warning));
    let steps: u32 = ldeck.slides.iter().map(|s| s.steps + 1).sum();
    let mut tail = format!("{} slides, {} frames · {} error(s), {} warning(s)\n", ldeck.slides.len(), steps, e, w);
    if blocked && build {
        tail.push_str("no output written (fix the errors, or pass --force)\n");
    }
    for p in &produced {
        tail.push_str(&format!("  wrote {}\n", p.display()));
    }
    eprint!("{}{tail}", diags.render(&src, color));
    let log = format!("{}{tail}", diags.render(&src, false));
    Outcome { code: if e > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS }, wrote: !produced.is_empty(), log, inputs }
}

fn shares_key(a: &LSlide, b: &LSlide) -> bool {
    let mut ka = Vec::new();
    a.root.walk(&mut |n, _| ka.extend(n.key.clone()));
    let mut found = false;
    b.root.walk(&mut |n, _| found |= n.key.as_ref().map_or(false, |k| ka.contains(k)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The template must build cleanly under every theme.
    #[test]
    fn template_builds_without_diagnostics() {
        let dir = std::env::temp_dir().join(format!("koma-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for th in theme::THEMES {
            let input = dir.join(format!("talk-{th}.md"));
            let _ = std::fs::remove_file(&input);
            let a = Args { cmd: "new".into(), input: input.clone(), out: None, formats: vec![], handout: false, force: false, port: 0, theme: Some(th.to_string()), };
            assert_eq!(new_deck(&a), ExitCode::SUCCESS);
            assert_eq!(new_deck(&a), ExitCode::from(1), "must not overwrite");
            let c = Args { cmd: "check".into(), ..a };
            let o = compile(&c, false);
            assert!(o.log.contains("0 error(s), 0 warning(s)"), "{th}: {}", o.log);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A deck takes the nearest koma.toml's settings and themes, and its own front matter wins.
    #[test]
    fn decks_share_a_koma_toml() {
        let root = std::env::temp_dir().join(format!("koma-shared-{}", std::process::id()));
        let deck_dir = root.join("slides/20261209");
        std::fs::create_dir_all(&deck_dir).unwrap();
        std::fs::create_dir_all(root.join("styles")).unwrap();
        std::fs::write(root.join("koma.toml"), "[deck]\ntheme = \"talk\"\naspect = \"16:9\"\npaginate = false\nauthor = \"someone\"\n\n[paths]\nthemes = [\"styles\"]\n").unwrap();
        std::fs::write(root.join("styles/talk.toml"), "base = \"lab\"\n").unwrap();
        let input = deck_dir.join("index.md");
        std::fs::write(&input, "---\nkoma: 1\naspect: 4:3\ndate: 2026-12-09\nevent: a meetup\n---\n\n## x\n").unwrap();
        let a = Args { cmd: "build".into(), input, out: Some(root.join("out")), formats: vec!["json".into()], handout: false, force: false, port: 0, theme: None };
        let o = compile(&a, false);
        assert!(o.log.contains("0 error(s), 0 warning(s)"), "{}", o.log);
        assert!(o.log.contains("talk.toml, based on lab (built-in)"), "{}", o.log);
        assert!(o.inputs.iter().any(|p| p.ends_with("koma.toml")) && o.inputs.iter().any(|p| p.ends_with("styles/talk.toml")));
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("out/index.layout.json")).unwrap()).unwrap();
        assert_eq!(j["canvas"]["w"].as_f64(), Some(960.0), "the deck's aspect wins");
        assert!(!j["slides"][0]["tree"].to_string().contains("\"text\":\"1\""), "koma.toml's paginate = false applies");
        assert_eq!((j["author"].as_str(), j["date"].as_str(), j["event"].as_str()), (Some("someone"), Some("2026-12-09"), Some("a meetup")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Components from the example plugins: found through koma.toml, run, and
    /// laid out; their files are watched, and a misspelt one is reported.
    #[cfg(feature = "plugins")]
    #[test]
    fn plugins_draw_components() {
        let root = std::env::temp_dir().join(format!("koma-plugins-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        std::fs::write(root.join("koma.toml"), format!("[paths]\nplugins = [{:?}]\n\n[plugins]\nqrcode = {:?}\n", plugins.display().to_string(), plugins.join("qr.wasm").display().to_string())).unwrap();
        std::fs::write(root.join("sales.csv"), "city,sales\nTokyo,120\nOsaka,80\n").unwrap();
        let input = root.join("deck.md");
        let deck = "---\nkoma: 1\n---\n\n## a\n\n::: qr {data=\"https://example.com\" #code .step}\n:::\n\n::: qrcode {data=x #renamed}\n:::\n\n---\n\n## b\n\n::: chart.bar\n| k | v |\n|--|--|\n| one | 3 |\n| two | 1 |\n\nCaption here\n:::\n\n::: chart.bar {data=sales.csv}\n:::\n\n---\n\n::: columns\n::: col\n::: chart.bar\n| k | v |\n|--|--|\n| a long label | 47 |\n| b | 12 |\n:::\n:::\n::: col\nright\n:::\n:::\n";
        std::fs::write(&input, deck).unwrap();
        let a = Args { cmd: "build".into(), input: input.clone(), out: Some(root.join("out")), formats: vec!["json".into()], handout: false, force: false, port: 0, theme: None };
        let o = compile(&a, false);
        assert!(o.log.contains("0 error(s), 0 warning(s)"), "{}", o.log);
        assert!(o.log.contains("plugins: chart ("), "{}", o.log);
        for f in ["chart.wasm", "qr.wasm", "sales.csv", "koma.toml"] {
            assert!(o.inputs.iter().any(|p| p.ends_with(f)), "{f} is watched");
        }
        let j = std::fs::read_to_string(root.join("out/deck.layout.json")).unwrap();
        for s in ["Caption here", "Tokyo", "one", "\"code\"", "\"renamed\""] {
            assert!(j.contains(s), "{s} in the layout");
        }
        // Told its column's width and measuring its text with koma, the chart
        // ends exactly at the column's edge: (1120 - 40) / 2 from x = 80.
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        fn find<'v>(n: &'v serde_json::Value, text: &str) -> Option<&'v serde_json::Value> {
            if n.get("text").and_then(|t| t.as_str()) == Some(text) {
                return Some(n);
            }
            n.get("children")?.as_array()?.iter().find_map(|c| find(c, text))
        }
        let r = &find(&v["slides"][2]["tree"], "47").expect("the value 47")["rect"];
        let right = r[0].as_f64().unwrap() + r[2].as_f64().unwrap();
        assert!((right - 620.0).abs() < 0.5, "the chart ends at {right}");
        std::fs::write(&input, "---\nkoma: 1\n---\n\n::: chrat.bar\n:::\n").unwrap();
        let o = compile(&a, false);
        assert!(o.log.contains("there is no component `chrat.bar`") && o.log.contains("did you mean `chart`"), "{}", o.log);
        assert!(o.inputs.iter().any(|p| p.ends_with("koma.toml")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A plugin under WASI gets only what koma.toml grants it: files in the
    /// folders named, the real clock and real randomness; never the network.
    #[cfg(feature = "plugins")]
    #[test]
    fn plugins_get_only_what_is_granted() {
        let root = std::env::temp_dir().join(format!("koma-grants-{}", std::process::id()));
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("data/hello.txt"), "hi from data").unwrap();
        let probe = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/plugins/probe.wasm");
        let input = root.join("deck.md");
        let a = Args { cmd: "build".into(), input: input.clone(), out: Some(root.join("out")), formats: vec!["json".into()], handout: false, force: true, port: 0, theme: None };
        // What the probe answers for `.flag`, or its error.
        let run = |grants: &str, flag: &str| -> String {
            std::fs::write(root.join("koma.toml"), format!("[plugins.probe]\nfile = {:?}\n{grants}", probe.display().to_string())).unwrap();
            std::fs::write(&input, format!("---\nkoma: 1\n---\n\n::: probe {{.{flag}}}\n:::\n")).unwrap();
            let _ = std::fs::remove_dir_all(root.join("out"));
            let o = compile(&a, false);
            assert!(o.log.contains(&format!("probe: flags [\"{flag}\"]")), "its printing is shown: {}", o.log);
            if let Some(e) = o.log.lines().find(|l| l.starts_with("error: `probe`")) {
                return e.to_string();
            }
            let j = std::fs::read_to_string(root.join("out/deck.layout.json")).unwrap();
            let v: serde_json::Value = serde_json::from_str(&j).unwrap();
            let mut texts = Vec::new();
            fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
                if let Some(t) = v.get("text").and_then(|t| t.as_str()) {
                    out.push(t.to_string());
                }
                for c in v.get("children").and_then(|c| c.as_array()).into_iter().flatten() {
                    walk(c, out);
                }
            }
            walk(&v["slides"][0]["tree"], &mut texts);
            texts.into_iter().next().unwrap_or_default()
        };
        assert!(run("", "read").contains("No such file"), "no folder by default");
        assert_eq!(run("", "time"), "t=0", "the clock stands still");
        assert_eq!(run("", "hash"), run("", "hash"), "randomness repeats");
        assert!(run("", "net").contains("net:"), "no network");
        let all = "read = [\"data\"]\nclock = true\nrandom = true\n";
        assert_eq!(run(all, "read"), "hi from data");
        assert!(run(all, "escape").contains("No such file"), "only the folder granted");
        assert_ne!(run(all, "time"), "t=0");
        assert_ne!(run(all, "hash"), run(all, "hash"));
        assert!(run(all, "net").contains("net:"), "the network is never granted");
        // A plugin that sleeps past the limit is stopped, and its thread is
        // joined before the build goes on: the build cannot outlast the limit.
        let t = std::time::Instant::now();
        assert!(run("", "sleep").contains("did not finish"));
        assert!(t.elapsed() < std::time::Duration::from_secs(10), "took {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A floated figure narrows the blocks beside it and only those.
    #[test]
    fn blocks_flow_around_a_float() {
        let dir = std::env::temp_dir().join(format!("koma-float-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/bench.png"), dir.join("b.png")).unwrap();
        let deck = "---\nkoma: 1\n---\n\n## 回り込み\n\n![](b.png){.right width=0.4}\n\n- 画像の横にある項目は、全幅なら一行に収まる長さでも折り返す\n\n```rust\nlet a_line_of_code_that_is_much_too_wide_for_the_room_beside = 1;\n```\n\n後ろの段落\n";
        let input = dir.join("f.md");
        std::fs::write(&input, deck).unwrap();
        let a = Args { cmd: "build".into(), input, out: Some(dir.join("out")), formats: vec!["json".into()], handout: false, force: false, port: 0, theme: None };
        let o = compile(&a, false);
        assert!(o.log.contains("0 error(s), 0 warning(s)"), "{}", o.log);
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("out/f.layout.json")).unwrap()).unwrap();
        let mut found = Vec::new();
        fn walk(n: &serde_json::Value, out: &mut Vec<(String, [f64; 4])>) {
            if let (Some(role), Some(r)) = (n["role"].as_str(), n["rect"].as_array()) {
                let r: Vec<f64> = r.iter().map(|v| v.as_f64().unwrap()).collect();
                out.push((role.to_string(), [r[0], r[1], r[2], r[3]]));
            }
            for c in n["children"].as_array().into_iter().flatten() {
                walk(c, out);
            }
        }
        walk(&j["slides"][0]["tree"], &mut found);
        let get = |role: &str| found.iter().find(|(r, _)| r == role).unwrap().1;
        let fig = get("figure");
        let code = get("code");
        let item = get("listitem");
        assert!(fig[0] > 600.0, "the figure stands on the right: {fig:?}");
        // One line at full width; beside the figure it needs two.
        assert!(item[1] < fig[1] + fig[3] && item[3] > 1.5 * 43.5, "the item beside it is narrowed: {item:?}");
        assert!(code[1] >= fig[1] + fig[3], "the wide code goes below it: {code:?} {fig:?}");
        assert!(code[2] > 1000.0, "and takes the full width again: {code:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
