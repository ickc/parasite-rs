//! Quarto's spellings the sites use, each the smallest transform: a
//! ```` ```{mermaid} ```` fence (as pandoc's ```` ```mermaid ````), a
//! mermaid block drawn in the browser (`<pre class="mermaid">`), an
//! image's `fig-alt`, a tabset's headings, `{{< include FILE >}}`
//! (panclude's `include`), and `shift-heading-level-by`.

use std::borrow::Cow;
use std::path::Path;

use panir::{Attr, Block, Div, Inline, MetaValue, RawBlock, VisitMut};

use crate::Document;

/// The attribute that keeps, through the read, the file an element
/// includes as written (its `include` goes when the include step fills
/// it).
pub(crate) const INCLUDED: &str = "para-included";

/// Markdown `text` with Quarto's ```` ```{mermaid} ```` fences written as
/// pandoc reads a mermaid block (pandoc reads Quarto's as inline code,
/// its lines joined).
pub(crate) fn fences(text: &[u8]) -> Cow<'_, [u8]> {
    let s = match std::str::from_utf8(text) {
        Ok(s) if s.contains("{mermaid}") => s,
        _ => return Cow::Borrowed(text),
    };
    let line = |l: &str| {
        let fence = l.trim_start().trim_start_matches(['`', '~']);
        let marks = l.trim_start().len() - fence.len();
        match marks >= 3 && fence.trim() == "{mermaid}" {
            true => l.replacen("{mermaid}", "mermaid", 1),
            false => l.to_string(),
        }
    };
    Cow::Owned(
        s.split('\n')
            .map(line)
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes(),
    )
}

/// At the render (the `para` theme): each code block of class `mermaid`
/// as mermaid's script finds it, its text in a `<pre class="mermaid">`
/// alone (pandoc's writer would put it in a `<code>`, which mermaid would
/// read as part of the diagram); an image's `fig-alt` its alternative text
/// (pandoc's writer takes the image's own); the headings of a tabset (a
/// div of class `panel-tabset`, whose headings the theme's script makes
/// tabs) in no table of contents and unnumbered, as Quarto's.
pub(crate) fn render(doc: &mut Document) {
    struct M;
    impl VisitMut for M {
        fn visit_block(&mut self, x: &mut Block) {
            if let Block::Div(d) = x
                && d.attr.classes.iter().any(|c| c == "panel-tabset")
            {
                for b in &mut d.content {
                    if let Block::Header(h) = b {
                        h.attr.classes.extend(["unlisted".into(), "unnumbered".into()]);
                    }
                }
            }
            if let Block::CodeBlock(c) = x
                && c.attr.classes.iter().any(|c| c == "mermaid")
            {
                let text = c
                    .text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                let html = format!("<pre class=\"mermaid\">{text}</pre>");
                *x = Block::RawBlock(Box::new(RawBlock {
                    format: "html".into(),
                    text: html.into(),
                }));
            }
            panir::walk_block(self, x);
        }
        fn visit_inline(&mut self, x: &mut Inline) {
            if let Inline::Image(i) = x
                && let Some(alt) = i.attr.get("fig-alt").map(String::from)
            {
                i.attr.attributes.retain(|a| a.0 != "fig-alt");
                i.content = vec![Inline::Str(alt.into())];
            }
            panir::walk_inline(self, x);
        }
    }
    M.visit_pandoc(doc);
}

/// pandoc's `--shift-heading-level-by`, by `by`: a heading shifted to
/// level 0 that is the document's first block (looking into a div first:
/// an include) is its title, and any other a paragraph.
pub(crate) fn shift(doc: &mut Document, by: i64) {
    fn first(blocks: &mut Vec<Block>, level: i64) -> Option<Vec<panir::Inline>> {
        match blocks.first_mut()? {
            Block::Div(d) => first(&mut d.content, level),
            Block::Header(h) if h.level == level => match blocks.remove(0) {
                Block::Header(h) => Some(h.content),
                _ => None,
            },
            _ => None,
        }
    }
    if let Some(title) = first(&mut doc.blocks, -by) {
        doc.meta
            .insert("title".into(), panir::MetaValue::MetaInlines(title));
    }
    struct S(i64);
    impl VisitMut for S {
        fn visit_block(&mut self, x: &mut Block) {
            if let Block::Header(h) = x {
                match h.level + self.0 {
                    level if level > 0 => h.level = level,
                    _ => *x = Block::Para(std::mem::take(&mut h.content)),
                }
            }
            panir::walk_block(self, x);
        }
    }
    S(by).visit_pandoc(doc);
}

