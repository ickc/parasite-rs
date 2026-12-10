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
/// (Quarto's: `pdf-engine`, `documentclass`, `toc`).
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
    let Some(MetaValue::MetaMap(m)) = doc.meta.get("format") else {
        return;
    };
    let Some(MetaValue::MetaMap(p)) = m.get(name) else {
        return;
    };
    let mut fields = p.clone();
    if let Some(MetaValue::MetaMap(f)) = fields.remove("metadata") {
        fields.extend(f);
    }
    doc.meta.extend(fields);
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
    }
}
