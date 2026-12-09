//! Plugins: components written in WASM.
//!
//! `::: qr` that is not a built-in component is looked for as `qr.wasm`;
//! `::: chart.bar` as the component `bar` of `chart.wasm`. The file is found
//! through `[plugins]` in koma.toml, then `[paths] plugins`, then
//! `KOMA_PLUGIN_PATH`, then `~/.config/koma/plugins`. The interface is
//! `wit/koma-plugin.wit`.
//!
//! A plugin runs with nothing linked in: no files, no network, no clock. Each
//! call gets a fresh instance with a fuel and a memory limit, so the same deck
//! always gives the same slides and a plugin that loops is stopped.

use std::path::PathBuf;

/// One component a plugin provides, as it declares it.
#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "plugins"), allow(dead_code))]
pub struct Info {
    pub name: String,
    pub flags: Vec<String>,
    pub keys: Vec<String>,
    pub files: Vec<String>,
}

/// Where to look for plugins, and the ones loaded so far.
pub struct Plugins {
    /// `[plugins]` in koma.toml: name → file.
    pub named: Vec<(String, PathBuf)>,
    pub dirs: Vec<PathBuf>,
    /// Every plugin file the deck asked for, found or not, for `koma watch`.
    pub read: Vec<PathBuf>,
    #[cfg(feature = "plugins")]
    host: host::Host,
}

/// The result of looking a component up.
#[cfg_attr(not(feature = "plugins"), allow(dead_code))]
pub enum Lookup {
    /// No file for this name: not a plugin.
    Missing,
    /// The file is there but cannot be used.
    Broken(String),
    Found(Info),
}

impl Plugins {
    pub fn new(named: Vec<(String, PathBuf)>, dirs: Vec<PathBuf>) -> Plugins {
        Plugins {
            named,
            dirs,
            read: Vec::new(),
            #[cfg(feature = "plugins")]
            host: host::Host::new(),
        }
    }

    /// `chart.bar` → (`chart`, `bar`); `qr` → (`qr`, `qr`).
    pub fn split(name: &str) -> (&str, &str) {
        match name.split_once('.') {
            Some((p, c)) => (p, c),
            None => (name, name),
        }
    }

    /// The file for plugin `name`.
    pub fn file(&self, name: &str) -> Option<PathBuf> {
        if let Some((_, p)) = self.named.iter().find(|(n, _)| n == name) {
            return Some(p.clone());
        }
        self.dirs.iter().map(|d| d.join(format!("{name}.wasm"))).find(|p| p.is_file())
    }

    /// The plugins that can be named, by name; the earlier place wins.
    pub fn available(&self) -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = self.named.clone();
        for d in &self.dirs {
            let mut here: Vec<(String, PathBuf)> = std::fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "wasm"))
                .filter_map(|p| Some((p.file_stem()?.to_string_lossy().to_string(), p)))
                .collect();
            here.sort();
            for (n, p) in here {
                if !out.iter().any(|(m, _)| *m == n) {
                    out.push((n, p));
                }
            }
        }
        out
    }

    /// The plugins used, for the build's report.
    pub fn used(&self) -> Vec<(String, PathBuf)> {
        #[cfg(feature = "plugins")]
        return self.host.used();
        #[cfg(not(feature = "plugins"))]
        Vec::new()
    }

    pub fn lookup(&mut self, name: &str) -> Lookup {
        let (plugin, component) = Self::split(name);
        // The name becomes a file name; keep it to one.
        if plugin.is_empty() || !plugin.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            return Lookup::Missing;
        }
        let Some(path) = self.file(plugin) else {
            return Lookup::Missing;
        };
        if !self.read.contains(&path) {
            self.read.push(path.clone());
        }
        #[cfg(feature = "plugins")]
        {
            match self.host.load(plugin, &path) {
                Err(e) => Lookup::Broken(e),
                Ok(infos) => match infos.iter().find(|i| i.name == component) {
                    Some(i) => Lookup::Found(i.clone()),
                    // `::: qr2` for a plugin renamed or remapped from `qr`: its one component.
                    None if !name.contains('.') && infos.len() == 1 => Lookup::Found(infos[0].clone()),
                    None => {
                        let names: Vec<String> = infos.iter().map(|i| if i.name == plugin { i.name.clone() } else { format!("{plugin}.{}", i.name) }).collect();
                        Lookup::Broken(format!("{} has no component `{component}`; it has {}", path.display(), names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")))
                    }
                },
            }
        }
        #[cfg(not(feature = "plugins"))]
        {
            let _ = component;
            Lookup::Broken(format!("{} is a plugin, and this koma was built without plugin support (the `plugins` feature)", path.display()))
        }
    }

    #[cfg(feature = "plugins")]
    pub fn render(&mut self, name: &str, input: &host::Input) -> Result<host::Tree, String> {
        let (plugin, _) = Self::split(name);
        self.host.render(plugin, input)
    }
}

