//! The engine in a page (DESIGN, "Engine", "libpandoc.wasm in a web
//! view"), through its broker, with a made-up page that answers each call
//! with libpandoc in this process: the same page as libpandoc's engine
//! makes, trusted and untrusted, with a wasm filter, a Lua filter, the
//! include step, citeproc and the theme's own step. (The real page, in a
//! browser, is the editor's to test.)
#![cfg(all(feature = "webview", feature = "libpandoc"))]

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use libpandoc::wasm::WasmFilter;
use parasite::webview::{Broker, FileAnswer, FileOp, WebView, frame, unframe};
use parasite::{Options, Site, Trust};
use serde_json::{Value, json};

/// Upper-cases every `q` in the document's JSON (the build tests' filter).
const WASM_FILTER: &str = r#"(module
  (import "wasi_snapshot_preview1" "fd_read" (func $read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func (export "_start") (local $n i32) (local $i i32)
    (loop $more
      (i32.store (i32.const 0) (i32.const 64))
      (i32.store (i32.const 4) (i32.const 65000))
      (drop (call $read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 8)))
      (local.set $n (i32.load (i32.const 8)))
      (if (i32.gt_u (local.get $n) (i32.const 0)) (then
        (local.set $i (i32.const 0))
        (block $done (loop $each
          (br_if $done (i32.ge_u (local.get $i) (local.get $n)))
          (if (i32.eq (i32.load8_u (i32.add (i32.const 64) (local.get $i))) (i32.const 113))
            (then (i32.store8 (i32.add (i32.const 64) (local.get $i)) (i32.const 81))))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br $each)))
        (i32.store (i32.const 4) (local.get $n))
        (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))
        (br $more))))))"#;

const CONFIG: &str = r#"
[site]
title = "Made up"
theme = "para"

[read]
filters = [{ wasm = "f/q.wasm" }, { lua = "f/l.lua" }]
include-roots = []
bibliography = "refs.json"
"#;

const NOTE: &str = "---\ntitle: A note\n---\n\nquite [@doe] and *queer*.\n\n```{include=part.md}\n```\n\n# Heading\n\n$x^2$\n";

/// The made-up page: each call taken from the broker run by libpandoc
/// here, its files read here (as the page asks the broker for them), its
/// `host` steps asked of the broker.
fn page(broker: Arc<Broker>) {
    while let Some(m) = broker.next(Duration::from_secs(30)) {
        let (head, input) = unframe(&m).unwrap();
        let id = head["id"].as_u64().unwrap();
        if let Some(q) = head.get("query") {
            let out = libpandoc::query(q["query"].as_str().unwrap(), Value::Null).unwrap();
            broker.answer(id, frame(&json!({"ok": true}), out.to_string().as_bytes()));
            continue;
        }
        let mut options = head["options"].clone();
        let mut filters = vec![];
        for f in options["filters"].as_array().cloned().unwrap_or_default() {
            filters.push(match f["type"].as_str() {
                Some("wasm") => {
                    let bytes = broker.blob(f["blob"].as_str().unwrap()).unwrap();
                    libpandoc::Filter::Wasm(
                        WasmFilter::from_bytes("q.wasm", &bytes)
                            .unwrap()
                            .no_files()
                            .no_env(),
                    )
                }
                Some("host") => {
                    let (b, i) = (broker.clone(), f["index"].as_u64().unwrap() as usize);
                    libpandoc::Filter::raw(move |json, _| Ok(b.host(id, i, json.to_vec())?))
                }
                _ => libpandoc::Filter::Pandoc(f),
            });
        }
        if let Some(map) = options.as_object_mut() {
            map.remove("filters");
        }
        if let Value::Array(roots) = &head["roots"] {
            // what the page reads is the broker's to give: the Lua filter,
            // the template, the bibliography of an untrusted site within
            for p in ["f/l.lua", "refs.json"] {
                let path = std::path::Path::new(roots[0].as_str().unwrap()).join(p);
                let found = broker.file(id, FileOp::Open, path.to_str().unwrap());
                assert!(matches!(found, FileAnswer::File(_)), "{path:?}: {found:?}");
            }
            assert_eq!(broker.file(id, FileOp::Open, "/etc/passwd"), FileAnswer::Refused);
            options["sandbox"] = json!({ "read": roots });
        }
        let answer = match libpandoc::convert_with(&options, Some(input), filters) {
            Ok(out) => frame(&json!({"ok": true}), &out.bytes),
            Err(e) => frame(
                &json!({"error": {"kind": "PandocError", "message": e.to_string()}}),
                b"",
            ),
        };
        broker.answer(id, answer);
    }
}

#[test]
fn the_same_page_as_libpandoc() {
    let tmp = tempfile::tempdir().unwrap();
    let site = tmp.path().join("site");
    fs::create_dir_all(site.join("f")).unwrap();
    fs::write(site.join("parasite.toml"), CONFIG).unwrap();
    fs::write(site.join("note.md"), NOTE).unwrap();
    fs::write(site.join("part.md"), "An included *part*.\n").unwrap();
    fs::write(site.join("f/q.wasm"), wat::parse_str(WASM_FILTER).unwrap()).unwrap();
    fs::write(
        site.join("f/l.lua"),
        "function Emph(e) return pandoc.Strong(e.content) end\n",
    )
    .unwrap();
    fs::write(
        site.join("refs.json"),
        r#"[{"id": "doe", "type": "book", "title": "A Book", "author": [{"family": "Doe"}], "issued": {"date-parts": [[2001]]}}]"#,
    )
    .unwrap();
    let broker = Broker::new(Duration::from_secs(20), Duration::from_secs(20));
    let b = broker.clone();
    std::thread::spawn(move || page(b));
    for trust in [Trust::Trusted, Trust::Untrusted] {
        let open = |engine: Option<parasite::MakeEngine>| {
            let options = Options {
                cache: Some(tmp.path().join(format!("cache-{trust:?}-{}", engine.is_some()))),
                output: Some(tmp.path().join("out")),
                engine,
                ..Options::default()
            };
            Site::open(&site, trust, options).unwrap()
        };
        let native = open(None).preview(&site.join("note.md"), NOTE).unwrap();
        let paged = open(Some(WebView::maker(broker.clone())))
            .preview(&site.join("note.md"), NOTE)
            .unwrap();
        let html = String::from_utf8_lossy(&paged);
        assert!(html.contains("Quite"), "the wasm filter ran: {html}");
        assert!(html.contains("An included"), "the include step ran: {html}");
        assert!(html.contains("A Book"), "citeproc ran: {html}");
        let lua = html.contains("<strong>Queer</strong>") || html.contains("<strong>queer</strong>");
        assert_eq!(
            lua,
            trust == Trust::Trusted,
            "the Lua filter ran when trusted only: {html}"
        );
        assert_eq!(String::from_utf8_lossy(&native), html, "{trust:?}");
    }
}
