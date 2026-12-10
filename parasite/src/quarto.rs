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

/// The class of the div a paragraph `{{< include FILE >}}` is made, until
/// [`unwrap`] takes it away.
const SHORTCODE: &str = "para-shortcode";

/// `text` without the control characters XML forbids (all below U+0020
/// but tab, line feed and carriage return), which pandoc would write into
/// the page as they are, and a terminal's escape sequences (`ESC [ … m`)
/// whole: pasted into a code block (a chat log's colours),
/// shown without them, as the Python build showed them.
pub(crate) fn controls(text: Cow<'_, [u8]>) -> Cow<'_, [u8]> {
    let bad = |b: u8| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r');
    if !text.iter().any(|b| bad(*b)) {
        return text;
    }
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.iter().copied().peekable();
    while let Some(b) = bytes.next() {
        match b {
            // a control sequence: its parameters, to its final byte
            0x1b if bytes.next_if_eq(&b'[').is_some() => {
                while bytes.next().is_some_and(|c| !(0x40..=0x7e).contains(&c)) {}
            }
            b if bad(b) => {}
            b => out.push(b),
        }
    }
    Cow::Owned(out)
}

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
    equations(doc);
}

/// Quarto's cross-references to equations: a display equation followed by
/// `{#eq-x}` is numbered in order (`\tag{n}`, in a span of that id), and
/// `@eq-x` is a link to it, "Equation n" (`[-@eq-x]`: "n").
/// Other kinds of reference are not built (DESIGN, "Later").
fn equations(doc: &mut Document) {
    struct Label(Vec<String>);
    impl VisitMut for Label {
        fn visit_block(&mut self, x: &mut Block) {
            if let Block::Para(inlines) | Block::Plain(inlines) = x {
                let mut i = 0;
                while i < inlines.len() {
                    let id = match (inlines.get(i), inlines.get(i + 1), inlines.get(i + 2)) {
                        (Some(Inline::Math(m)), Some(Inline::Space), Some(Inline::Str(s)))
                            if matches!(m.math_type, panir::MathType::DisplayMath) =>
                        {
                            s.strip_prefix("{#eq-").and_then(|s| s.strip_suffix('}'))
                        }
                        _ => None,
                    };
                    if let Some(id) = id.map(|id| format!("eq-{id}")) {
                        self.0.push(id.clone());
                        let Inline::Math(mut m) = inlines.remove(i) else {
                            unreachable!()
                        };
                        inlines.drain(i..i + 2);
                        m.text = format!("{} \\tag{{{}}}", m.text, self.0.len()).into();
                        let span = panir::Span {
                            attr: Attr {
                                identifier: id.into(),
                                ..Attr::default()
                            },
                            content: vec![Inline::Math(m)],
                        };
                        inlines.insert(i, Inline::Span(Box::new(span)));
                    }
                    i += 1;
                }
            }
            panir::walk_block(self, x);
        }
    }
    struct Refer<'a>(&'a [String]);
    impl VisitMut for Refer<'_> {
        fn visit_inline(&mut self, x: &mut Inline) {
            if let Inline::Cite(c) = x
                && let [one] = &c.citations[..]
                && let Some(n) = self.0.iter().position(|id| *id == one.id.as_str())
            {
                // `[-@eq-x]`: the number alone
                let text = match one.mode {
                    panir::CitationMode::SuppressAuthor => format!("{}", n + 1),
                    _ => format!("Equation\u{a0}{}", n + 1),
                };
                let link = panir::Link {
                    attr: Attr::default(),
                    content: vec![Inline::Str(text.into())],
                    target: panir::Target {
                        url: format!("#{}", one.id).into(),
                        title: "".into(),
                    },
                };
                *x = Inline::Link(Box::new(link));
                return;
            }
            panir::walk_inline(self, x);
        }
    }
    let mut labels = Label(vec![]);
    labels.visit_pandoc(doc);
    if !labels.0.is_empty() {
        Refer(&labels.0).visit_pandoc(doc);
    }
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
/// including FILE's text (a page showing a source file); and each `include` of a div or a code block
/// made absolute, from `dir`, the source's directory, or from `root`, the
/// site's, if it starts with `/` (Quarto's; the step reads a relative path
/// from the working directory: the input is given), as written kept in
/// [`INCLUDED`], on the element and in the metadata's list of that name:
/// the step makes a raw include a raw block, which keeps no attribute, so
/// [`included`] finds those in the list alone.
pub(crate) fn includes(doc: &mut Document, dir: &Path, root: &Path) {
    struct I<'a>(&'a Path, &'a Path, Vec<MetaValue>);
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
                    classes: vec![SHORTCODE.into()],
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
            // and the step's image form: an image alone in its paragraph
            let image =
                matches!(x, Block::Para(p) | Block::Plain(p) if matches!(p.as_slice(), [Inline::Image(_)]));
            let attr = match x {
                Block::Div(d) => &mut d.attr,
                Block::CodeBlock(c) => &mut c.attr,
                Block::Para(p) | Block::Plain(p) if image => match p.first_mut() {
                    Some(Inline::Image(i)) => &mut i.attr,
                    _ => return,
                },
                _ => return panir::walk_block(self, x),
            };
            if let Some(file) = attr.get("include").map(String::from) {
                let path = from(self.0, self.1, &file).to_string_lossy().to_string();
                attr.attributes.retain(|a| a.0 != "include");
                attr.attributes.push(("include".into(), path.into()));
                attr.attributes.push((INCLUDED.into(), file.as_str().into()));
                self.2.push(MetaValue::MetaString(file.into()));
            }
            panir::walk_block(self, x);
        }
    }
    // the files of `include-in-header`, `-before-body` and `-after-body`,
    // the page's and each profile's (`format: {NAME: {...}}`): each a raw
    // include in a div of its key's class, which the render puts in place
    // ([`crate::profile::includes`]), a profile's inside a div shown in
    // that profile alone; the texts are left to the render
    let (mut first, mut last) = (Vec::new(), Vec::new());
    for key in crate::profile::INCLUDES {
        let files = files(&mut doc.meta, key);
        let to = if key == "include-after-body" {
            &mut last
        } else {
            &mut first
        };
        to.extend(files.iter().map(|f| include_div(key, f)));
    }
    if let Some(MetaValue::MetaMap(m)) = doc.meta.get_mut("format") {
        for (name, p) in m.iter_mut() {
            let MetaValue::MetaMap(p) = p else { continue };
            for key in crate::profile::INCLUDES {
                let files = files(p, key);
                if files.is_empty() {
                    continue;
                }
                let attr = Attr {
                    classes: vec!["content-visible".into()],
                    attributes: vec![("when-format".into(), name.as_str().into())],
                    ..Attr::default()
                };
                let content = files.iter().map(|f| include_div(key, f)).collect();
                let div = Block::Div(Box::new(Div { attr, content }));
                match key == "include-after-body" {
                    true => last.push(div),
                    false => first.push(div),
                }
            }
        }
    }
    doc.blocks.splice(0..0, first);
    doc.blocks.extend(last);
    let mut i = I(dir, root, Vec::new());
    i.visit_pandoc(doc);
    if !i.2.is_empty() {
        doc.meta.insert(INCLUDED.into(), MetaValue::MetaList(i.2));
    }
}

