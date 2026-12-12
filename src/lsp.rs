//! `mekuru lsp`: a language server over standard input and output, for
//! editors. It answers from the editor's text, saved or not: diagnostics as
//! a build would report them, what can be typed at the cursor, and a few
//! words on what is written there. (No outline: an editor's Markdown
//! support already lists the headings, which are the slides' titles.)
//!
//! Only decks are answered for (Markdown whose front matter says `mekuru:`);
//! other Markdown files an editor opens get nothing, and no diagnostics.

use mekuru::complete::Kind;
use mekuru::lex;
use mekuru::{Options, Search, Session, Severity};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// How long typing must pause before a deck is checked again.
const PAUSE: Duration = Duration::from_millis(250);

struct Doc {
    text: String,
    version: Option<i64>,
    /// Checked since it last changed.
    checked: bool,
}

/// Whether `text` is a mekuru deck: front matter with a `mekuru:` line.
pub fn is_deck(text: &str) -> bool {
    let mut lines = text.lines();
    lines.next().is_some_and(|l| l.trim() == "---") && lines.take(200).take_while(|l| l.trim() != "---").any(|l| l.split_once(':').is_some_and(|(k, _)| k.trim() == "mekuru"))
}

/// The path of a `file:` URI; nothing for other schemes.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // `file://host/path`: only the local host has a path here.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let mut bytes = Vec::with_capacity(rest.len());
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match (raw[i], raw.get(i + 1).copied().and_then(hex), raw.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                bytes.push(h * 16 + l);
                i += 3;
            }
            (b, _, _) => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    // `file:///C:/…` on Windows.
    let path = if cfg!(windows) { path.trim_start_matches('/').to_string() } else { path };
    Some(PathBuf::from(path))
}

/// The byte offset of a position: lines from 0, characters in UTF-16 units.
/// A place past the end of its line is the end of the line.
pub fn offset_at(text: &str, line: usize, character: usize) -> usize {
    let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let rest = text[start..].split('\n').next().unwrap_or("").trim_end_matches('\r');
    let mut units = 0;
    for (i, c) in rest.char_indices() {
        if units >= character {
            return start + i;
        }
        units += c.len_utf16();
    }
    start + rest.len()
}

/// The position of byte `offset`, as `{line, character}`.
fn position(text: &str, offset: usize) -> Value {
    let offset = offset.min(text.len());
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    json!({ "line": text[..line_start].matches('\n').count(), "character": text[line_start..offset].encode_utf16().count() })
}

fn range(text: &str, start: usize, end: usize) -> Value {
    json!({ "start": position(text, start), "end": position(text, end) })
}

/// The token types `mekuru lsp` answers with, by their number, and the kind
/// each stands for. An editor maps each to a colour of its theme, by the
/// kind's role.
const TOKEN_TYPES: [(&str, lex::Kind); 13] = [
    ("mekuruLayout", lex::Kind::Layout),
    ("mekuruFence", lex::Kind::Fence),
    ("mekuruComponent", lex::Kind::Component),
    ("mekuruPlugin", lex::Kind::Plugin),
    ("mekuruBrace", lex::Kind::Brace),
    ("mekuruId", lex::Kind::AttrId),
    ("mekuruFlag", lex::Kind::AttrFlag),
    ("mekuruKey", lex::Kind::AttrKey),
    ("mekuruEquals", lex::Kind::AttrEquals),
    ("mekuruValue", lex::Kind::AttrValue),
    ("mekuruNumber", lex::Kind::AttrNumber),
    ("mekuruColor", lex::Kind::AttrColor),
    ("mekuruReference", lex::Kind::Reference),
];

fn token_type(kind: lex::Kind) -> Option<u32> {
    TOKEN_TYPES.iter().position(|(_, k)| *k == kind).map(|i| i as u32)
}

/// A deck's mekuru notation as LSP semantic tokens: five numbers a token, each
/// placed relative to the one before, lengths in UTF-16 units.
pub fn semantic_tokens(text: &str) -> Vec<u32> {
    let mut data = Vec::new();
    if !is_deck(text) {
        return data;
    }
    let (mut line, mut line_start, mut last_line, mut last_col, mut last_end) = (0u32, 0usize, 0u32, 0u32, 0usize);
    // A ```mekuru block is the grammar's to colour, as a ```rust block is.
    for t in lex::deck_tokens(text) {
        // In order and never one inside another, as the protocol asks.
        let Some(kind) = token_type(t.kind).filter(|_| t.start >= last_end) else { continue };
        while let Some(n) = text[line_start..t.start].find('\n') {
            line_start += n + 1;
            line += 1;
        }
        let units = |s: &str| s.encode_utf16().count() as u32;
        let col = units(&text[line_start..t.start]);
        data.extend([line - last_line, if line == last_line { col - last_col } else { col }, units(&text[t.start..t.end]), kind, 0]);
        (last_line, last_col, last_end) = (line, col, t.end);
    }
    data
}

