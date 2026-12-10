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
        doc.meta.extend(fields);
    }
}

/// Quarto's `include-in-header` given as text (`- text: |`), the page's
/// or its profile's: pandoc's `header-includes`, after its own. For a
/// writer of `raw` (`typst`, `latex`: a PDF's), the text is raw in it, as
/// Quarto gave it: the text pandoc read as Markdown, written back
/// ([`plain`]).
pub(crate) fn header_includes(meta: &mut panir::Meta, raw: Option<&str>) {
    let texts: Vec<MetaValue> = match meta.remove("include-in-header") {
        Some(MetaValue::MetaList(l)) => l,
        Some(v) => vec![v],
        None => return,
    };
    // (raw HTML pandoc read as a paragraph is put in the head as it is,
    // not in a `<p>`, which would end the head)
    let texts = texts.into_iter().filter_map(|t| match (t, raw) {
        (MetaValue::MetaMap(mut m), Some(format)) => m.remove("text").map(|t| {
            let text = match t {
                MetaValue::MetaBlocks(b) => b.iter().map(plain).collect::<Vec<_>>().join("\n\n"),
                MetaValue::MetaInlines(i) => plain_inlines(&i),
                t => panir::stringify(&t),
            };
            let raw = panir::RawBlock {
                format: format.into(),
                text: text.into(),
            };
            MetaValue::MetaBlocks(vec![Block::RawBlock(Box::new(raw))])
        }),
        (MetaValue::MetaMap(mut m), None) => match m.remove("text") {
            Some(MetaValue::MetaBlocks(b)) => match <[Block; 1]>::try_from(b) {
                Ok([Block::Para(i) | Block::Plain(i)]) => Some(MetaValue::MetaInlines(i)),
                Ok([b]) => Some(MetaValue::MetaBlocks(vec![b])),
                Err(b) => Some(MetaValue::MetaBlocks(b)),
            },
            t => t,
        },
        _ => None,
    });
    let mut all = match meta.remove("header-includes") {
        Some(MetaValue::MetaList(l)) => l,
        Some(v) => vec![v],
        None => vec![],
    };
    all.extend(texts);
    if !all.is_empty() {
        meta.insert("header-includes".into(), MetaValue::MetaList(all));
    }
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
        header_includes(&mut doc.meta, None);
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
        header_includes(&mut typst.meta, Some("typst"));
        let Some(MetaValue::MetaList(l)) = typst.meta.get("header-includes") else {
            panic!()
        };
        let MetaValue::MetaBlocks(b) = &l[1] else { panic!() };
        let [Block::RawBlock(r)] = &b[..] else { panic!() };
        assert_eq!((&*r.format, &*r.text), ("typst", "#show x:\nrgb(\"#f1f3f5\")"));
    }
}
