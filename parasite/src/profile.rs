//! A document made for one profile (DESIGN, "Profiles"): the transform
//! built into para.site that keeps the content meant for it, and the
//! metadata its front matter gives that profile.

use panir::{Block, MetaValue, VisitMut};

use crate::Document;

/// `doc` for the profile `name`: a div of class `content-visible` is kept
/// (its content, the div unwrapped) when its `when-format` names the
/// profile or its `unless-format` does not, `content-hidden` the other way
/// round; and `format: {NAME: {metadata: {...}}}` in the front matter
/// sets those fields, as do the other keys of `format: {NAME: {...}}`
/// (Quarto's: `pdf-engine`, `documentclass`, `toc`). `format` itself is
/// then gone: the other profiles' metadata is not this output's (a PDF's
/// raw header, read as Markdown, would be a citation to citeproc here).
/// What it includes ([`INCLUDES`]) comes after the page's own.
pub(crate) fn for_profile(doc: &mut Document, name: &str) {
    struct Keep<'a>(&'a str);
    impl VisitMut for Keep<'_> {
        fn visit_blocks(&mut self, xs: &mut Vec<Block>) {
            let mut i = 0;
            while i < xs.len() {
                match &mut xs[i] {
                    Block::Div(d) => match shown(&d.attr, self.0) {
                        Some(true) => {
                            let content = std::mem::take(&mut d.content);
                            xs.splice(i..=i, content);
                        }
                        Some(false) => drop(xs.remove(i)),
                        None => i += 1,
                    },
                    _ => i += 1,
                }
            }
            panir::walk_blocks(self, xs);
        }
    }
    Keep(name).visit_pandoc(doc);
    if let Some(MetaValue::MetaMap(mut m)) = doc.meta.remove("format")
        && let Some(MetaValue::MetaMap(p)) = m.remove(name)
    {
        let mut fields = p;
        if let Some(MetaValue::MetaMap(f)) = fields.remove("metadata") {
            fields.extend(f);
        }
        // what it includes after the page's, as pandoc's options add up
        for key in INCLUDES {
            let list = |v: MetaValue| match v {
                MetaValue::MetaList(l) => l,
                v => vec![v],
            };
            if let Some(own) = fields.remove(key) {
                let mut all = doc.meta.remove(key).map(list).unwrap_or_default();
                all.extend(list(own));
                doc.meta.insert(key.into(), MetaValue::MetaList(all));
            }
        }
        doc.meta.extend(fields);
    }
}

/// pandoc's options naming what a page includes, given in its front
/// matter as Quarto does: each a file, a text (`text:`), or a list of them.
pub(crate) const INCLUDES: [&str; 3] = ["include-in-header", "include-before-body", "include-after-body"];

