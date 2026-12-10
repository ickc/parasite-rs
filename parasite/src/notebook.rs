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
/// first raw cell) is the document's metadata, over the reader's; a code cell's result
/// without an image that has a Markdown, HTML or LaTeX form is read from
/// that form, by `read(text, reader)`; the cells' Python code is dropped
/// unless `keep_inputs`; code cells lose their classes `cell` and `code`.
pub(crate) fn pannb(
    doc: &mut Document,
    ipynb: &crate::config::Ipynb,
    read: impl Fn(&str, &str) -> Result<Document>,
) -> Result<()> {
    let has = |a: &panir::Attr, cs: &[&str]| cs.iter().all(|c| a.classes.iter().any(|x| x == c));
    if let Some(Block::Div(d)) = doc.blocks.first()
        && let [Block::RawBlock(r)] = d.content.as_slice()
        && r.format == "ipynb"
    {
        let front = read(&r.text, "markdown")?;
        if !front.meta.is_empty() {
            // over the reader's (the notebook's own, and the site's
            // metadata file's)
            doc.meta.extend(front.meta);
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
                Block::Div(o)
                    if has(&o.attr, &["output", "execute_result"])
                        || (ipynb.display && has(&o.attr, &["output", "display_data"])) =>
                {
                    match result(&o.content) {
                        Some((text, from)) => content.extend(read(text, from)?.blocks),
                        None => content.push(Block::Div(o)),
                    }
                }
                Block::CodeBlock(c) if !ipynb.keep_inputs && c.attr.classes == ["python"] => {}
                b => content.push(b),
            }
        }
        cell.content = content;
        cell.attr.classes.retain(|c| c != "cell" && c != "code");
    }
    Ok(())
}

/// pandoc's `--ipynb-output=best` as pandoc chooses for HTML, on a
/// notebook read with `all`: each output keeps its first form of the best
/// rank (its HTML, then an image, then any other but raw: the plain text;
/// LaTeX and Markdown last), its escapes left out. pandoc chooses by the
/// output format, and a read to JSON would be told `json`, for which the
/// plain text wins over the HTML; the read is one for every profile, and
/// the HTML ones are the site's.
pub(crate) fn best(doc: &mut Document) {
    struct B;
    impl panir::VisitMut for B {
        fn visit_block(&mut self, x: &mut Block) {
            let Block::Div(d) = x else {
                return panir::walk_block(self, x);
            };
            if d.attr.classes.first().is_none_or(|c| c != "output") {
                return panir::walk_block(self, x);
            }
            let rank = |b: &Block| match b {
                Block::RawBlock(r) if r.format == "html" => 1,
                Block::Para(i) if matches!(i.as_slice(), [panir::Inline::Image(_)]) => 2,
                Block::RawBlock(_) => 4,
                _ => 3,
            };
            let best = (0..d.content.len()).min_by_key(|&i| (rank(&d.content[i]), i));
            if let Some(i) = best {
                let mut kept = d.content.swap_remove(i);
                if let Block::CodeBlock(c) = &mut kept {
                    let text = crate::quarto::controls(c.text.as_bytes().into());
                    c.text = String::from_utf8_lossy(&text).into_owned().into();
                }
                d.content = vec![kept];
            }
        }
    }
    panir::VisitMut::visit_pandoc(&mut B, doc);
}

/// An output's text holding ANSI escapes (a program's colours, as a
/// terminal shows them; pandoc's reader keeps them with `output = "all"`,
/// else drops them): its colours and bold as spans of classes `ansi-red`…
/// and `ansi-bold` (the theme's, each pair tested for contrast), every
/// other escape left out.
pub(crate) fn ansi(doc: &mut Document) {
    struct A;
    impl panir::VisitMut for A {
        fn visit_block(&mut self, x: &mut Block) {
            if let Block::CodeBlock(c) = x
                && c.text.contains('\x1b')
            {
                let html = format!("<pre class=\"ansi\"><code>{}</code></pre>", ansi_html(&c.text));
                *x = Block::RawBlock(Box::new(panir::RawBlock {
                    format: "html".into(),
                    text: html.into(),
                }));
            }
            panir::walk_block(self, x);
        }
    }
    panir::VisitMut::visit_pandoc(&mut A, doc);
}

const COLOURS: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

/// `text` as HTML, its escapes made spans or left out.
fn ansi_html(text: &str) -> String {
    let (mut out, mut colour, mut bold) = (String::new(), None, false);
    for (i, part) in text.split('\x1b').enumerate() {
        let mut rest = part;
        // a CSI sequence, `[` parameters and a final byte: SGR (`m`) read
        if i > 0
            && let Some(csi) = part.strip_prefix('[')
        {
            let end = csi.find(|c: char| c.is_ascii_alphabetic() || c == '@' || c == '~');
            let end = end.unwrap_or(csi.len());
            if csi[end..].starts_with('m') {
                for p in csi[..end].split(';') {
                    match p.parse::<u8>().unwrap_or(0) {
                        0 => (colour, bold) = (None, false),
                        1 => bold = true,
                        22 => bold = false,
                        n @ (30..=37 | 90..=97) => colour = Some(COLOURS[usize::from(n % 10)]),
                        39 => colour = None,
                        // 256 colours and RGB: their numbers are not codes
                        38 | 48 => break,
                        _ => {}
                    }
                }
            }
            rest = &csi[(end + 1).min(csi.len())..];
        }
        let text = rest
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let classes: Vec<String> = (colour.map(|c| format!("ansi-{c}")).into_iter())
            .chain(bold.then(|| "ansi-bold".to_string()))
            .collect();
        match classes.is_empty() || text.is_empty() {
            true => out += &text,
            false => out += &format!("<span class=\"{}\">{text}</span>", classes.join(" ")),
        }
    }
    out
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

#[cfg(test)]
mod tests {
    #[test]
    fn ansi() {
        let text = "a \x1b[97mB\x1b[0m[x] \x1b[1;31mC\x1b[38;5;1md\x1b[0m <e>\x1b[2K";
        let html = super::ansi_html(text);
        assert_eq!(
            html,
            "a <span class=\"ansi-white\">B</span>[x] <span class=\"ansi-red ansi-bold\">C</span><span class=\"ansi-red ansi-bold\">d</span> &lt;e&gt;"
        );
    }
}