/// An included `file`, from `dir`, or from `root` if it starts with `/`.
fn from(dir: &Path, root: &Path, file: &str) -> std::path::PathBuf {
    match file.strip_prefix('/') {
        Some(f) => root.join(f),
        None => dir.join(file),
    }
}

/// After the include step, before the read's filters: the div a paragraph
/// `{{< include FILE >}}` was made replaced by the blocks it included, as
/// Quarto's textual include leaves them (a filter sees them among the
/// page's own: a site's filter may drop a first heading); FILE is in the
/// metadata's [`INCLUDED`], as [`includes`] keeps every one. One that
/// included nothing is left, to be written as it was. Its images' and
/// links' paths are as FILE wrote them, as a textual include leaves them
/// (the step made them absolute, from FILE's directory; a site's filter
/// may look for an image from there). FILE is from `dir`, or `root` (as
/// [`includes`]).
pub(crate) fn unwrap(doc: &mut Document, dir: &Path, root: &Path) {
    struct U<'a>(&'a Path, &'a Path);
    struct AsWritten<'a>(&'a Path);
    impl VisitMut for AsWritten<'_> {
        fn visit_inline(&mut self, x: &mut Inline) {
            let target = match x {
                Inline::Image(i) => &mut i.target,
                Inline::Link(l) => &mut l.target,
                _ => return panir::walk_inline(self, x),
            };
            if let Ok(rest) = Path::new(&*target.url).strip_prefix(self.0)
                && target.url.starts_with('/')
            {
                target.url = rest.to_string_lossy().into_owned().into();
            }
            panir::walk_inline(self, x);
        }
    }
    impl VisitMut for U<'_> {
        fn visit_blocks(&mut self, xs: &mut Vec<Block>) {
            panir::walk_blocks(self, xs);
            let filled = |d: &Div| d.attr.classes.iter().any(|c| &**c == SHORTCODE) && !d.content.is_empty();
            if !xs.iter().any(|b| matches!(b, Block::Div(d) if filled(d))) {
                return;
            }
            for b in std::mem::take(xs) {
                match b {
                    Block::Div(mut d) if filled(&d) => {
                        let file = d.attr.get(INCLUDED).unwrap_or_default().to_string();
                        if let Some(base) = from(self.0, self.1, &file).parent() {
                            AsWritten(base).visit_blocks(&mut d.content);
                        }
                        xs.extend(d.content);
                    }
                    b => xs.push(b),
                }
            }
        }
    }
    U(dir, root).visit_pandoc(doc);
}