/// What the page's or its profile's [`INCLUDES`] give, put in place: in
/// pandoc's `header-includes` after its own, or at the start or the end of
/// the content. The files the read's include step made raw (a div of the
/// key's class, see `quarto::includes`), then the texts. A text is read by
/// pandoc as Markdown (raw HTML a raw block, not in a `<p>`); for a writer
/// of `raw` (`typst`, `latex`: a PDF's), it is raw in it, as Quarto gives
/// it: the text pandoc read as Markdown, written back ([`plain`]). A file
/// left here (not read by the include step: no `[read] include-roots`, or
/// a profile's metadata file) or an entry that is neither is an error.
pub(crate) fn includes(doc: &mut Document, raw: Option<&str>) -> Result<(), String> {
    let class = |d: &panir::Div| {
        INCLUDES
            .into_iter()
            .find(|k| d.attr.classes.iter().any(|c| c.strip_prefix("para-") == Some(*k)))
    };
    let mut header = Vec::new();
    for b in std::mem::take(&mut doc.blocks) {
        match b {
            Block::Div(d) if class(&d) == Some("include-in-header") => {
                header.extend(d.content.into_iter().map(|b| MetaValue::MetaBlocks(vec![b])));
            }
            Block::Div(d) if class(&d).is_some() => doc.blocks.extend(d.content),
            b => doc.blocks.push(b),
        }
    }
    for key in INCLUDES {
        let entries = match doc.meta.remove(key) {
            Some(MetaValue::MetaList(l)) => l,
            Some(v) => vec![v],
            None => continue,
        };
        let mut blocks = Vec::new();
        for e in entries {
            let text = match e {
                MetaValue::MetaMap(mut m) => m.remove("text"),
                MetaValue::MetaInlines(_) | MetaValue::MetaString(_) => {
                    return Err(format!(
                        "`{key}` names a file, `{}`: files are read by the include step \
                         (`[read] include-roots`), from a page's front matter or `[read] metadata-file`",
                        panir::stringify(&e)
                    ));
                }
                _ => None,
            };
            let Some(text) = text else {
                return Err(format!("`{key}`: an entry neither a file nor `text:`"));
            };
            blocks.push(match (text, raw) {
                (t, Some(format)) => {
                    let text = match t {
                        MetaValue::MetaBlocks(b) => b.iter().map(plain).collect::<Vec<_>>().join("\n\n"),
                        MetaValue::MetaInlines(i) => plain_inlines(&i),
                        t => panir::stringify(&t),
                    };
                    let raw = panir::RawBlock {
                        format: format.into(),
                        text: text.into(),
                    };
                    vec![Block::RawBlock(Box::new(raw))]
                }
                (MetaValue::MetaBlocks(b), None) => match <[Block; 1]>::try_from(b) {
                    Ok([Block::Para(i) | Block::Plain(i)]) => vec![Block::Plain(i)],
                    Ok([b]) => vec![b],
                    Err(b) => b,
                },
                (MetaValue::MetaInlines(i), None) => vec![Block::Plain(i)],
                (t, None) => vec![Block::Plain(vec![panir::Inline::Str(
                    panir::stringify(&t).into(),
                )])],
            });
        }
        match key {
            "include-in-header" => {
                header.extend(blocks.into_iter().map(|b| match <[Block; 1]>::try_from(b) {
                    Ok([Block::Plain(i)]) => MetaValue::MetaInlines(i),
                    Ok(b) => MetaValue::MetaBlocks(b.into()),
                    Err(b) => MetaValue::MetaBlocks(b),
                }))
            }
            "include-before-body" => drop(doc.blocks.splice(0..0, blocks.into_iter().flatten())),
            _ => doc.blocks.extend(blocks.into_iter().flatten()),
        }
    }
    let mut all = match doc.meta.remove("header-includes") {
        Some(MetaValue::MetaList(l)) => l,
        Some(v) => vec![v],
        None => vec![],
    };
    all.extend(header);
    if !all.is_empty() {
        doc.meta
            .insert("header-includes".into(), MetaValue::MetaList(all));
    }
    Ok(())
}

/// A block's text as written, near enough, from what pandoc read: a
/// paragraph's lines, quotes straight again (`smart` made them `Quoted`),
/// code in its backticks; what else Markdown made of the text is its
/// plain text. Enough for raw code in a format pandoc does not read
/// (a note's Typst `#set` and `#show` rules).
fn plain(b: &Block) -> String {
    match b {
        Block::Para(i) | Block::Plain(i) => plain_inlines(i),
        Block::CodeBlock(c) => c.text.to_string(),
        Block::RawBlock(r) => r.text.to_string(),
        b => panir::stringify(b),
    }
}

fn plain_inlines(inlines: &[panir::Inline]) -> String {
    use panir::{Inline, QuoteType};
    let one = |i: &Inline| match i {
        Inline::Str(s) => s.to_string(),
        Inline::Space => " ".into(),
        Inline::SoftBreak | Inline::LineBreak => "\n".into(),
        Inline::Quoted(q) => {
            let mark = if q.quote_type == QuoteType::DoubleQuote {
                '"'
            } else {
                '\''
            };
            format!("{mark}{}{mark}", plain_inlines(&q.content))
        }
        Inline::Code(c) => format!("`{}`", c.text),
        Inline::RawInline(r) => r.text.to_string(),
        i => panir::stringify(i),
    };
    inlines.iter().map(one).collect()
}

