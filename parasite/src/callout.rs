//! Callouts, a transform built in for the `para` theme: a div of class
//! `callout-note`, `-tip`, `-warning`, `-important` or `-caution` gets a
//! title (its `title`, else a heading first in it, else its kind, but for
//! `appearance="minimal"` or `"simple"`, which then has none, as Quarto's), and with
//! `collapse` (`true`: closed; `false`: open) is a fold, `<details>`.

use panir::{Attr, Block, Div, Inline, RawBlock, VisitMut};

use crate::Document;

const KINDS: [&str; 5] = ["note", "tip", "warning", "important", "caution"];

pub(crate) fn callouts(doc: &mut Document) {
    struct C;
    impl VisitMut for C {
        fn visit_blocks(&mut self, xs: &mut Vec<Block>) {
            panir::walk_blocks(self, xs);
            for b in std::mem::take(xs) {
                match b {
                    Block::Div(d) if kind(&d.attr).is_some() => xs.extend(callout(*d)),
                    b => xs.push(b),
                }
            }
        }
    }
    C.visit_pandoc(doc);
}

fn kind(attr: &Attr) -> Option<&'static str> {
    let k = attr.classes.iter().find_map(|c| c.strip_prefix("callout-"))?;
    KINDS.into_iter().find(|x| *x == k)
}

fn callout(mut d: Div) -> Vec<Block> {
    let kind = kind(&d.attr).expect("a callout");
    let untitled = d.attr.get("title").is_none() && !matches!(d.content.first(), Some(Block::Header(_)));
    let minimal = untitled && matches!(d.attr.get("appearance"), Some("minimal" | "simple"));
    let title: Vec<Inline> = match (d.attr.get("title"), d.content.first()) {
        (Some(t), _) => vec![Inline::Str(t.into())],
        (None, Some(Block::Header(_))) => match d.content.remove(0) {
            Block::Header(h) => h.content,
            _ => unreachable!(),
        },
        _ => vec![Inline::Str(
            format!("{}{}", kind[..1].to_uppercase(), &kind[1..]).into(),
        )],
    };
    let collapse = d.attr.get("collapse").map(|c| c != "false");
    d.attr.attributes.retain(|(k, _)| k != "title" && k != "collapse");
    d.attr.classes.insert(0, "callout".into());
    let Some(closed) = collapse else {
        if minimal {
            return vec![Block::Div(Box::new(d))];
        }
        let title = Div {
            attr: Attr {
                classes: vec!["callout-title".into()],
                ..Attr::default()
            },
            content: vec![Block::Plain(title)],
        };
        d.content.insert(0, Block::Div(Box::new(title)));
        return vec![Block::Div(Box::new(d))];
    };
    let id = match d.attr.identifier.is_empty() {
        true => String::new(),
        false => format!(" id=\"{}\"", escape(&d.attr.identifier)),
    };
    let classes = escape(&d.attr.classes.join(" "));
    let open = if closed { "" } else { " open=\"open\"" };
    let mut blocks = vec![
        raw(format!(
            "<details{id} class=\"{classes}\"{open}><summary class=\"callout-title\">"
        )),
        Block::Plain(title),
        raw("</summary>".into()),
    ];
    blocks.append(&mut d.content);
    blocks.push(raw("</details>".into()));
    blocks
}

fn raw(text: String) -> Block {
    Block::RawBlock(Box::new(RawBlock {
        format: "html".into(),
        text: text.into(),
    }))
}

/// `s` in an HTML attribute's quotes.
pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titled_and_folded() {
        let mut doc: Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[
            {"t":"Div","c":[["a",["callout-tip"],[]],[{"t":"Header","c":[2,["",[],[]],[{"t":"Str","c":"T"}]]},{"t":"Para","c":[{"t":"Str","c":"x"}]}]]},
            {"t":"Div","c":[["",["callout-warning"],[["collapse","true"],["title","W"]]],[{"t":"Para","c":[{"t":"Str","c":"y"}]}]]},
            {"t":"Div","c":[["",["callout-other"],[]],[]]},
            {"t":"Div","c":[["",["callout-note"],[["appearance","minimal"]]],[{"t":"Para","c":[{"t":"Str","c":"m"}]}]]},
            {"t":"Div","c":[["",["callout-important"],[["appearance","simple"]]],[{"t":"Para","c":[{"t":"Str","c":"s"}]}]]}]}"#,
        )
        .unwrap();
        callouts(&mut doc);
        // (a minimal or simple one has no title of its kind)
        assert_eq!(panir::stringify(&doc.blocks), "TxWyms");
        let Block::Div(d) = &doc.blocks[0] else { panic!() };
        assert_eq!(d.attr.classes, ["callout", "callout-tip"]);
        let Block::RawBlock(r) = &doc.blocks[1] else {
            panic!()
        };
        assert_eq!(
            &*r.text,
            r#"<details class="callout callout-warning"><summary class="callout-title">"#
        );
        assert_eq!(doc.blocks.len(), 9);
    }
}