/// `{{< include FILE >}}`'s FILE, if `text` is that alone.
fn shortcode(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix("{{< include ")?;
    Some(rest.strip_suffix(">}}")?.trim())
}

/// The files `meta`'s `key` names (an entry that is not a map), taken
/// out; its texts (`text:`, maps) left.
fn files(meta: &mut panir::Meta, key: &str) -> Vec<String> {
    let entries = match meta.remove(key) {
        Some(MetaValue::MetaList(l)) => l,
        Some(v) => vec![v],
        None => return vec![],
    };
    let (texts, files): (Vec<_>, Vec<_>) =
        (entries.into_iter()).partition(|e| matches!(e, MetaValue::MetaMap(_)));
    if !texts.is_empty() {
        meta.insert(key.into(), MetaValue::MetaList(texts));
    }
    files.iter().map(panir::stringify).collect()
}

/// A div of `key`'s class including `file`'s text, raw in the format its
/// extension names (`.tex` LaTeX, `.typ` Typst, else HTML), so a writer
/// of another format leaves it out.
fn include_div(key: &str, file: &str) -> Block {
    let ext = file.rsplit_once('.').map(|e| e.1.to_ascii_lowercase());
    let format = match ext.as_deref() {
        Some("tex" | "latex") => "latex",
        Some("typ") => "typst",
        _ => "html",
    };
    let attr = Attr {
        classes: vec![format!("para-{key}").into()],
        ..Attr::default()
    };
    Block::Div(Box::new(Div {
        attr,
        content: vec![raw_include(file, format)],
    }))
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

/// After the read: the files [`includes`] kept in the metadata's
/// [`INCLUDED`], from `dir` (or `root`), the list taken out; the mark
/// taken off the elements that still carry it, and an `include` that
/// failed as written again. An image's or link's path inside the site that the step made
/// absolute (an included file's own, from its directory) is made
/// relative to `dir` again: no path of the builder's disk is written.
pub(crate) fn included(doc: &mut Document, dir: &Path, root: &Path) -> Vec<String> {
    struct I<'a>(&'a Path, &'a Path);
    impl VisitMut for I<'_> {
        fn visit_inline(&mut self, x: &mut Inline) {
            if let Inline::Image(i) = x {
                mark_off(&mut i.attr);
            }
            let target = match x {
                Inline::Image(i) => &mut i.target,
                Inline::Link(l) => &mut l.target,
                _ => return panir::walk_inline(self, x),
            };
            let inside = Path::new(&*target.url).strip_prefix(self.1).ok();
            if let (true, Some(rest)) = (target.url.starts_with('/'), inside) {
                let depth = self.0.strip_prefix(self.1).map_or(0, |d| d.components().count());
                target.url = format!("{}{}", "../".repeat(depth), rest.to_string_lossy()).into();
            }
            panir::walk_inline(self, x);
        }

        fn visit_block(&mut self, x: &mut Block) {
            let attr = match x {
                Block::Div(d) => &mut d.attr,
                Block::CodeBlock(c) => &mut c.attr,
                _ => return panir::walk_block(self, x),
            };
            mark_off(attr);
            panir::walk_block(self, x);
        }
    }
    /// The mark taken off, and an `include` that failed as written again.
    fn mark_off(attr: &mut Attr) {
        if let Some(file) = attr.get(INCLUDED).map(String::from) {
            attr.attributes.retain(|a| a.0 != INCLUDED);
            attr.classes.retain(|c| &**c != SHORTCODE);
            for a in attr.attributes.iter_mut().filter(|a| a.0 == "include") {
                a.1 = file.as_str().into();
            }
        }
    }
    let mut files: Vec<String> = match doc.meta.remove(INCLUDED) {
        Some(MetaValue::MetaList(l)) => (l.iter())
            .map(|f| {
                from(dir, root, &panir::stringify(f))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect(),
        _ => vec![],
    };
    I(dir, root).visit_pandoc(doc);
    files.sort();
    files.dedup();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equation_references() {
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[
            {"t":"Para","c":[{"t":"Math","c":[{"t":"DisplayMath"},"x"]},{"t":"Space"},{"t":"Str","c":"{#eq-a}"}]},
            {"t":"Para","c":[{"t":"Cite","c":[[{"citationId":"eq-a","citationPrefix":[],"citationSuffix":[],"citationMode":{"t":"AuthorInText"},"citationNoteNum":1,"citationHash":0}],[{"t":"Str","c":"@eq-a"}]]},
            {"t":"Space"},{"t":"Cite","c":[[{"citationId":"knuth","citationPrefix":[],"citationSuffix":[],"citationMode":{"t":"AuthorInText"},"citationNoteNum":2,"citationHash":0}],[{"t":"Str","c":"@knuth"}]]}]}]}"#,
        )
        .unwrap();
        equations(&mut doc);
        let html = panir::to_string(&doc);
        assert!(
            html.contains(
                r#"{"t":"Span","c":[["eq-a",[],[]],[{"t":"Math","c":[{"t":"DisplayMath"},"x \\tag{1}"]}]]}"#
            ),
            "{html}"
        );
        assert!(
            html.contains("\"#eq-a\"") && html.contains("Equation\u{a0}1"),
            "{html}"
        );
        assert!(html.contains("\"citationId\":\"knuth\""), "{html}");
    }

    #[test]
    fn spellings() {
        let text = "a\n```{mermaid}\ngraph\n```\n`{mermaid}`\n";
        assert_eq!(
            &*fences(text.as_bytes()),
            b"a\n```mermaid\ngraph\n```\n`{mermaid}`\n"
        );
        assert!(matches!(fences(b"x"), Cow::Borrowed(_)));
        assert_eq!(
            &*controls(Cow::Borrowed(b"a\x1b[1mb\x1b[0m\x07\tc\n")),
            b"ab\tc\n"
        );
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[
            {"t":"Para","c":[{"t":"Str","c":"{{<"},{"t":"Space"},{"t":"Str","c":"include"},{"t":"Space"},{"t":"Str","c":"../C.md"},{"t":"Space"},{"t":"Str","c":">}}"}]},
            {"t":"CodeBlock","c":[["",["mermaid"],[]],"a-->b"]}]}"#,
        )
        .unwrap();
        includes(&mut doc, Path::new("/s/d"), Path::new("/s"));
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
        assert_eq!(
            included(&mut doc, Path::new("/s/d"), Path::new("/s")),
            ["/s/d/../C.md"]
        );
        // (not filled here: as written again)
        let Block::Div(d) = &doc.blocks[0] else { panic!() };
        assert_eq!(d.attr.attributes, [("include".into(), "../C.md".into())]);
        // a raw block that is one, and `include-after-body`: raw includes
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{"include-after-body":{"t":"MetaInlines","c":[{"t":"Str","c":"s.html"}]}},"blocks":[
            {"t":"RawBlock","c":["html","{{< include ../b.html >}}\n"]},
            {"t":"Para","c":[{"t":"Str","c":"{{<"},{"t":"Space"},{"t":"Str","c":"include"},{"t":"Space"},{"t":"Str","c":"/m/C.md"},{"t":"Space"},{"t":"Str","c":">}}"}]}]}"#,
        )
        .unwrap();
        includes(&mut doc, Path::new("/s/d"), Path::new("/s"));
        let raw = |b: &Block| match b {
            Block::CodeBlock(c) => (
                c.attr.get("include").map(String::from),
                c.attr.get("raw").map(String::from),
            ),
            _ => (None, None),
        };
        let html = Some("html".to_string());
        assert_eq!(raw(&doc.blocks[0]), (Some("/s/d/../b.html".into()), html.clone()));
        // a path from `/`: from the site's root (Quarto's)
        let Block::Div(d) = &doc.blocks[1] else { panic!() };
        assert_eq!(d.attr.get("include"), Some("/s/m/C.md"));
        // in a div of its key's class, put in place at the render
        let Block::Div(d) = &doc.blocks[2] else { panic!() };
        assert_eq!(d.attr.classes, ["para-include-after-body"]);
        assert_eq!(raw(&d.content[0]), (Some("/s/d/s.html".into()), html));
        assert!(!doc.meta.contains_key("include-after-body"));
        assert!(included(&mut doc, Path::new("/s/d"), Path::new("/s")).contains(&"/s/m/C.md".into()));
        // a shortcode's div, filled: its blocks in its place, its image's
        // path as the file wrote it, the file kept for `included`
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{"para-included":{"t":"MetaList","c":[{"t":"MetaString","c":"m/C.md"}]}},"blocks":[{"t":"Div","c":[["",["para-shortcode"],[["para-included","m/C.md"]]],[
            {"t":"Header","c":[1,["",[],[]],[{"t":"Str","c":"H"}]]},
            {"t":"Para","c":[{"t":"Image","c":[["",[],[]],[],["/s/d/m/i/x.png",""]]}]}]]}]}"#,
        )
        .unwrap();
        unwrap(&mut doc, Path::new("/s/d"), Path::new("/s"));
        let [Block::Header(_), Block::Para(p)] = &doc.blocks[..] else {
            panic!()
        };
        let [Inline::Image(i)] = &p[..] else { panic!() };
        assert_eq!(&*i.target.url, "i/x.png");
        assert_eq!(
            included(&mut doc, Path::new("/s/d"), Path::new("/s")),
            ["/s/d/m/C.md"]
        );
        // an included file's image, made absolute by the step: relative again
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[{"t":"Para","c":[
            {"t":"Image","c":[["",[],[]],[],["/s/m/i/x.png",""]]},{"t":"Image","c":[["",[],[]],[],["/elsewhere/y.png",""]]}]}]}"#,
        )
        .unwrap();
        included(&mut doc, Path::new("/s/d/e"), Path::new("/s"));
        let Block::Para(p) = &doc.blocks[0] else { panic!() };
        let urls: Vec<&str> = (p.iter())
            .filter_map(|i| match i {
                Inline::Image(i) => Some(&*i.target.url),
                _ => None,
            })
            .collect();
        assert_eq!(urls, ["../../m/i/x.png", "/elsewhere/y.png"]);
    }
}