/// Whether a div is shown in the profile `name`: `None` if it is not one
/// of `content-visible` or `content-hidden`.
fn shown(attr: &panir::Attr, name: &str) -> Option<bool> {
    let visible = match () {
        _ if attr.classes.iter().any(|c| c == "content-visible") => true,
        _ if attr.classes.iter().any(|c| c == "content-hidden") => false,
        _ => return None,
    };
    let named = match (attr.get("when-format"), attr.get("unless-format")) {
        (Some(f), _) => f == name,
        (None, Some(f)) => f != name,
        // `content-hidden` alone hides it everywhere
        (None, None) => true,
    };
    Some(visible == named)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_per_profile() {
        let doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{"format":{"t":"MetaMap","c":{"slides":{"t":"MetaMap","c":{"metadata":{"t":"MetaMap","c":{"author":{"t":"MetaString","c":"A"}}}}}}}},"blocks":[
            {"t":"Div","c":[["",["content-visible"],[["when-format","html"]]],[{"t":"Para","c":[{"t":"Str","c":"h"}]}]]},
            {"t":"Div","c":[["",["content-visible"],[["when-format","slides"]]],[{"t":"Para","c":[{"t":"Str","c":"s"}]}]]},
            {"t":"Div","c":[["",["content-hidden"],[["unless-format","html"]]],[{"t":"Div","c":[["",["content-hidden"],[]],[]]},{"t":"Para","c":[{"t":"Str","c":"h2"}]}]]},
            {"t":"Div","c":[["",["other"],[]],[{"t":"Para","c":[{"t":"Str","c":"o"}]}]]}]}"#,
        )
        .unwrap();
        let text = |name: &str| {
            let mut d = doc.clone();
            for_profile(&mut d, name);
            (
                panir::stringify(&d.blocks),
                d.meta.get("author").map(panir::stringify),
            )
        };
        assert_eq!(text("html"), ("hh2o".into(), None));
        assert_eq!(text("slides"), ("so".into(), Some("A".into())));
        let mut d = doc.clone();
        for_profile(&mut d, "html");
        assert!(!d.meta.contains_key("format"));
        // Quarto's `include-in-header` texts, after `header-includes`
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{"header-includes":{"t":"MetaInlines","c":[{"t":"Str","c":"h"}]},"format":{"t":"MetaMap","c":{"html":{"t":"MetaMap","c":{"include-in-header":{"t":"MetaList","c":[{"t":"MetaMap","c":{"text":{"t":"MetaBlocks","c":[{"t":"Para","c":[{"t":"RawInline","c":["html","<x/>"]}]}]}}}]}}}}}},"blocks":[]}"#,
        )
        .unwrap();
        for_profile(&mut doc, "html");
        let mut typst = doc.clone();
        includes(&mut doc, None).unwrap();
        let Some(MetaValue::MetaList(l)) = doc.meta.get("header-includes") else {
            panic!()
        };
        assert!(
            matches!(&l[..], [MetaValue::MetaInlines(_), MetaValue::MetaInlines(i)] if matches!(&i[..], [panir::Inline::RawInline(_)]))
        );
        // for a PDF by Typst: raw Typst, its quotes straight
        let text: MetaValue = serde_json::from_str(
            r##"{"t":"MetaBlocks","c":[{"t":"Para","c":[{"t":"Str","c":"#show"},{"t":"Space"},{"t":"Str","c":"x:"},{"t":"SoftBreak"},{"t":"Str","c":"rgb("},{"t":"Quoted","c":[{"t":"DoubleQuote"},[{"t":"Str","c":"#f1f3f5"}]]},{"t":"Str","c":")"}]}]}"##,
        )
        .unwrap();
        let m = [("text".into(), text)].into_iter().collect();
        typst
            .meta
            .insert("include-in-header".into(), MetaValue::MetaMap(m));
        includes(&mut typst, Some("typst")).unwrap();
        let Some(MetaValue::MetaList(l)) = typst.meta.get("header-includes") else {
            panic!()
        };
        let MetaValue::MetaBlocks(b) = &l[1] else { panic!() };
        let [Block::RawBlock(r)] = &b[..] else { panic!() };
        assert_eq!((&*r.format, &*r.text), ("typst", "#show x:\nrgb(\"#f1f3f5\")"));
    }
}
