//! A page's record: what other pages and derived pages may know of it.

use std::collections::BTreeSet;

use panir::{Inline, MetaValue};
use serde::{Deserialize, Serialize};

use crate::Document;
use crate::config::Collection;

/// What other pages and derived pages may know of a page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// From the site's root, `a/b/` (`""`: the root) or a file's, `404.html`.
    /// Set by [`place`], from the path and the collection.
    pub url: String,
    /// A post (its collection is listed) and its category (its directory
    /// below the collection's, `""`: none). Set by [`place`].
    pub listed: bool,
    pub category: String,
    pub title: String,
    pub date: String,
    pub author: String,
    pub description: String,
    pub tags: Vec<String>,
    /// The profiles its front matter (`format`) names.
    pub formats: Vec<String>,
    /// Its profiles: `formats`, or else its collection's. Set by [`place`].
    pub profiles: Vec<String>,
    /// The sources it links to, from the site's root.
    pub links: Vec<String>,
}

/// What a page tells others from its document: its title, date, author,
/// description, tags, and the sources it links to.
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
    let list = |k: &str| match doc.meta.get(k) {
        Some(MetaValue::MetaList(l)) => l.iter().map(panir::stringify).collect(),
        Some(v) => vec![panir::stringify(v)],
        None => vec![],
    };
    // `format: [html, slides]` or `format: {html: …, slides: …}`
    let formats = match doc.meta.get("format") {
        Some(MetaValue::MetaMap(m)) => m.keys().map(|k| k.to_string()).collect(),
        _ => list("format"),
    };
    Record {
        title: field("title"),
        date: field("date"),
        author: list("author").join(", "),
        description: field("description"),
        tags: list("tags"),
        formats,
        links: links.1.into_iter().collect(),
        ..Record::default()
    }
}

/// Where the source `path` of `collection` goes: `c/a/b.md` → `a/b/`
/// (`out` before it), `index.md` → its directory, and a `404.md` at the
/// output's root → `404.html` (a server serves that file).
pub(crate) fn place(record: &mut Record, path: &str, collection: &Collection) {
    let rel = match collection.dir.as_str() {
        "" => path,
        dir => &path[dir.len() + 1..],
    };
    let stem = rel.strip_suffix(".md").unwrap_or(rel);
    let out = match collection.out.as_str() {
        "" => String::new(),
        o => format!("{}/", o.trim_end_matches('/')),
    };
    record.url = match stem.strip_suffix("index") {
        Some(dir) if dir.is_empty() || dir.ends_with('/') => format!("{out}{dir}"),
        _ if stem == "404" && out.is_empty() => "404.html".into(),
        _ => format!("{out}{stem}/"),
    };
    record.listed = collection.listed;
    record.profiles = match record.formats.is_empty() {
        true => collection.profiles.clone(),
        false => record.formats.clone(),
    };
    record.category = match (collection.listed, rel.rsplit_once('/')) {
        (true, Some((dir, _))) => dir.into(),
        _ => String::new(),
    };
}

/// The collection holding `path`: the one whose directory is the longest
/// that holds it.
pub(crate) fn collection<'a>(collections: &'a [Collection], path: &str) -> Option<&'a Collection> {
    collections
        .iter()
        .filter(|c| {
            c.dir.is_empty()
                || path
                    .strip_prefix(c.dir.as_str())
                    .is_some_and(|r| r.starts_with('/'))
        })
        .max_by_key(|c| c.dir.len())
}

/// The file a page at `url` is written to, as `file` (`index.html`) in
/// its directory; a page at a file's URL, at that URL.
pub(crate) fn out_file(url: &str, file: &str) -> String {
    match is_dir(url) {
        true => format!("{url}{file}"),
        false => url.into(),
    }
}

/// Whether `url` is a directory's, as most pages' are.
pub(crate) fn is_dir(url: &str) -> bool {
    url.is_empty() || url.ends_with('/')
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
        assert_eq!(relative("404.html", ""), "./");
    }

    #[test]
    fn places() {
        let c = |dir: &str, out: &str, listed| Collection {
            dir: dir.into(),
            out: out.into(),
            listed,
            profiles: vec![],
        };
        let cs = [c("", "", false), c("posts", "", true), c("pages", "p", false)];
        let at = |path: &str| {
            let mut r = Record::default();
            place(&mut r, path, collection(&cs, path).unwrap());
            (r.url, r.listed, r.category)
        };
        assert_eq!(at("posts/a/b.md"), ("a/b/".into(), true, "a".into()));
        assert_eq!(at("posts/b.md"), ("b/".into(), true, "".into()));
        assert_eq!(at("postscript.md"), ("postscript/".into(), false, "".into()));
        assert_eq!(at("pages/index.md"), ("p/".into(), false, "".into()));
        assert_eq!(at("404.md"), ("404.html".into(), false, "".into()));
        assert_eq!(at("pages/404.md"), ("p/404/".into(), false, "".into()));
        assert_eq!(out_file("a/", "present.html"), "a/present.html");
        assert_eq!(out_file("404.html", "index.html"), "404.html");
    }
}