#[cfg(feature = "plugins")]
pub mod host {
    use super::Info;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use wasmtime::component::Linker;
    use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder};

    wasmtime::component::bindgen!({ path: "wit/koma-plugin.wit", world: "plugin" });

    pub use self::koma::plugin::types::*;

    /// About a second of work on a laptop.
    const FUEL: u64 = 2_000_000_000;
    const MEMORY: usize = 256 << 20;

    struct Loaded {
        path: PathBuf,
        component: wasmtime::component::Component,
        infos: Vec<Info>,
    }

    pub struct Host {
        engine: Option<Engine>,
        loaded: HashMap<String, Result<Loaded, String>>,
    }

    struct State {
        limits: StoreLimits,
    }

    impl Host {
        pub fn new() -> Host {
            Host { engine: None, loaded: HashMap::new() }
        }

        fn engine(&mut self) -> Result<Engine, String> {
            if let Some(e) = &self.engine {
                return Ok(e.clone());
            }
            let mut cfg = Config::new();
            cfg.consume_fuel(true);
            let e = Engine::new(&cfg).map_err(|e| format!("cannot start the plugin runtime: {e}"))?;
            self.engine = Some(e.clone());
            Ok(e)
        }

        pub fn used(&self) -> Vec<(String, PathBuf)> {
            let mut v: Vec<(String, PathBuf)> = self.loaded.iter().filter_map(|(n, l)| l.as_ref().ok().map(|l| (n.clone(), l.path.clone()))).collect();
            v.sort();
            v
        }

        fn store(engine: &Engine) -> Store<State> {
            let mut store = Store::new(engine, State { limits: StoreLimitsBuilder::new().memory_size(MEMORY).instances(16).build() });
            store.limiter(|s| &mut s.limits);
            let _ = store.set_fuel(FUEL);
            store
        }

        fn instantiate(engine: &Engine, component: &wasmtime::component::Component, path: &Path) -> Result<(Store<State>, Plugin), String> {
            let mut store = Self::store(engine);
            let linker: Linker<State> = Linker::new(engine);
            match Plugin::instantiate(&mut store, component, &linker) {
                Ok(p) => Ok((store, p)),
                Err(e) => {
                    let ty = component.component_type();
                    // The interface of shared types is koma's own; anything else is asked of the host.
                    let imports: Vec<String> = ty.imports(engine).map(|(n, _)| n.to_string()).filter(|n| !n.starts_with("koma:plugin/types")).map(|n| format!("`{n}`")).collect();
                    if imports.is_empty() {
                        Err(format!("cannot start {}: {e}", path.display()))
                    } else {
                        Err(format!(
                            "{} asks for {}, which koma does not give plugins; a plugin may not use files, the network, a clock or other WASI interfaces",
                            path.display(),
                            imports.join(", ")
                        ))
                    }
                }
            }
        }

        /// Compiles the plugin `name` once and asks it what it provides.
        pub fn load(&mut self, name: &str, path: &Path) -> Result<Vec<Info>, String> {
            if !self.loaded.contains_key(name) {
                let r = self.engine().and_then(|engine| {
                    let component = wasmtime::component::Component::from_file(&engine, path).map_err(|e| format!("cannot load plugin {}: {}", path.display(), first_line(&e)))?;
                    let (mut store, p) = Self::instantiate(&engine, &component, path)?;
                    let list = p.call_components(&mut store).map_err(|e| trap(path, &e))?;
                    let infos = list.into_iter().map(|c| Info { name: c.name, flags: c.flags, keys: c.keys, files: c.files }).collect();
                    Ok(Loaded { path: path.to_path_buf(), component, infos })
                });
                self.loaded.insert(name.to_string(), r);
            }
            match &self.loaded[name] {
                Ok(l) => Ok(l.infos.clone()),
                Err(e) => Err(e.clone()),
            }
        }

        pub fn render(&mut self, name: &str, input: &Input) -> Result<Tree, String> {
            let engine = self.engine()?;
            let Some(Ok(l)) = self.loaded.get(name) else {
                return Err(format!("plugin `{name}` is not loaded"));
            };
            let (mut store, p) = Self::instantiate(&engine, &l.component, &l.path)?;
            match p.call_render(&mut store, input) {
                Ok(r) => r,
                Err(e) => Err(trap(&l.path, &e)),
            }
        }
    }

    fn first_line(e: &wasmtime::Error) -> String {
        format!("{e:#}").lines().next().unwrap_or("").to_string()
    }

    fn trap(path: &Path, e: &wasmtime::Error) -> String {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match e.downcast_ref::<wasmtime::Trap>() {
            Some(wasmtime::Trap::OutOfFuel) => format!("{name} ran too long and was stopped"),
            Some(wasmtime::Trap::UnreachableCodeReached) => format!("{name} crashed (a panic, or an `unreachable` instruction)"),
            Some(wasmtime::Trap::StackOverflow) => format!("{name} ran out of stack"),
            Some(t) => format!("{name} failed: {t}"),
            None => format!("{name} failed: {}", first_line(e)),
        }
    }
}

