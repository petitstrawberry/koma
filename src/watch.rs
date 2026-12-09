//! `koma watch`: rebuild whenever an input changes, and open the result once.
//! `--pdf` (the default) opens the PDF in the system viewer; `--html` serves
//! the output directory over HTTP and opens the page. The served HTML polls
//! `/__koma/status` and reloads itself after a successful build, keeping its
//! slide and step (the URL hash); a failed build shows the diagnostics over
//! the page instead.

use crate::{compile, Args};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Appended to the HTML in watch mode.
pub const LIVE_SCRIPT: &str = r#"<script>(()=>{
const box=document.createElement('pre');
box.style.cssText='position:fixed;left:0;right:0;bottom:0;max-height:60vh;overflow:auto;margin:0;padding:16px 20px;background:rgba(28,30,33,.94);color:#f5f4f0;font:13px/1.5 ui-monospace,Menlo,monospace;white-space:pre-wrap;z-index:10;display:none';
document.body.appendChild(box);
let v=null;
async function poll(){
  try{
    const s=await (await fetch('/__koma/status',{cache:'no-store'})).json();
    if(v!==null&&s.v!==v&&s.ok){location.reload();return;}
    v=s.v; box.textContent=s.log; box.style.display=s.ok?'none':'block';
  }catch(e){}
  setTimeout(poll,400);
}
poll();
})();</script>"#;

struct Status {
    version: u64,
    ok: bool,
    log: String,
}

pub fn run(args: &Args) -> ExitCode {
    let out_dir = args.out.clone().unwrap_or_else(|| PathBuf::from("out"));
    let stem = args.input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let status = Arc::new(Mutex::new(Status { version: 0, ok: false, log: String::new() }));

    let mut inputs = build(args, &status);

    let mut url = None;
    if serves(args) {
        let listener = (args.port..args.port.saturating_add(20)).find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok());
        let Some(listener) = listener else {
            eprintln!("error: no free port from {}", args.port);
            return ExitCode::from(1);
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(args.port);
        let u = format!("http://127.0.0.1:{port}/{stem}.html");
        eprintln!("\nserving {u}");
        url = Some(u);
        let status = status.clone();
        let (dir, stem) = (out_dir.clone(), stem.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let (status, dir, stem) = (status.clone(), dir.clone(), stem.clone());
                std::thread::spawn(move || {
                    let _ = serve(conn, &status, &dir, &stem);
                });
            }
        });
    }
    // Open what is being watched, once: the PDF after the first build that
    // writes one, and the page when serving.
    let pdf = args.formats.iter().any(|f| f == "pdf").then(|| out_dir.join(format!("{stem}.pdf")));
    let (mut pdf_open, mut url_open) = (pdf.is_none(), url.is_none());
    let mut show = |pdf_open: &mut bool, url_open: &mut bool| {
        if !*url_open {
            open(std::ffi::OsStr::new(url.as_deref().unwrap_or_default()));
            *url_open = true;
        }
        if let Some(p) = pdf.as_ref().filter(|p| !*pdf_open && p.exists()) {
            open(p.as_os_str());
            *pdf_open = true;
        }
    };
    show(&mut pdf_open, &mut url_open);
    eprintln!("watching {} (Ctrl-C to stop)", args.input.display());

    let mut seen = stamps(&inputs);
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let now = stamps(&inputs);
        if now == seen {
            continue;
        }
        // Editors often write in several steps; let them finish.
        std::thread::sleep(Duration::from_millis(100));
        eprintln!("\n── rebuilding ──");
        inputs = build(args, &status);
        seen = stamps(&inputs);
        show(&mut pdf_open, &mut url_open);
    }
}

/// Opens a file or URL with the system's default application.
fn open(what: &std::ffi::OsStr) {
    let mut cmd = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    if let Err(e) = cmd.arg(what).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        eprintln!("note: cannot open {}: {e}", what.to_string_lossy());
    }
}

fn serves(args: &Args) -> bool {
    args.formats.iter().any(|f| f == "html")
}

fn build(args: &Args, status: &Mutex<Status>) -> Vec<PathBuf> {
    let o = compile(args, serves(args));
    let mut s = status.lock().unwrap();
    s.version += 1;
    // Errors block the outputs, so the page on disk is still the last good one.
    s.ok = o.wrote;
    s.log = o.log;
    o.inputs
}

/// Modification times of the inputs; a directory counts its files.
fn stamps(paths: &[PathBuf]) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                let mut v: Vec<_> = rd.flatten().map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).ok())).collect();
                v.sort();
                out.extend(v);
            }
        } else {
            out.push((p.clone(), std::fs::metadata(p).and_then(|m| m.modified()).ok()));
        }
    }
    out
}

fn serve(mut conn: TcpStream, status: &Mutex<Status>, dir: &Path, stem: &str) -> std::io::Result<()> {
    let mut line = String::new();
    BufReader::new(conn.try_clone()?).read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or("/");
    let path = path.split(['?', '#']).next().unwrap_or("/");
    if path == "/__koma/status" {
        let body = {
            let s = status.lock().unwrap();
            serde_json::json!({ "v": s.version, "ok": s.ok, "log": s.log }).to_string()
        };
        return respond(&mut conn, "200 OK", "application/json", body.as_bytes());
    }
    if path == "/" {
        let loc = format!("/{stem}.html");
        return write!(conn, "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    let rel = percent_decode(path.trim_start_matches('/'));
    if rel.split('/').any(|c| c == ".." || c.is_empty()) {
        return respond(&mut conn, "404 Not Found", "text/plain", b"not found");
    }
    match std::fs::read(dir.join(&rel)) {
        Ok(bytes) => respond(&mut conn, "200 OK", mime(&rel), &bytes),
        Err(_) => respond(&mut conn, "404 Not Found", "text/plain", b"not found"),
    }
}

fn respond(conn: &mut TcpStream, code: &str, ty: &str, body: &[u8]) -> std::io::Result<()> {
    write!(conn, "HTTP/1.1 {code}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
    conn.write_all(body)
}

fn mime(p: &str) -> &'static str {
    match p.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