fn send(out: &mut impl Write, message: &Value) {
    let body = message.to_string();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = out.flush();
}

/// Reads one message; `None` when the editor has closed the stream.
fn read(input: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().ok();
            }
        }
    }
    let mut body = vec![0; length?];
    input.read_exact(&mut body).ok()?;
    // A message that is not JSON is skipped, not the end of the stream.
    Some(serde_json::from_slice(&body).unwrap_or(Value::Null))
}

pub struct Server {
    search: Search,
    session: Session,
    docs: HashMap<String, Doc>,
    /// Set by `shutdown`; `exit` then ends cleanly.
    stopping: bool,
    /// How often mekuru stopped unexpectedly and the server went on.
    pub recovered: usize,
}

/// What `handle` asks of the loop that called it.
#[derive(PartialEq, Debug)]
pub enum Next {
    Go,
    Exit(u8),
}

impl Server {
    pub fn new(search: Search) -> Server {
        Server { session: Session::new(search.clone()), search, docs: HashMap::new(), stopping: false, recovered: 0 }
    }

    /// Runs `work`; if mekuru panics in it (a bug, met on half-typed text),
    /// the server goes on with a fresh session instead of dying with the
    /// editor's documents.
    fn guarded<T>(&mut self, work: impl FnOnce(&mut Server) -> T) -> Option<T> {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(self))) {
            Ok(v) => Some(v),
            Err(_) => {
                self.recovered += 1;
                // What the session holds may be half made.
                self.session = Session::new(self.search.clone());
                None
            }
        }
    }

    /// Whether a deck changed and has not been checked since.
    pub fn unchecked(&self) -> bool {
        self.docs.values().any(|d| !d.checked)
    }

    /// Checks the decks that changed, and publishes what was found.
    pub fn check(&mut self, out: &mut impl Write) {
        let uris: Vec<String> = self.docs.iter().filter(|(_, d)| !d.checked).map(|(u, _)| u.clone()).collect();
        for uri in uris {
            let diagnostics = self.guarded(|s| s.diagnostics(&uri)).unwrap_or_else(|| {
                vec![json!({ "range": range("", 0, 0), "severity": 1, "source": "mekuru", "message": "mekuru stopped unexpectedly while checking this deck\nthis is a bug in mekuru; the deck's text is safe" })]
            });
            let Some(doc) = self.docs.get_mut(&uri) else { continue };
            doc.checked = true;
            let mut params = json!({ "uri": uri, "diagnostics": diagnostics });
            if let Some(v) = doc.version {
                params["version"] = json!(v);
            }
            send(out, &json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params }));
        }
    }

    fn diagnostics(&mut self, uri: &str) -> Vec<Value> {
        let Some(doc) = self.docs.get(uri) else { return Vec::new() };
        let Some(path) = path_of(uri).filter(|_| is_deck(&doc.text)) else { return Vec::new() };
        let text = doc.text.clone();
        let built = self.session.compile_text(&path, text.clone(), &Options::default());
        built
            .diagnostics()
            .into_iter()
            // What a build prints for the record (the fonts and settings in use) is not a problem.
            .filter(|d| !(d.severity == Severity::Note && d.span.is_none()))
            .map(|d| {
                // What has no place in the text (a missing font, a theme) is shown at the top.
                let (start, end) = d.span.map_or((0, 0), |s| (s.start, s.end));
                let message = match &d.hint {
                    Some(h) => format!("{}\n{h}", d.message),
                    None => d.message.clone(),
                };
                let severity = match d.severity {
                    Severity::Error => 1,
                    Severity::Warning => 2,
                    Severity::Note => 3,
                };
                json!({ "range": range(&text, start, end), "severity": severity, "source": "mekuru", "message": message })
            })
            .collect()
    }

    /// The document and the byte offset a request points at, for a deck.
    fn place(&self, params: &Value) -> Option<(PathBuf, &str, usize)> {
        let uri = params["textDocument"]["uri"].as_str()?;
        let doc = self.docs.get(uri).filter(|d| is_deck(&d.text))?;
        let at = &params["position"];
        Some((path_of(uri)?, &doc.text, offset_at(&doc.text, at["line"].as_u64()? as usize, at["character"].as_u64()? as usize)))
    }

    fn completion(&mut self, params: &Value) -> Value {
        let Some((path, text, offset)) = self.place(params).map(|(p, t, o)| (p, t.to_string(), o)) else { return Value::Null };
        let found = self.session.complete(&text, offset, &path);
        let replace = range(&text, found.start, found.end);
        let items: Vec<Value> = found
            .items
            .iter()
            .enumerate()
            .map(|(n, i)| {
                // CompletionItemKind: what gives each its icon.
                let kind = match i.kind {
                    Kind::Key => 10,
                    Kind::Value => 20,
                    Kind::Layout => 7,
                    Kind::Component => 3,
                    Kind::Plugin => 9,
                    Kind::Flag => 14,
                    Kind::Attribute => 5,
                    Kind::File => 17,
                };
                let mut item = json!({
                    "label": i.label,
                    "kind": kind,
                    "filterText": i.label,
                    // mekuru's order: its own before plugins, flags before keys.
                    "sortText": format!("{n:04}"),
                    "textEdit": { "range": replace, "newText": i.insert },
                });
                if !i.detail.is_empty() {
                    item["documentation"] = json!({ "kind": "markdown", "value": i.detail });
                }
                // After `kind=`, `figs/` or `theme: ` the values come next.
                if i.insert.ends_with(['=', '/']) || i.insert.ends_with(": ") {
                    item["command"] = json!({ "title": "", "command": "editor.action.triggerSuggest" });
                }
                item
            })
            .collect();
        json!({ "isIncomplete": false, "items": items })
    }

    fn hover(&mut self, params: &Value) -> Value {
        let Some((path, text, offset)) = self.place(params).map(|(p, t, o)| (p, t.to_string(), o)) else { return Value::Null };
        let Some(h) = self.session.hover(&text, offset, &path) else { return Value::Null };
        let what = match h.kind {
            Kind::Key => "deck setting",
            Kind::Value => "value",
            Kind::Layout => "layout",
            Kind::Component => "component",
            Kind::Plugin => "plugin component",
            Kind::Flag => "flag",
            Kind::Attribute => "attribute",
            Kind::File => "file",
        };
        let mut value = format!("`{}` — {what}", h.label);
        if !h.detail.is_empty() {
            value.push_str("\n\n");
            value.push_str(&h.detail);
        }
        json!({ "contents": { "kind": "markdown", "value": value }, "range": range(&text, h.start, h.end) })
    }

    /// Takes one message from the editor and answers it.
    pub fn handle(&mut self, message: &Value, out: &mut impl Write) -> Next {
        let method = message["method"].as_str().unwrap_or("");
        let params = &message["params"];
        let id = message.get("id").filter(|i| !i.is_null());
        let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
        let result = match method {
            "initialize" => Some(json!({
                "capabilities": {
                    "positionEncoding": "utf-16",
                    // Whole documents: decks are small, and it cannot go out of step.
                    "textDocumentSync": { "openClose": true, "change": 1 },
                    "completionProvider": { "triggerCharacters": [" ", ":", "{", ".", "=", "(", "/"] },
                    "hoverProvider": true,
                    // mekuru's own notation only: the editor's Markdown colours the rest.
                    "semanticTokensProvider": { "legend": { "tokenTypes": TOKEN_TYPES.map(|(n, _)| n), "tokenModifiers": [] }, "full": true },
                },
                "serverInfo": { "name": "mekuru", "version": env!("CARGO_PKG_VERSION") },
            })),
            "shutdown" => {
                self.stopping = true;
                Some(Value::Null)
            }
            "exit" => return Next::Exit(if self.stopping { 0 } else { 1 }),
            "textDocument/didOpen" => {
                let text = params["textDocument"]["text"].as_str().unwrap_or("").to_string();
                self.docs.insert(uri, Doc { text, version: params["textDocument"]["version"].as_i64(), checked: false });
                None
            }
            "textDocument/didChange" => {
                // Full sync: the last change is the whole text.
                if let Some(text) = params["contentChanges"].as_array().and_then(|c| c.last()).and_then(|c| c["text"].as_str()) {
                    self.docs.insert(uri, Doc { text: text.to_string(), version: params["textDocument"]["version"].as_i64(), checked: false });
                }
                None
            }
            "textDocument/didClose" => {
                if self.docs.remove(&uri).is_some() {
                    // What was shown for it goes with it.
                    send(out, &json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri, "diagnostics": [] } }));
                }
                None
            }
            "textDocument/completion" => Some(self.guarded(|s| s.completion(params)).unwrap_or(Value::Null)),
            "textDocument/hover" => Some(self.guarded(|s| s.hover(params)).unwrap_or(Value::Null)),
            "textDocument/semanticTokens/full" => Some(json!({ "data": self.docs.get(&uri).map(|d| semantic_tokens(&d.text)).unwrap_or_default() })),
            _ => {
                // A request must be answered; a notification mekuru does not know is ignored.
                if let Some(id) = id {
                    send(out, &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("mekuru does not answer `{method}`") } }));
                }
                return Next::Go;
            }
        };
        if let (Some(id), Some(result)) = (id, result) {
            send(out, &json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        }
        Next::Go
    }
}