/// Before the include step: a paragraph that is Quarto's `{{< include
/// FILE >}}` made a div including FILE (panclude's, which reads it as a
/// document by its extension), a code block that is one a code block
/// including FILE's text (site-10's source pages); and each `include` of a div or a code block
/// made absolute, from `dir`, the source's directory (the step reads a
/// relative path from the working directory: the input is given), as
/// written kept in [`INCLUDED`].
pub(crate) fn includes(doc: &mut Document, dir: &Path) {
    struct I<'a>(&'a Path);
    impl VisitMut for I<'_> {
        fn visit_block(&mut self, x: &mut Block) {
            if let Block::Para(p) | Block::Plain(p) = x
                && let [
                    Inline::Str(open),
                    Inline::Space,
                    Inline::Str(word),
                    Inline::Space,
                    path @ ..,
                    Inline::Space,
                    Inline::Str(close),
                ] = p.as_slice()
                && (&**open, &**word, &**close) == ("{{<", "include", ">}}")
            {
                let attr = Attr {
                    attributes: vec![("include".into(), panir::stringify(path).into())],
                    ..Attr::default()
                };
                *x = Block::Div(Box::new(Div {
                    attr,
                    content: vec![],
                }));
            }
            if let Block::CodeBlock(c) = x
                && let Some(file) = shortcode(&c.text)
            {
                c.attr.attributes.push(("include".into(), file.into()));
                c.text = "".into();
            }
            // a raw block that is one: the file's text, raw (panclude's `raw`)
            if let Block::RawBlock(r) = x
                && let Some(file) = shortcode(&r.text)
            {
                *x = raw_include(file, &r.format);
            }
            let attr = match x {
                Block::Div(d) => &mut d.attr,
                Block::CodeBlock(c) => &mut c.attr,
                _ => return panir::walk_block(self, x),
            };
            if let Some(file) = attr.get("include").map(String::from) {
                let path = self.0.join(&file).to_string_lossy().to_string();
                attr.attributes.retain(|a| a.0 != "include");
                attr.attributes.push(("include".into(), path.into()));
                attr.attributes.push((INCLUDED.into(), file.into()));
            }
            panir::walk_block(self, x);
        }
    }
    // Quarto's `include-after-body` files: their text, raw, at the end
    let after = match doc.meta.remove("include-after-body") {
        Some(MetaValue::MetaList(l)) => l,
        Some(v) => vec![v],
        None => vec![],
    };
    for file in after.iter().filter(|f| !matches!(f, MetaValue::MetaMap(_))) {
        doc.blocks.push(raw_include(&panir::stringify(file), "html"));
    }
    I(dir).visit_pandoc(doc);
}

/// `{{< include FILE >}}`'s FILE, if `text` is that alone.
fn shortcode(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix("{{< include ")?;
    Some(rest.strip_suffix(">}}")?.trim())
}

/// A code block including `file`'s text as raw `format` (panclude's).
fn raw_include(file: &str, format: &str) -> Block {
    Block::CodeBlock(Box::new(panir::CodeBlock {
        attr: Attr {
            attributes: vec![("include".into(), file.into()), ("raw".into(), format.into())],
            ..Attr::default()
        },
        text: "".into(),
    }))
}

