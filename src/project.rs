//! Settings shared by the decks under one folder (`mekuru.toml`), and where
//! named themes are looked for.
//!
//! A deck uses the nearest `mekuru.toml` in its folder or above. Its `[deck]`
//! table gives defaults for the deck settings, which the deck's own front
//! matter overrides. A theme named rather than given by path is looked for in
//! `[paths] themes`, then `MEKURU_THEME_PATH`, then `~/.config/mekuru/themes`;
//! a plugin (`NAME.wasm`) in `[plugins]`, then `[paths] plugins`, then
//! `MEKURU_PLUGIN_PATH`, then `~/.config/mekuru/plugins`.

use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const FILE: &str = "mekuru.toml";

/// Deck settings that belong to one deck and make no sense shared.
const PER_DECK: &[&str] = &["mekuru", "title", "date", "description", "event", "draft"];

#[derive(Default)]
pub struct Project {
    /// The `mekuru.toml` in use, if any.
    pub file: Option<PathBuf>,
    /// Defaults for the deck settings, as `key`, `value`; font file paths are
    /// already resolved against the file.
    pub deck: Vec<(String, String)>,
    /// Where to look for `NAME.toml` when a theme is named.
    pub theme_dirs: Vec<PathBuf>,
    /// Extra folders to look for fonts in, after the deck's own `fonts/`.
    pub font_dirs: Vec<PathBuf>,
    /// `[plugins]`: where a plugin is and what it may do.
    pub plugins: Vec<crate::plugin::Setting>,
    /// Where to look for `NAME.wasm`.
    pub plugin_dirs: Vec<PathBuf>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    deck: toml::Table,
    #[serde(default)]
    paths: Paths,
    #[serde(default)]
    plugins: toml::Table,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Paths {
    #[serde(default)]
    themes: Vec<String>,
    #[serde(default)]
    fonts: Vec<String>,
    #[serde(default)]
    plugins: Vec<String>,
}

/// The nearest `mekuru.toml` in `dir` or a folder above it.
pub fn find(dir: &Path) -> Option<PathBuf> {
    let start = std::fs::canonicalize(if dir.as_os_str().is_empty() { Path::new(".") } else { dir }).ok()?;
    start.ancestors().map(|d| d.join(FILE)).find(|p| p.is_file())
}

/// Where to look for named themes, plugins and fonts after what mekuru.toml
/// says. The CLI fills it from the environment ([`Search::from_env`]); an
/// app passes its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    pub theme_dirs: Vec<PathBuf>,
    pub plugin_dirs: Vec<PathBuf>,
    pub font_dirs: Vec<PathBuf>,
}

impl Search {
    /// `MEKURU_THEME_PATH`, `MEKURU_PLUGIN_PATH`, `MEKURU_FONT_PATH`, then the
    /// user's `~/.config/mekuru/{themes,plugins}`.
    pub fn from_env() -> Search {
        let paths = |var: &str| -> Vec<PathBuf> { std::env::var_os(var).map(|v| std::env::split_paths(&v).filter(|d| !d.as_os_str().is_empty()).collect()).unwrap_or_default() };
        let mut s = Search { theme_dirs: paths("MEKURU_THEME_PATH"), plugin_dirs: paths("MEKURU_PLUGIN_PATH"), font_dirs: paths("MEKURU_FONT_PATH") };
        if let Some(u) = user_dir() {
            s.theme_dirs.push(u.join("themes"));
            s.plugin_dirs.push(u.join("plugins"));
        }
        s
    }
}

/// mekuru's own folder for themes and plugins of this user:
/// `$XDG_CONFIG_HOME/mekuru`, else `~/.config/mekuru`.
pub fn user_dir() -> Option<PathBuf> {
    match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(x) => Some(PathBuf::from(x).join("mekuru")),
        None => std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/mekuru")),
    }
}

/// The settings for a deck in `dir`, with `search` after mekuru.toml's own
/// folders. Errors name the file and the line.
pub fn load(dir: &Path, search: &Search) -> Result<Project, String> {
    let mut p = Project::default();
    if let Some(path) = find(dir) {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let file: File = toml::from_str(&text).map_err(|e| crate::theme_file::describe(&path.display().to_string(), &text, &e))?;
        let here = path.parent().map(Path::to_path_buf).unwrap_or_default();
        for (name, value) in &file.plugins {
            p.plugins.push(plugin_setting(&path, &here, name, value)?);
        }
        for (key, value) in &file.deck {
            if PER_DECK.contains(&key.as_str()) {
                return Err(format!("{}: `{key}` belongs in each deck's front matter, not in [deck]", path.display()));
            }
            let mut v = match value {
                toml::Value::String(s) => s.clone(),
                toml::Value::Integer(i) => i.to_string(),
                toml::Value::Float(f) => f.to_string(),
                toml::Value::Boolean(b) => b.to_string(),
                toml::Value::Array(a) if a.iter().all(|x| x.is_str()) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "),
                _ => return Err(format!("{}: `{key}` in [deck] expects a string, a number, true or false", path.display())),
            };
            // Paths in this file are relative to it, not to each deck.
            if matches!(key.as_str(), "font-regular" | "font-bold") || (key == "theme" && crate::theme_file::is_path(&v)) {
                v = here.join(&v).display().to_string();
            }
            p.deck.push((key.clone(), v));
        }
        p.theme_dirs.extend(file.paths.themes.iter().map(|d| here.join(d)));
        p.font_dirs.extend(file.paths.fonts.iter().map(|d| here.join(d)));
        p.plugin_dirs.extend(file.paths.plugins.iter().map(|d| here.join(d)));
        p.file = Some(path);
    }
    p.theme_dirs.extend(search.theme_dirs.iter().cloned());
    p.plugin_dirs.extend(search.plugin_dirs.iter().cloned());
    p.font_dirs.extend(search.font_dirs.iter().cloned());
    Ok(p)
}

