//! A page's record: what other pages and derived pages may know of it.

use std::collections::BTreeSet;

use panir::Inline;
use serde::{Deserialize, Serialize};

use crate::Document;

/// What other pages and derived pages may know of a page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// From the site's root, `a/b/` (`""`: the root).
    pub url: String,
    pub title: String,
    pub date: String,
    /// The sources it links to, from the site's root.
    pub links: Vec<String>,
}

/// What a page tells others: its URL from its path, its title and date,
/// and the sources it links to.
pub(crate) fn record(path: &str, doc: &Document) -> Record {
    struct Links<'a>(&'a str, BTreeSet<String>);
    impl panir::Visit for Links<'_> {
        fn visit_inline(&mut self, x: &Inline) {
            if let Inline::Link(l) = x
                && let Some((target, _)) = local_page(self.0, &l.target.url)
            {
                self.1.insert(target);
            }
            panir::walk_inline_ref(self, x);
        }
    }
    let mut links = Links(path, BTreeSet::new());
    panir::Visit::visit_pandoc(&mut links, doc);
    let field = |k: &str| doc.meta.get(k).map(panir::stringify).unwrap_or_default();
    let stem = path.strip_suffix(".md").unwrap_or(path);
    let url = match stem.strip_suffix("index") {
        Some(dir) if dir.is_empty() || dir.ends_with('/') => dir.to_string(),
        _ => format!("{stem}/"),
    };
    Record {
        url,
        title: field("title"),
        date: field("date"),
        links: links.1.into_iter().collect(),
    }
}

/// The source a link from the source `from` names, and the link's
/// fragment (`#x` or empty): a relative link to a `.md` file.
pub(crate) fn local_page(from: &str, url: &str) -> Option<(String, String)> {
    if url.contains(':') || url.starts_with('/') {
        return None;
    }
    let (path, fragment) = match url.split_once('#') {
        Some((p, f)) => (p, format!("#{f}")),
        None => (url, String::new()),
    };
    if !path.ends_with(".md") {
        return None;
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            c => parts.push(c),
        }
    }
    Some((parts.join("/"), fragment))
}

/// The link from the page at URL `from` to the one at `to` (both from the
/// root): relative, so a site works wherever it is served.
pub(crate) fn relative(from: &str, to: &str) -> String {
    let up = "../".repeat(from.matches('/').count());
    match format!("{up}{to}") {
        s if s.is_empty() => "./".into(),
        s => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_urls() {
        assert_eq!(
            local_page("a/b.md", "c.md#x"),
            Some(("a/c.md".into(), "#x".into()))
        );
        assert_eq!(
            local_page("a/b.md", "../index.md"),
            Some(("index.md".into(), "".into()))
        );
        assert_eq!(local_page("b.md", "../x.md"), None);
        assert_eq!(local_page("b.md", "https://x.org/a.md"), None);
        assert_eq!(local_page("b.md", "c.html"), None);
        assert_eq!(relative("a/b/", "c/"), "../../c/");
        assert_eq!(relative("", ""), "./");
        assert_eq!(relative("a/", ""), "../");
    }
}