/// Checks a plugin's tree before it is built: indexes in range, each node
/// used once, no loops, not too large or deep.
#[cfg(feature = "plugins")]
pub fn check_tree(t: &host::Tree) -> Result<(), String> {
    const MAX_NODES: usize = 20_000;
    const MAX_DEPTH: usize = 64;
    let n = t.nodes.len();
    if n == 0 || n > MAX_NODES {
        return Err(format!("the plugin returned {n} nodes; between 1 and {MAX_NODES} are allowed"));
    }
    if t.root as usize >= n {
        return Err(format!("the plugin's root is node {}, but it returned {n}", t.root));
    }
    let mut seen = vec![false; n];
    let mut stack = vec![(t.root as usize, 1usize)];
    seen[t.root as usize] = true;
    while let Some((i, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(format!("the plugin's tree is deeper than {MAX_DEPTH}"));
        }
        let node = &t.nodes[i];
        let is_stack = matches!(node.content, host::Content::Column(_) | host::Content::Row(_));
        if !is_stack && !node.children.is_empty() {
            return Err(format!("node {i} has children, but only a column or a row can"));
        }
        for &c in &node.children {
            let c = c as usize;
            if c >= n {
                return Err(format!("node {i} names child {c}, but the plugin returned {n} nodes"));
            }
            if seen[c] {
                return Err(format!("node {c} is used twice (or contains itself)"));
            }
            seen[c] = true;
            stack.push((c, depth + 1));
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "plugins"))]
mod tests {
    use super::host::*;
    use super::*;

    fn node(content: Content, children: Vec<u32>) -> Node {
        let e = Edges { top: 0.0, right: 0.0, bottom: 0.0, left: 0.0 };
        Node { content, children, width: None, height: None, fill: None, stroke: None, radius: 0.0, padding: e, grow: false }
    }

    #[test]
    fn trees_are_checked() {
        let col = || Content::Column(Stack { gap: 0.0, align: Align::Start });
        let tree = |nodes: Vec<Node>| Tree { nodes, root: 0, warnings: vec![] };
        assert!(check_tree(&tree(vec![node(col(), vec![1]), node(Content::Rect, vec![])])).is_ok());
        let err = |t: Tree| check_tree(&t).unwrap_err();
        assert!(err(tree(vec![])).contains("between 1"));
        assert!(err(tree(vec![node(col(), vec![0])])).contains("used twice"));
        assert!(err(tree(vec![node(col(), vec![1, 1]), node(Content::Rect, vec![])])).contains("used twice"));
        assert!(err(tree(vec![node(col(), vec![5])])).contains("names child 5"));
        assert!(err(tree(vec![node(Content::Rect, vec![0])])).contains("only a column or a row"));
        let deep: Vec<Node> = (0..100).map(|i| node(col(), if i < 99 { vec![i + 1] } else { vec![] })).collect();
        assert!(err(tree(deep)).contains("deeper"));
    }
}