/// One entry of `[plugins]`: `qr = "vendor/qr.wasm"`, or a table
/// `[plugins.chart]` with `file`, `read`, `clock` and `random`.
fn plugin_setting(path: &Path, here: &Path, name: &str, value: &toml::Value) -> Result<crate::plugin::Setting, String> {
    let at = |msg: String| format!("{}: [plugins] `{name}`: {msg}", path.display());
    let mut s = crate::plugin::Setting { name: name.to_string(), file: None, grants: Default::default() };
    match value {
        toml::Value::String(f) => s.file = Some(here.join(f)),
        toml::Value::Table(t) => {
            for (k, v) in t {
                match (k.as_str(), v) {
                    ("file", toml::Value::String(f)) => s.file = Some(here.join(f)),
                    ("read", toml::Value::Array(a)) => {
                        for d in a {
                            let Some(d) = d.as_str() else {
                                return Err(at("`read` expects folder paths".into()));
                            };
                            let host = here.join(d);
                            if !host.is_dir() {
                                return Err(at(format!("`read` names {}, which is not a folder", host.display())));
                            }
                            s.grants.read.push((d.trim_start_matches("./").to_string(), host));
                        }
                    }
                    ("clock", toml::Value::Boolean(b)) => s.grants.clock = *b,
                    ("random", toml::Value::Boolean(b)) => s.grants.random = *b,
                    ("file" | "read" | "clock" | "random", _) => {
                        return Err(at(format!("`{k}` expects {}", if k == "file" { "a path" } else if k == "read" { "a list of folders" } else { "true or false" })));
                    }
                    _ => return Err(at(format!("unknown key `{k}`; a plugin takes file, read, clock and random (the network is never given)"))),
                }
            }
        }
        _ => return Err(at("expects the path of a .wasm file, or a table of what it may do".into())),
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_file_and_its_paths() {
        let root = std::env::temp_dir().join(format!("mekuru-project-{}", std::process::id()));
        let deck = root.join("slides/20261209");
        std::fs::create_dir_all(&deck).unwrap();
        std::fs::write(
            root.join(FILE),
            "[deck]\ntheme = \"lab\"\naspect = \"4:3\"\nfont = [\"A\", \"B\"]\nfont-size = 28\npaginate = false\nfont-regular = \"fonts/R.otf\"\n\n[paths]\nthemes = [\"styles\"]\n",
        )
        .unwrap();
        let p = load(&deck, &Search::default()).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        assert_eq!(p.file, Some(root.join(FILE)));
        let get = |k: &str| p.deck.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()).unwrap();
        assert_eq!(get("theme"), "lab");
        assert_eq!(get("font"), "A, B");
        assert_eq!(get("font-size"), "28");
        assert_eq!(get("paginate"), "false");
        assert_eq!(get("font-regular"), root.join("fonts/R.otf").display().to_string());
        assert_eq!(p.theme_dirs[0], root.join("styles"));
        std::fs::write(root.join(FILE), "[deck]\ntitle = \"x\"\n").unwrap();
        assert!(load(&deck, &Search::default()).err().unwrap().contains("front matter"));
        std::fs::write(root.join(FILE), "[plugins]\nqr = \"vendor/qr.wasm\"\n[paths]\nplugins = [\"plugins\"]\n").unwrap();
        let p = load(&deck, &Search::default()).unwrap();
        assert_eq!(p.plugins[0].file, Some(root.join("vendor/qr.wasm")));
        assert_eq!(p.plugins[0].grants, Default::default());
        assert_eq!(p.plugin_dirs[0], root.join("plugins"));
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join(FILE), "[plugins.chart]\nread = [\"./data\"]\nclock = true\n").unwrap();
        let p = load(&deck, &Search::default()).unwrap();
        assert_eq!((p.plugins[0].file.clone(), p.plugins[0].grants.describe()), (None, "read data, clock".to_string()));
        assert_eq!(p.plugins[0].grants.read[0].1, root.join("./data"));
        let err = |toml: &str| {
            std::fs::write(root.join(FILE), toml).unwrap();
            load(&deck, &Search::default()).err().unwrap()
        };
        assert!(err("[plugins]\nqr = 1\n").contains("expects the path"));
        assert!(err("[plugins.x]\nnet = true\n").contains("never given"));
        assert!(err("[plugins.x]\nread = [\"nope\"]\n").contains("not a folder"));
        assert!(err("[plugins.x]\nclock = \"yes\"\n").contains("true or false"));
        std::fs::write(root.join(FILE), "[pahts]\n").unwrap();
        assert!(load(&deck, &Search::default()).err().unwrap().contains("mekuru.toml:1:"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