pub fn run() -> ExitCode {
    // Messages are read on their own thread, so a pause in typing can be told
    // from the editor having nothing to say.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut input = std::io::BufReader::new(std::io::stdin().lock());
        while let Some(m) = read(&mut input) {
            if tx.send(m).is_err() {
                break;
            }
        }
    });
    let mut out = std::io::stdout().lock();
    let mut server = Server::new(Search::from_env());
    loop {
        let message = if server.unchecked() {
            match rx.recv_timeout(PAUSE) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => {
                    server.check(&mut out);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return ExitCode::from(1),
            }
        } else {
            match rx.recv() {
                Ok(m) => m,
                // The editor went away without saying so.
                Err(_) => return ExitCode::from(1),
            }
        };
        if let Next::Exit(code) = server.handle(&message, &mut out) {
            return ExitCode::from(code);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The messages in `out`, as the editor would read them.
    fn sent(out: &[u8]) -> Vec<Value> {
        let mut input = std::io::BufReader::new(out);
        std::iter::from_fn(|| read(&mut input)).collect()
    }

    fn request(server: &mut Server, id: u32, method: &str, params: Value) -> Value {
        let mut out = Vec::new();
        server.handle(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }), &mut out);
        let mut all = sent(&out);
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(all[0]["id"], id);
        all.remove(0)["result"].take()
    }

    fn notify(server: &mut Server, method: &str, params: Value) -> Vec<Value> {
        let mut out = Vec::new();
        server.handle(&json!({ "jsonrpc": "2.0", "method": method, "params": params }), &mut out);
        sent(&out)
    }

    #[test]
    fn a_deck_is_checked_completed_and_explained() {
        let dir = std::env::temp_dir().join(format!("mekuru lsp {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A path with a space and Japanese, as an editor sends it.
        let uri = format!("file://{}/%E7%99%BA%E8%A1%A8.md", dir.display().to_string().replace(' ', "%20"));
        assert_eq!(path_of(&uri).unwrap(), dir.join("発表.md"));
        let mut s = Server::new(Search::default());
        let caps = request(&mut s, 1, "initialize", json!({}));
        assert_eq!(caps["capabilities"]["textDocumentSync"]["change"], 1);

        // Never saved: the text is the editor's. 😀 is two UTF-16 units.
        let text = "---\nmekuru: 1\n---\n\n## こんにちは😀 {nope=1}\n\n::: callout {kind=tip}\n本文\n:::\n\n--- section\n\n# 次\n";
        assert!(notify(&mut s, "textDocument/didOpen", json!({ "textDocument": { "uri": uri, "version": 1, "text": text } })).is_empty());
        assert!(s.unchecked());
        let mut out = Vec::new();
        s.check(&mut out);
        assert!(!s.unchecked());
        let published = sent(&out);
        assert_eq!(published.len(), 1);
        let p = &published[0]["params"];
        assert_eq!((p["uri"].as_str(), p["version"].as_i64()), (Some(uri.as_str()), Some(1)));
        let d = p["diagnostics"].as_array().unwrap().iter().find(|d| d["severity"] == 1).unwrap_or_else(|| panic!("an error in {p}"));
        assert!(d["message"].as_str().unwrap().contains("nope"), "{d}");
        assert!(p["diagnostics"].as_array().unwrap().iter().all(|d| d["range"]["end"] != json!({ "line": 0, "character": 0 })), "not a build's notes: {p}");
        // `## こんにちは😀 ` is 3 + 5 + 2 + 1 units; the braces follow.
        assert_eq!((d["range"]["start"]["line"].as_u64(), d["range"]["start"]["character"].as_u64()), (Some(4), Some(11)), "{d}");

        let at = |line: u32, character: u32| json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } });
        // `::: callout {kind=|tip}`
        let c = request(&mut s, 2, "textDocument/completion", at(6, 18));
        let labels: Vec<&str> = c["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["note", "tip", "warn", "danger"]);
        // `::: ca|llout`: the typed part is what is replaced.
        let c = request(&mut s, 3, "textDocument/completion", at(6, 6));
        let callout = c["items"].as_array().unwrap().iter().find(|i| i["label"] == "callout").unwrap();
        assert_eq!(callout["textEdit"]["range"], json!({ "start": { "line": 6, "character": 4 }, "end": { "line": 6, "character": 6 } }));
        assert!(callout["documentation"]["value"].as_str().unwrap().contains("kind="));

        let h = request(&mut s, 4, "textDocument/hover", at(6, 15));
        assert!(h["contents"]["value"].as_str().unwrap().starts_with("`kind=` — attribute"), "{h}");
        assert_eq!(h["range"]["start"]["character"], 13);
        assert_eq!(request(&mut s, 5, "textDocument/hover", at(7, 1)), Value::Null, "prose");

        // Fixed in the editor: the diagnostics go.
        notify(&mut s, "textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text.replace(" {nope=1}", "") }] }));
        let mut out = Vec::new();
        s.check(&mut out);
        // The emoji the fonts lack is still a warning.
        assert!(sent(&out)[0]["params"]["diagnostics"].as_array().unwrap().iter().all(|d| d["severity"] == 2));

        // Markdown that is not a deck is left alone.
        let other = format!("file://{}/README.md", dir.display().to_string().replace(' ', "%20"));
        notify(&mut s, "textDocument/didOpen", json!({ "textDocument": { "uri": other, "version": 1, "text": "# README\n\n::: ca {nope=1}\n" } }));
        let mut out = Vec::new();
        s.check(&mut out);
        assert_eq!(sent(&out)[0]["params"]["diagnostics"], json!([]));
        assert_eq!(request(&mut s, 7, "textDocument/completion", json!({ "textDocument": { "uri": other }, "position": { "line": 2, "character": 6 } })), Value::Null);

        // Closing clears what was shown; an unknown request is refused, not left hanging.
        assert_eq!(notify(&mut s, "textDocument/didClose", json!({ "textDocument": { "uri": uri } }))[0]["params"]["diagnostics"], json!([]));
        let mut out = Vec::new();
        s.handle(&json!({ "jsonrpc": "2.0", "id": 8, "method": "textDocument/definition", "params": {} }), &mut out);
        assert_eq!(sent(&out)[0]["error"]["code"], -32601);
        assert!(notify(&mut s, "$/setTrace", json!({})).is_empty());
        assert_eq!(request(&mut s, 9, "shutdown", Value::Null), Value::Null);
        assert_eq!(s.handle(&json!({ "jsonrpc": "2.0", "method": "exit" }), &mut Vec::new()), Next::Exit(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mekuru_notation_is_told_to_the_editor() {
        let text = "---\nmekuru: 1\n---\n\n--- title\n\n# 題\n\n::: callout {kind=warn}\n😀あ[印]{.mark}\n:::\n";
        let mut s = Server::new(Search::default());
        let init = request(&mut s, 1, "initialize", json!({}));
        let types: Vec<String> = init["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect();
        notify(&mut s, "textDocument/didOpen", json!({ "textDocument": { "uri": "file:///d.md", "version": 1, "text": text } }));
        let data = request(&mut s, 2, "textDocument/semanticTokens/full", json!({ "textDocument": { "uri": "file:///d.md" } }));
        let data: Vec<u64> = data["data"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap()).collect();
        // Back to (line, character, length, type).
        let (mut line, mut col) = (0, 0);
        let seen: Vec<(u64, u64, u64, &str)> = data
            .chunks(5)
            .map(|t| {
                col = if t[0] == 0 { col + t[1] } else { t[1] };
                line += t[0];
                (line, col, t[2], types[t[3] as usize].as_str())
            })
            .collect();
        assert_eq!(
            seen,
            [
                (4, 4, 5, "mekuruLayout"),
                (8, 0, 3, "mekuruFence"),
                (8, 4, 7, "mekuruComponent"),
                (8, 12, 1, "mekuruBrace"),
                (8, 13, 4, "mekuruKey"),
                (8, 17, 1, "mekuruEquals"),
                (8, 18, 4, "mekuruValue"),
                (8, 22, 1, "mekuruBrace"),
                // After an emoji (two units) and a kana (one).
                (9, 6, 1, "mekuruBrace"),
                (9, 7, 5, "mekuruFlag"),
                (9, 12, 1, "mekuruBrace"),
                (10, 0, 3, "mekuruFence"),
            ]
        );
        // Markdown that is not a deck is left alone.
        notify(&mut s, "textDocument/didOpen", json!({ "textDocument": { "uri": "file:///n.md", "version": 1, "text": "# 題\n\n::: callout\n:::\n" } }));
        assert_eq!(request(&mut s, 3, "textDocument/semanticTokens/full", json!({ "textDocument": { "uri": "file:///n.md" } }))["data"], json!([]));
    }

    /// The VS Code extension says which scope each token type is coloured
    /// by. It must be the scope of the kind's role, or the two would drift.
    #[test]
    fn the_extension_colours_by_the_roles() {
        let package: Value = serde_json::from_str(include_str!("../editors/vscode/package.json")).unwrap();
        let scopes = &package["contributes"]["semanticTokenScopes"][0]["scopes"];
        let declared: Vec<&str> = package["contributes"]["semanticTokenTypes"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
        assert_eq!(declared, TOKEN_TYPES.map(|(n, _)| n));
        for (name, kind) in TOKEN_TYPES {
            assert!(kind.is_mekuru(), "{name}");
            let scope = scopes[name][0].as_str().unwrap_or_else(|| panic!("no scope for {name}"));
            let role = kind.role().scope();
            assert!(scope == role || scope.starts_with(&format!("{role}.")), "{name} is coloured by `{scope}`, not by `{role}`");
            // And the grammar, which colours when there is no server, has it too.
            assert!(include_str!("../editors/vscode/syntaxes/mekuru.injection.json").contains(scope), "the grammar has no `{scope}`");
        }
    }

    #[test]
    fn places_are_counted_as_editors_count() {
        let text = "---\nmekuru: 1\n---\n\n## 日本語😀 {.s\n";
        let at = offset_at(text, 4, 3 + 3 + 2 + 4);
        assert_eq!(&text[..at], "---\nmekuru: 1\n---\n\n## 日本語😀 {.s");
        assert_eq!(position(text, at), json!({ "line": 4, "character": 12 }));
        assert_eq!(offset_at(text, 1, 99), "---\nmekuru: 1".len(), "past the end of a line is its end");
        assert_eq!(offset_at(text, 99, 0), text.len());
        assert_eq!(offset_at("a\r\nb", 0, 5), 1, "a line ends before its \\r");
        assert!(is_deck(text) && !is_deck("# a\n") && !is_deck("---\ntitle: a\n---\n"));
    }

    /// The tour as it would be while typing it: at every line's end, and at
    /// places inside lines, the server answers without mekuru stopping.
    #[test]
    fn half_typed_decks_are_answered() {
        let tour = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/tour.md");
        let text = std::fs::read_to_string(&tour).unwrap();
        let uri = format!("file://{}", tour.display());
        let mut s = Server::new(Search::default());
        let mut cuts: Vec<usize> = text.char_indices().map(|(i, _)| i).step_by(5).collect();
        cuts.extend(text.match_indices('\n').map(|(i, _)| i));
        cuts.push(text.len());
        cuts.sort();
        cuts.dedup();
        for (n, cut) in cuts.iter().copied().enumerate() {
            let typed = &text[..cut];
            notify(&mut s, "textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": n }, "contentChanges": [{ "text": typed }] }));
            let line = typed.matches('\n').count();
            let character = typed[typed.rfind('\n').map_or(0, |i| i + 1)..].encode_utf16().count();
            let at = json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } });
            request(&mut s, 1, "textDocument/completion", at.clone());
            // Also over the whole text, where the cursor has words after it.
            notify(&mut s, "textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": n }, "contentChanges": [{ "text": text }] }));
            request(&mut s, 2, "textDocument/hover", at);
            // Checking typesets the deck: at the line ends, a few of them.
            if typed.ends_with(char::is_alphanumeric) || n % 40 != 0 {
                continue;
            }
            notify(&mut s, "textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": n }, "contentChanges": [{ "text": typed }] }));
            let mut out = Vec::new();
            s.check(&mut out);
            let published = sent(&out);
            assert!(!published[0]["params"]["diagnostics"].to_string().contains("stopped unexpectedly"), "at byte {cut}");
            assert_eq!(s.recovered, 0, "mekuru stopped at or before byte {cut}");
        }
        assert_eq!(s.recovered, 0);
    }
}
