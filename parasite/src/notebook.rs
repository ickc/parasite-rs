//! Notebooks (`.ipynb`), read by pandoc's reader as stored: nothing in
//! them is ever run. What pannb (`ickc/pannb`) did to them in the Python
//! generator, built in, and their images.

use std::collections::BTreeMap;

use base64::Engine as _;
use panir::Block;

use crate::{Document, Result};

/// The images of a notebook's outputs, by the names pandoc's reader gives
/// them: the SHA-1 of their bytes and their type's extension.
pub(crate) fn images(source: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut images = BTreeMap::new();
    let Ok(nb) = serde_json::from_slice::<serde_json::Value>(source) else {
        return images;
    };
    let outputs = nb["cells"].as_array().into_iter().flatten();
    let outputs = outputs.flat_map(|c| c["outputs"].as_array().into_iter().flatten());
    for data in outputs.filter_map(|o| o["data"].as_object()) {
        for (mime, value) in data {
            let text = match value {
                serde_json::Value::Array(lines) => lines.iter().filter_map(|l| l.as_str()).collect(),
                v => v.as_str().unwrap_or_default().to_string(),
            };
            let bytes = match mime.as_str() {
                "image/svg+xml" => Some(text.into_bytes()),
                "image/png" | "image/jpeg" | "image/gif" | "application/pdf" => {
                    let text: String = text.split_whitespace().collect();
                    base64::engine::general_purpose::STANDARD.decode(text).ok()
                }
                _ => None,
            };
            let ext = match mime.as_str() {
                "image/svg+xml" => "svg",
                "image/jpeg" => "jpg",
                "application/pdf" => "pdf",
                m => m.trim_start_matches("image/"),
            };
            if let Some(b) = bytes {
                images.insert(format!("{}.{ext}", sha1_smol::Sha1::from(&b).digest()), b);
            }
        }
    }
    images
}

/// pannb's `main`, or `keep_inputs` when `keep_inputs`, on the cells (the
/// top-level divs pandoc's reader makes): jupytext's front matter (a
/// first raw cell) becomes the document's metadata; a code cell's result
/// without an image that has a Markdown, HTML or LaTeX form is read from
/// that form, by `read(text, reader)`; the cells' Python code is dropped
/// unless `keep_inputs`; code cells lose their classes `cell` and `code`.
pub(crate) fn pannb(
    doc: &mut Document,
    keep_inputs: bool,
    read: impl Fn(&str, &str) -> Result<Document>,
) -> Result<()> {
    let has = |a: &panir::Attr, cs: &[&str]| cs.iter().all(|c| a.classes.iter().any(|x| x == c));
    if let Some(Block::Div(d)) = doc.blocks.first()
        && let [Block::RawBlock(r)] = d.content.as_slice()
        && r.format == "ipynb"
    {
        let front = read(&r.text, "markdown")?;
        if !front.meta.is_empty() {
            doc.meta = front.meta;
            doc.blocks.remove(0);
        }
    }
    for block in &mut doc.blocks {
        let Block::Div(cell) = block else { continue };
        if !has(&cell.attr, &["cell", "code"]) {
            continue;
        }
        let mut content = Vec::new();
        for b in std::mem::take(&mut cell.content) {
            match b {
                Block::Div(o) if has(&o.attr, &["output", "execute_result"]) => match result(&o.content) {
                    Some((text, from)) => content.extend(read(text, from)?.blocks),
                    None => content.push(Block::Div(o)),
                },
                Block::CodeBlock(c) if !keep_inputs && c.attr.classes == ["python"] => {}
                b => content.push(b),
            }
        }
        cell.content = content;
        cell.attr.classes.retain(|c| c != "cell" && c != "code");
    }
    Ok(())
}

/// A result's text and the reader to read it with: its Markdown, HTML or
/// LaTeX form (in that order), unless it holds an image (a paragraph).
fn result(blocks: &[Block]) -> Option<(&str, &'static str)> {
    if blocks.iter().any(|b| matches!(b, Block::Para(_))) {
        return None;
    }
    let form = |f: &str| {
        blocks.iter().find_map(|b| match b {
            Block::RawBlock(r) if r.format == f => Some(r.text.as_str()),
            _ => None,
        })
    };
    [
        ("markdown", "markdown"),
        ("html", "html+raw_tex"),
        ("latex", "latex+raw_tex"),
    ]
    .into_iter()
    .find_map(|(f, reader)| form(f).map(|t| (t, reader)))
}