/// After the read: the files `doc`'s elements included, from `dir`;
/// [`INCLUDED`] taken off them, and an `include` that failed as written
/// again.
pub(crate) fn included(doc: &mut Document, dir: &Path) -> Vec<String> {
    struct I<'a>(&'a Path, Vec<String>);
    impl VisitMut for I<'_> {
        fn visit_block(&mut self, x: &mut Block) {
            let attr = match x {
                Block::Div(d) => &mut d.attr,
                Block::CodeBlock(c) => &mut c.attr,
                _ => return panir::walk_block(self, x),
            };
            if let Some(file) = attr.get(INCLUDED).map(String::from) {
                self.1.push(self.0.join(&file).to_string_lossy().into());
                attr.attributes.retain(|a| a.0 != INCLUDED);
                for a in attr.attributes.iter_mut().filter(|a| a.0 == "include") {
                    a.1 = file.as_str().into();
                }
            }
            panir::walk_block(self, x);
        }
    }
    let mut i = I(dir, Vec::new());
    i.visit_pandoc(doc);
    i.1.sort();
    i.1.dedup();
    i.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings() {
        let text = "a\n```{mermaid}\ngraph\n```\n`{mermaid}`\n";
        assert_eq!(
            &*fences(text.as_bytes()),
            b"a\n```mermaid\ngraph\n```\n`{mermaid}`\n"
        );
        assert!(matches!(fences(b"x"), Cow::Borrowed(_)));
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[
            {"t":"Para","c":[{"t":"Str","c":"{{<"},{"t":"Space"},{"t":"Str","c":"include"},{"t":"Space"},{"t":"Str","c":"../C.md"},{"t":"Space"},{"t":"Str","c":">}}"}]},
            {"t":"CodeBlock","c":[["",["mermaid"],[]],"a-->b"]}]}"#,
        )
        .unwrap();
        includes(&mut doc, Path::new("/s/d"));
        render(&mut doc);
        let mut shifted: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[{"t":"Div","c":[["",[],[]],[
            {"t":"Header","c":[1,["",[],[]],[{"t":"Str","c":"T"}]]},{"t":"Header","c":[2,["a",[],[]],[{"t":"Str","c":"A"}]]},
            {"t":"Header","c":[1,["",[],[]],[{"t":"Str","c":"P"}]]}]]}]}"#,
        )
        .unwrap();
        shift(&mut shifted, -1);
        assert_eq!(
            shifted.meta.get("title").map(panir::stringify).as_deref(),
            Some("T")
        );
        let Block::Div(d) = &shifted.blocks[0] else {
            panic!()
        };
        assert!(matches!(&d.content[..], [Block::Header(h), Block::Para(_)] if h.level == 1));
        let Block::Div(d) = &doc.blocks[0] else { panic!() };
        assert_eq!(d.attr.get("include"), Some("/s/d/../C.md"));
        let Block::RawBlock(r) = &doc.blocks[1] else {
            panic!()
        };
        assert_eq!(&*r.text, "<pre class=\"mermaid\">a--&gt;b</pre>");
        assert_eq!(included(&mut doc, Path::new("/s/d")), ["/s/d/../C.md"]);
        // (not filled here: as written again)
        let Block::Div(d) = &doc.blocks[0] else { panic!() };
        assert_eq!(d.attr.attributes, [("include".into(), "../C.md".into())]);
        // a raw block that is one, and `include-after-body`: raw includes
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{"include-after-body":{"t":"MetaInlines","c":[{"t":"Str","c":"s.html"}]}},"blocks":[
            {"t":"RawBlock","c":["html","{{< include ../b.html >}}\n"]}]}"#,
        )
        .unwrap();
        includes(&mut doc, Path::new("/s/d"));
        let raw = |b: &Block| match b {
            Block::CodeBlock(c) => (
                c.attr.get("include").map(String::from),
                c.attr.get("raw").map(String::from),
            ),
            _ => (None, None),
        };
        let html = Some("html".to_string());
        assert_eq!(raw(&doc.blocks[0]), (Some("/s/d/../b.html".into()), html.clone()));
        assert_eq!(raw(&doc.blocks[1]), (Some("/s/d/s.html".into()), html));
        assert!(!doc.meta.contains_key("include-after-body"));
    }
}
