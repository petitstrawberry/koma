//! Plugins: components written in WASM.
//!
//! `::: qr` that is not a built-in component is looked for as `qr.wasm`;
//! `::: chart.bar` as the component `bar` of `chart.wasm`. The file is found
//! through `[plugins]` in mekuru.toml, then `[paths] plugins`, then
//! `MEKURU_PLUGIN_PATH`, then `~/.config/mekuru/plugins`. The interface is
//! `wit/mekuru-plugin.wit`.
//!
//! A plugin gets WASI, but only what mekuru.toml grants it: by default no files,
//! no network, a clock that stands still and randomness that repeats, so the
//! same deck always gives the same slides. Folders to read, the real clock and
//! real randomness can be granted per plugin (`[plugins.NAME]`); the network
//! never is. Each call gets a fresh instance with fuel, memory and time
//! limits; at the time limit it is cancelled and its thread ends. What the
//! plugin prints is shown at its component.

use std::path::PathBuf;

/// What mekuru.toml lets one plugin do beyond computing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grants {
    /// Folders it may read: the name it sees them by, and where they are.
    pub read: Vec<(String, PathBuf)>,
    /// The real time, instead of a clock standing at the Unix epoch.
    pub clock: bool,
    /// Real randomness, instead of the same bytes every run.
    pub random: bool,
}

impl Grants {
    /// For the build's report: `read data, clock`.
    pub fn describe(&self) -> String {
        let mut v: Vec<String> = self.read.iter().map(|(g, _)| format!("read {g}")).collect();
        if self.clock {
            v.push("clock".into());
        }
        if self.random {
            v.push("random".into());
        }
        v.join(", ")
    }
}

/// `[plugins]` in mekuru.toml: one plugin's file and grants.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub name: String,
    /// Where it is, when not found by its name.
    pub file: Option<PathBuf>,
    pub grants: Grants,
}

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
    /// `[plugins]` in mekuru.toml.
    pub settings: Vec<Setting>,
    pub dirs: Vec<PathBuf>,
    /// Every plugin file the deck asked for, found or not, for `mekuru watch`.
    pub read: Vec<PathBuf>,
    /// The plugins this build loaded, by name.
    #[cfg_attr(not(feature = "plugins"), allow(dead_code))]
    asked: Vec<String>,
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

/// Compiled plugins, kept from one build to the next (see `Session`).
#[cfg(feature = "plugins")]
pub type Cache = host::Host;
#[cfg(not(feature = "plugins"))]
#[derive(Default)]
pub struct Cache;

impl Plugins {
    pub fn new(settings: Vec<Setting>, dirs: Vec<PathBuf>) -> Plugins {
        Self::with_cache(settings, dirs, Cache::default())
    }

    /// Plugins compiled in an earlier build are used again while their files
    /// are unchanged.
    pub fn with_cache(settings: Vec<Setting>, dirs: Vec<PathBuf>, cache: Cache) -> Plugins {
        #[cfg(not(feature = "plugins"))]
        let _ = cache;
        Plugins {
            settings,
            dirs,
            read: Vec::new(),
            asked: Vec::new(),
            #[cfg(feature = "plugins")]
            host: cache,
        }
    }

    /// The compiled plugins, to keep for the next build.
    pub fn into_cache(self) -> Cache {
        #[cfg(feature = "plugins")]
        return self.host;
        #[cfg(not(feature = "plugins"))]
        Cache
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
        if let Some(p) = self.settings.iter().find(|s| s.name == name).and_then(|s| s.file.clone()) {
            return Some(p);
        }
        self.dirs.iter().map(|d| d.join(format!("{name}.wasm"))).find(|p| p.is_file())
    }

    /// The plugins that can be named, by name; the earlier place wins.
    pub fn available(&self) -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = self.settings.iter().filter_map(|s| Some((s.name.clone(), s.file.clone()?))).collect();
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

    /// What plugin `plugin` provides, as it declares it; nothing for one
    /// that cannot be loaded. Not counted as used by a build.
    pub fn provides(&mut self, plugin: &str) -> Vec<Info> {
        #[cfg(feature = "plugins")]
        {
            let Some(path) = self.file(plugin) else { return Vec::new() };
            let grants = self.settings.iter().find(|s| s.name == plugin).map(|s| s.grants.clone()).unwrap_or_default();
            self.host.load(plugin, &path, &grants).unwrap_or_default()
        }
        #[cfg(not(feature = "plugins"))]
        {
            let _ = plugin;
            Vec::new()
        }
    }

    /// The plugins used and what they were granted, for the build's report.
    pub fn used(&self) -> Vec<(String, PathBuf, Grants)> {
        #[cfg(feature = "plugins")]
        return self.host.used(&self.asked);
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
        let grants = self.settings.iter().find(|s| s.name == plugin).map(|s| s.grants.clone()).unwrap_or_default();
        for p in std::iter::once(&path).chain(grants.read.iter().map(|(_, h)| h)) {
            if !self.read.contains(p) {
                self.read.push(p.clone());
            }
        }
        #[cfg(feature = "plugins")]
        {
            if !self.asked.iter().any(|a| a == plugin) {
                self.asked.push(plugin.to_string());
            }
            match self.host.load(plugin, &path, &grants) {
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
            let _ = (component, grants);
            Lookup::Broken(format!("{} is a plugin, and this mekuru was built without plugin support (the `plugins` feature)", path.display()))
        }
    }

    /// Draws component `name`; `measure` answers the plugin's questions
    /// about the size of text.
    #[cfg(feature = "plugins")]
    pub fn render(&mut self, name: &str, input: &host::Input, measure: &mut host::Measure) -> host::Outcome<host::Tree> {
        let (plugin, _) = Self::split(name);
        self.host.render(plugin, input, measure)
    }
}

#[cfg(feature = "plugins")]
pub mod host {
    use super::{Grants, Info};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;
    use wasmtime::component::{Linker, ResourceTable};
    use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder};
    use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
    use wasmtime_wasi::{Deterministic, FsPerms, HostMonotonicClock, HostWallClock, WasiCtx, WasiCtxView, WasiView};

    wasmtime::component::bindgen!({
        path: "wit/mekuru-plugin.wit",
        world: "plugin",
        imports: { default: async },
        exports: { default: async },
    });

    pub use self::mekuru::plugin::types::*;

    /// About a second of work on a laptop.
    const FUEL: u64 = 2_000_000_000;
    const MEMORY: usize = 256 << 20;
    /// Waiting in WASI (a sleep, a read) burns no fuel; this bounds it.
    pub const TIMEOUT: Duration = Duration::from_secs(10);
    /// How often a running plugin lets the time limit be checked.
    const YIELD: u64 = 1_000_000;
    /// What a plugin may print, per call.
    const OUTPUT: usize = 64 << 10;
    /// What mekuru links: its own functions and wasmtime's WASI 0.2.
    const LINKED: &[&str] = &["mekuru:plugin/types", "measure", "wasi:cli/", "wasi:clocks/", "wasi:filesystem/", "wasi:io/", "wasi:random/", "wasi:sockets/"];

    /// Answers `measure` for a plugin: the size of a text as mekuru sets it.
    pub type Measure<'m> = dyn FnMut(&Text, Option<f32>) -> Result<Extent, String> + 'm;

    /// From the plugin's thread to the one waiting for it.
    enum Msg {
        Measure(Text, Option<f32>, tokio::sync::oneshot::Sender<Result<Extent, String>>),
        Done(Result<Answer, String>),
    }

    /// What is asked of a plugin.
    enum Call {
        Components,
        Render(Box<Input>),
    }

    enum Answer {
        Components(Vec<Component>),
        Render(Result<Tree, String>),
    }

    struct Loaded {
        path: PathBuf,
        component: wasmtime::component::Component,
        infos: Vec<Info>,
        grants: Grants,
    }

    pub struct Host {
        rt: Option<(Engine, Arc<Linker<State>>)>,
        /// How long one call may take.
        pub time_limit: Duration,
        /// How many times a plugin was compiled.
        pub compiles: usize,
        /// By name: the file and grants it was loaded with, and the result.
        loaded: HashMap<String, (PathBuf, Option<(std::time::SystemTime, u64)>, Grants, Result<Loaded, String>)>,
    }

    impl Default for Host {
        fn default() -> Host {
            Host::new()
        }
    }

    fn stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
        let m = std::fs::metadata(path).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    struct State {
        limits: StoreLimits,
        wasi: WasiCtx,
        table: ResourceTable,
        /// Where `measure` asks; the answer comes back on a channel of its own.
        ask: Sender<Msg>,
    }

    /// The shared types interface has no functions of its own.
    impl mekuru::plugin::types::Host for State {}

    impl PluginImports for State {
        async fn measure(&mut self, t: Text, width: Option<f32>) -> Result<Extent, String> {
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.ask.send(Msg::Measure(t, width, tx)).map_err(|_| "mekuru is no longer waiting".to_string())?;
            rx.await.map_err(|_| "mekuru is no longer waiting".to_string())?
        }
    }

    impl WasiView for State {
        fn ctx(&mut self) -> WasiCtxView<'_> {
            WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
        }
    }

    /// Time stands at the Unix epoch unless the plugin is granted the clock.
    struct Still;
    impl HostWallClock for Still {
        fn resolution(&self) -> Duration {
            Duration::from_secs(1)
        }
        fn now(&self) -> Duration {
            Duration::ZERO
        }
    }
    impl HostMonotonicClock for Still {
        fn resolution(&self) -> u64 {
            1
        }
        fn now(&self) -> u64 {
            0
        }
    }

    /// The same bytes every run, so a plugin's "random" choices repeat.
    fn noise(seed: u64) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        (0..256)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    /// What a call printed and what it returned.
    pub struct Outcome<R> {
        pub result: Result<R, String>,
        pub output: String,
    }

    impl Host {
        pub fn new() -> Host {
            Host { rt: None, time_limit: TIMEOUT, compiles: 0, loaded: HashMap::new() }
        }

        fn runtime(&mut self) -> Result<(Engine, Arc<Linker<State>>), String> {
            if let Some((e, l)) = &self.rt {
                return Ok((e.clone(), l.clone()));
            }
            let mut cfg = Config::new();
            cfg.consume_fuel(true);
            // iOS and its kin let no app write machine code and run it, so
            // there plugins are compiled to Pulley, wasmtime's interpreter.
            #[cfg(any(target_os = "ios", target_os = "tvos", target_os = "visionos"))]
            cfg.target("pulley64").map_err(|e| format!("cannot start the plugin runtime: {e}"))?;
            let engine = Engine::new(&cfg).map_err(|e| format!("cannot start the plugin runtime: {e}"))?;
            let mut linker: Linker<State> = Linker::new(&engine);
            wasmtime_wasi::p2::add_to_linker_async(&mut linker).map_err(|e| format!("cannot start the plugin runtime: {e}"))?;
            Plugin::add_to_linker::<State, wasmtime::component::HasSelf<State>>(&mut linker, |s| s).map_err(|e| format!("cannot start the plugin runtime: {e}"))?;
            let linker = Arc::new(linker);
            self.rt = Some((engine.clone(), linker.clone()));
            Ok((engine, linker))
        }

        /// The plugins among `names` that loaded.
        pub fn used(&self, names: &[String]) -> Vec<(String, PathBuf, Grants)> {
            let mut v: Vec<(String, PathBuf, Grants)> = names.iter().filter_map(|n| self.loaded.get(n)?.3.as_ref().ok().map(|l| (n.clone(), l.path.clone(), l.grants.clone()))).collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        }

        /// A fresh store whose WASI gives exactly what `grants` allows.
        fn store(engine: &Engine, grants: &Grants, out: &MemoryOutputPipe, ask: Sender<Msg>) -> Result<Store<State>, String> {
            let mut b = WasiCtx::builder();
            b.stdout(out.clone()).stderr(out.clone());
            b.allow_tcp(false).allow_udp(false).allow_ip_name_lookup(false);
            if !grants.clock {
                b.wall_clock(Still).monotonic_clock(Still);
            }
            if !grants.random {
                b.secure_random(Deterministic::new(noise(1))).insecure_random(Deterministic::new(noise(2))).insecure_random_seed(3);
            }
            for (guest, host) in &grants.read {
                b.preopened_dir(host, guest, FsPerms::ReadOnly).map_err(|e| format!("cannot open {} for the plugin: {e}", host.display()))?;
            }
            let state = State { limits: StoreLimitsBuilder::new().memory_size(MEMORY).instances(16).build(), wasi: b.build(), table: ResourceTable::new(), ask };
            let mut store = Store::new(engine, state);
            store.limiter(|s| &mut s.limits);
            let _ = store.set_fuel(FUEL);
            let _ = store.fuel_async_yield_interval(Some(YIELD));
            Ok(store)
        }

        /// Runs `call` on a fresh instance, on a thread of its own, under a
        /// time limit: at the limit the call is dropped, store and all, and
        /// the thread ends. This thread answers `measure` meanwhile and joins
        /// the plugin's thread before returning, so nothing is left running.
        fn call(&mut self, component: &wasmtime::component::Component, path: &Path, grants: &Grants, measure: &mut Measure, call: Call) -> Outcome<Answer> {
            let (engine, linker) = match self.runtime() {
                Ok(r) => r,
                Err(e) => return Outcome { result: Err(e), output: String::new() },
            };
            let out = MemoryOutputPipe::new(OUTPUT);
            let (tx, rx) = channel::<Msg>();
            let (c, p, g, o) = (component.clone(), path.to_path_buf(), grants.clone(), out.clone());
            let limit = self.time_limit;
            let worker = std::thread::spawn(move || {
                let result = (|| {
                    let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().map_err(|e| format!("cannot run {}: {e}", file_name(&p)))?;
                    let ask = tx.clone();
                    let run = async {
                        let mut store = Self::store(&engine, &g, &o, ask)?;
                        let plugin = Plugin::instantiate_async(&mut store, &c, &linker).await.map_err(|err| missing(&engine, &c, &p, &err))?;
                        match call {
                            Call::Components => plugin.call_components(&mut store).await.map(Answer::Components),
                            Call::Render(input) => plugin.call_render(&mut store, &input).await.map(Answer::Render),
                        }
                        .map_err(|err| trap(&p, &err))
                    };
                    let r = rt.block_on(async { tokio::time::timeout(limit, run).await });
                    // Blocking work WASI started (a file read) is not waited for.
                    rt.shutdown_background();
                    r.unwrap_or_else(|_| Err(format!("{} did not finish in {} s and was stopped", file_name(&p), limit.as_secs_f32())))
                })();
                let _ = tx.send(Msg::Done(result));
            });
            let result = loop {
                match rx.recv() {
                    Ok(Msg::Measure(t, w, reply)) => {
                        let _ = reply.send(measure(&t, w));
                    }
                    Ok(Msg::Done(r)) => break r,
                    Err(_) => break Err(format!("{} stopped without an answer", file_name(path))),
                }
            };
            let _ = worker.join();
            let output = String::from_utf8_lossy(&out.contents()).trim_end().to_string();
            Outcome { result, output }
        }

        /// Compiles the plugin `name` once and asks it what it provides.
        pub fn load(&mut self, name: &str, path: &Path, grants: &Grants) -> Result<Vec<Info>, String> {
            let now = stamp(path);
            // Another file under this name, other grants, or the file changed.
            if self.loaded.get(name).is_some_and(|(p, s, g, _)| p != path || *s != now || g != grants) {
                self.loaded.remove(name);
            }
            if !self.loaded.contains_key(name) {
                let r = (|| {
                    let (engine, _) = self.runtime()?;
                    self.compiles += 1;
                    let component = wasmtime::component::Component::from_file(&engine, path).map_err(|e| format!("cannot load plugin {}: {}", path.display(), first_line(&e)))?;
                    let mut none = |_: &Text, _: Option<f32>| Err("text cannot be measured while listing components".to_string());
                    let list = match self.call(&component, path, grants, &mut none, Call::Components).result? {
                        Answer::Components(l) => l,
                        Answer::Render(_) => unreachable!(),
                    };
                    let infos = list.into_iter().map(|c| Info { name: c.name, flags: c.flags, keys: c.keys, files: c.files }).collect();
                    Ok(Loaded { path: path.to_path_buf(), component, infos, grants: grants.clone() })
                })();
                self.loaded.insert(name.to_string(), (path.to_path_buf(), now, grants.clone(), r));
            }
            match &self.loaded[name].3 {
                Ok(l) => Ok(l.infos.clone()),
                Err(e) => Err(e.clone()),
            }
        }

        pub fn render(&mut self, name: &str, input: &Input, measure: &mut Measure) -> Outcome<Tree> {
            let Some((_, _, _, Ok(l))) = self.loaded.get(name) else {
                return Outcome { result: Err(format!("plugin `{name}` is not loaded")), output: String::new() };
            };
            let (component, path, grants) = (l.component.clone(), l.path.clone(), l.grants.clone());
            let o = self.call(&component, &path, &grants, measure, Call::Render(Box::new(input.clone())));
            let result = match o.result {
                Ok(Answer::Render(r)) => r,
                Ok(Answer::Components(_)) => unreachable!(),
                Err(e) => Err(e),
            };
            Outcome { result, output: o.output }
        }
    }

    fn file_name(path: &Path) -> String {
        path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
    }

    /// Why a plugin could not start: usually an import mekuru does not link.
    fn missing(engine: &Engine, c: &wasmtime::component::Component, path: &Path, e: &wasmtime::Error) -> String {
        let ty = c.component_type();
        let unmet: Vec<String> = ty
            .imports(engine)
            .map(|(n, _)| n.to_string())
            .filter(|n| !LINKED.iter().any(|w| n.starts_with(w)))
            .map(|n| format!("`{n}`"))
            .collect();
        if unmet.is_empty() {
            format!("cannot start {}: {}", path.display(), first_line(e))
        } else {
            format!("{} asks for {}, which mekuru does not give plugins", path.display(), unmet.join(", "))
        }
    }

    fn first_line(e: &wasmtime::Error) -> String {
        format!("{e:#}").lines().next().unwrap_or("").to_string()
    }

    fn trap(path: &Path, e: &wasmtime::Error) -> String {
        let name = file_name(path);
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
