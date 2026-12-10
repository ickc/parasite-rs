//! A page's record: what other pages and derived pages may know of it.

use std::collections::{BTreeMap, BTreeSet};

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
    /// Its first heading (in no block): what the navigation calls a page
    /// without a title (Quarto's).
    #[serde(default)]
    pub heading: String,
    pub date: String,
    pub author: String,
    pub description: String,
    /// Its subtitle, and the beginning of its first paragraph (what a
    /// listing says of a page without a description).
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub excerpt: String,
    /// Its `categories` (Quarto's; a listing's column).
    #[serde(default)]
    pub categories: Vec<String>,
    /// The listings it shows (its `listing`, Quarto's).
    #[serde(default)]
    pub listings: Vec<crate::listing::Listing>,
    /// Its front matter's values that are text or lists of text (no
    /// maps), as written: what a listing's template shows of it.
    #[serde(default)]
    pub meta: BTreeMap<String, MetaValue>,
    /// Its `output-file` (Quarto's): its file's name in its directory,
    /// instead of its source's (an extension is dropped: the profile's).
    #[serde(default)]
    pub output_file: String,
    /// A profile's own `output-file` (`format: {NAME: {output-file}}`),
    /// by the profile's name: its file's name in the page's directory
    /// (an extension is dropped: the profile's).
    #[serde(default)]
    pub output_files: BTreeMap<String, String>,
    /// Where its profiles' files are made from: its URL, but when its
    /// first profile's own `output-file` names another. Set by [`place`].
    #[serde(default)]
    pub base: String,
    /// Its `aliases` (Quarto's): where it was, as written, from its
    /// directory or from the root (`/a.html`); a page there redirects to it.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Its preview (`image`), as written: a file it names (`files`).
    pub image: String,
    pub tags: Vec<String>,
    /// The profiles its front matter (`format`) names.
    pub formats: Vec<String>,
    /// The filters its metadata (`filters`, Quarto's) names: an entry's
    /// name, or its `path`.
    #[serde(default)]
    pub filters: Vec<String>,
    /// Its profiles: `formats`, or else its collection's. Set by [`place`].
    pub profiles: Vec<String>,
    /// The sources it links to, from the site's root.
    pub links: Vec<String>,
    /// Every link's URL as written, in order, in what its first profile
    /// shows (the post graph's links and external links).
    pub urls: Vec<String>,
    /// The keys it cites, in its text and its `nocite` (`*`: all), whether
    /// or not the bibliography has them (pandoc-crossref's `fig:x` too).
    pub cites: Vec<String>,
    /// The works its bibliography lists, by key: citeproc's entries
    /// (`ref-KEY`) in its document (a book's references, resolved
    /// before), what the post graph's citations are of when the site
    /// has no bibliography of its own.
    #[serde(default)]
    pub entries: Vec<String>,
    /// `draft: true`: not built, in no listing.
    pub draft: bool,
    /// `unlisted: true`: built, at its URL, and shown nowhere else: in no
    /// listing, feed, sitemap, search or post graph.
    #[serde(default)]
    pub unlisted: bool,
    /// Its language, as its front matter (`lang`) or its file's name says.
    pub lang: String,
    /// The language it is a version in, of the source its name drops it
    /// from (`x.en.md` of `x.md`), in no listing; and the languages it has
    /// a version in made by conversion. Set each build, as `url`.
    pub translation: String,
    pub converted: Vec<String>,
    /// The local files it names (images, links, raw HTML's `src` and
    /// `href`) that are in the output: as written → (where in the output,
    /// the site's file copied there, or `""` if a whole directory is).
    pub files: BTreeMap<String, (String, String)>,
    /// Files beside it in the output, named by their content's hash (a
    /// notebook's images, an image from outside the media directories):
    /// kept with its document in the cache.
    pub own: Vec<String>,
    /// It shows a gallery (a folder's pictures): the lightbox's script
    /// is written into the site and loaded on its page.
    #[serde(default)]
    pub gallery: bool,
}

/// What a page tells others from its document: its title, date, author,
/// description, tags, and the sources it links to.
pub(crate) fn record(path: &str, doc: &Document) -> Record {
    struct Links<'a>(
        &'a str,
        BTreeSet<String>,
        Vec<String>,
        BTreeSet<String>,
        Vec<String>,
    );
    impl panir::Visit for Links<'_> {
        fn visit_inline(&mut self, x: &Inline) {
            match x {
                Inline::Link(l) => {
                    if let Some((target, _)) = local_page(self.0, &l.target.url) {
                        self.1.insert(target);
                    }
                    self.2.push(l.target.url.to_string());
                }
                Inline::Cite(c) => self.3.extend(c.citations.iter().map(|c| c.id.to_string())),
                _ => {}
            }
            panir::walk_inline_ref(self, x);
        }
        fn visit_block(&mut self, x: &panir::Block) {
            if let panir::Block::Div(d) = x
                && d.attr.classes.iter().any(|c| c == "csl-entry")
                && let Some(key) = d.attr.identifier.strip_prefix("ref-")
            {
                self.4.push(key.into());
            }
            panir::walk_block_ref(self, x);
        }
    }
    let mut links = Links(path, BTreeSet::new(), Vec::new(), BTreeSet::new(), Vec::new());
    panir::Visit::visit_pandoc(&mut links, doc);
    let field = |k: &str| doc.meta.get(k).map(panir::stringify).unwrap_or_default();
    let list = |k: &str| match doc.meta.get(k) {
        Some(MetaValue::MetaList(l)) => l.iter().map(panir::stringify).collect(),
        Some(v) => vec![panir::stringify(v)],
        None => vec![],
    };
    // a filter by its name, or a map's `path` (Quarto's `{path, at}`)
    let filters = match doc.meta.get("filters") {
        Some(MetaValue::MetaList(l)) => (l.iter())
            .map(|f| match f {
                MetaValue::MetaMap(m) => m.get("path").map(panir::stringify).unwrap_or_default(),
                f => panir::stringify(f),
            })
            .collect(),
        _ => list("filters"),
    };
    // `format: [html, slides]` or `format: {html: …, slides: …}`
    let formats = match doc.meta.get("format") {
        Some(MetaValue::MetaMap(m)) => m.keys().map(|k| k.to_string()).collect(),
        _ => list("format"),
    };
    // a profile's own `output-file`
    let output_files = match doc.meta.get("format") {
        Some(MetaValue::MetaMap(m)) => (m.iter())
            .filter_map(|(k, v)| match v {
                MetaValue::MetaMap(o) => o.get("output-file").map(|f| (k.to_string(), panir::stringify(f))),
                _ => None,
            })
            .collect(),
        _ => BTreeMap::new(),
    };
    // the graph's links and citations: what its first profile shows, as
    // the Python build saw its page (its render's links: every profile's)
    let mut shown = doc.clone();
    crate::profile::for_profile(&mut shown, formats.first().map_or(crate::HTML, |f| f.as_str()));
    let mut seen = Links(path, BTreeSet::new(), Vec::new(), BTreeSet::new(), Vec::new());
    panir::Visit::visit_pandoc(&mut seen, &shown);
    let text = |v: &MetaValue| !matches!(v, MetaValue::MetaMap(_) | MetaValue::MetaList(_));
    let meta = (doc.meta.iter())
        .filter(|(k, v)| match v {
            MetaValue::MetaList(l) => l.iter().all(text),
            v => text(v) && k.as_str() != "para-input-file",
        })
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    Record {
        title: field("title"),
        heading: (doc.blocks.iter())
            .find_map(|b| match b {
                panir::Block::Header(h) => Some(panir::stringify(&h.content)),
                _ => None,
            })
            .unwrap_or_default(),
        date: field("date"),
        author: list("author").join(", "),
        description: field("description"),
        subtitle: field("subtitle"),
        excerpt: crate::listing::excerpt(&doc.blocks, 175),
        listings: crate::listing::listings(doc.meta.get("listing")),
        meta,
        output_file: field("output-file"),
        output_files,
        aliases: list("aliases"),
        image: field("image"),
        tags: list("tags"),
        categories: list("categories"),
        formats,
        filters,
        links: links.1.into_iter().collect(),
        urls: seen.2,
        cites: seen.3.into_iter().collect(),
        entries: seen.4,
        draft: flag(&doc.meta, "draft"),
        unlisted: flag(&doc.meta, "unlisted"),
        lang: field("lang"),
        ..Record::default()
    }
}

/// Whether `meta` says `key: true`.
pub(crate) fn flag(meta: &panir::Meta, key: &str) -> bool {
    match meta.get(key) {
        Some(MetaValue::MetaBool(b)) => *b,
        Some(v) => panir::stringify(v) == "true",
        None => false,
    }
}

/// Where the source `path` of `collection` goes: `c/a/b.md` → `a/b/`
/// (`out` before it), `index.md` → its directory, and a `404.md` at the
/// output's root → `404.html` (a server serves that file); `a/b.html` if
/// its first profile is `{stem}.html`, as `stem_html` says.
pub(crate) fn place(
    record: &mut Record,
    path: &str,
    collection: &Collection,
    stem_html: impl Fn(&str) -> bool,
) {
    let rel = match collection.dir.as_str() {
        "" => path,
        dir => &path[dir.len() + 1..],
    };
    let mut stem = match rel.rsplit_once('.') {
        Some((s, _)) if !s.ends_with('/') && !s.is_empty() => s,
        _ => rel,
    }
    .to_string();
    // its `output-file`, a name in its directory
    let named = &record.output_file;
    if segment_name(named) {
        let name = named.rsplit_once('.').map_or(named.as_str(), |s| s.0);
        stem = format!("{}{name}", page_dir(&stem));
    }
    let stem = stem.as_str();
    let out = match collection.out.as_str() {
        "" => String::new(),
        o => format!("{}/", o.trim_end_matches('/')),
    };
    record.profiles = match record.formats.is_empty() {
        true => collection.profiles.clone(),
        false => record.formats.clone(),
    };
    let first = record.profiles.first().cloned().unwrap_or_default();
    let file = stem_html(&first);
    record.base = match stem.strip_suffix("index") {
        _ if file => format!("{out}{stem}.html"),
        Some(dir) if dir.is_empty() || dir.ends_with('/') => format!("{out}{dir}"),
        _ if stem == "404" && out.is_empty() => "404.html".into(),
        _ => format!("{out}{stem}/"),
    };
    // at its first profile's own file, if it names one
    record.url = match record.output_files.contains_key(&first) {
        true => record.output(&first, if file { "{stem}.html" } else { "index.html" }),
        false => record.base.clone(),
    };
    record.listed = collection.listed;
    record.category = match (collection.listed, rel.rsplit_once('/')) {
        (true, Some((dir, _))) => dir.into(),
        _ => String::new(),
    };
}

/// The collection holding `path`: of those whose extensions it has and
/// that do not exclude it, the one whose directory is the longest that
/// holds it (the first of two).
pub(crate) fn collection<'a>(collections: &'a [Collection], path: &str) -> Option<&'a Collection> {
    let under =
        |p: &str, dir: &str| dir.is_empty() || p.strip_prefix(dir).is_some_and(|r| r.starts_with('/'));
    collections
        .iter()
        .filter(|c| {
            let rel = path
                .get(c.dir.len()..)
                .unwrap_or_default()
                .trim_start_matches('/');
            let out = |x: &String| {
                let x = x.trim_end_matches('/');
                if x.contains('*') {
                    return crate::listing::excludes(x, rel);
                }
                !x.is_empty() && (rel == x || under(rel, x))
            };
            under(path, &c.dir)
                && c.ext.iter().any(|e| path.ends_with(e.as_str()))
                && !c.exclude.iter().any(out)
        })
        .rev()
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

/// The file a page at `url` is written to in a profile whose file is
/// `file`: [`out_file`]; at a file's URL, in a profile `{stem}X`, the file
/// beside it (`a/b.html`, `a/b.pdf`, `a/b-slides.html`).
pub(crate) fn out_of(url: &str, file: &str) -> String {
    match file.strip_prefix("{stem}") {
        Some(rest) if !is_dir(url) => {
            let stem = url.rsplit_once('.').map_or(url, |s| s.0);
            format!("{stem}{rest}")
        }
        _ => out_file(url, file),
    }
}

impl Record {
    /// The file it is written to in the profile `name`, whose file is
    /// `file`: [`out_of`] its base, or the profile's own `output-file`
    /// beside it, with the profile's extension.
    pub(crate) fn output(&self, name: &str, file: &str) -> String {
        let out = out_of(&self.base, file);
        let own = self.output_files.get(name).filter(|f| segment_name(f));
        match (own, out.rsplit_once('.')) {
            (Some(f), Some((_, ext))) => {
                let stem = f.rsplit_once('.').map_or(f.as_str(), |s| s.0);
                format!("{}{stem}.{ext}", page_dir(&self.base))
            }
            _ => out,
        }
    }
}

/// Whether `name` is a file's name in a directory: no `/`, not hidden.
fn segment_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.starts_with('.')
}

/// The directory of the page at `url`, from the output's root.
pub(crate) fn page_dir(url: &str) -> &str {
    &url[..url.rfind('/').map_or(0, |i| i + 1)]
}

/// Whether `url` is a directory's, as most pages' are.
pub(crate) fn is_dir(url: &str) -> bool {
    url.is_empty() || url.ends_with('/')
}

/// Whether a link's path names a source, a page: a `.md` file (Quarto's
/// `.qmd`), a notebook.
pub(crate) fn names_page(path: &str) -> bool {
    [".md", ".qmd", ".ipynb"].iter().any(|e| path.ends_with(e))
}

/// The source a link from the source `from` names, and the link's
/// fragment (`#x` or empty): a link to a page ([`names_page`]), from the
/// source's directory or, starting with `/`, from the site's root.
pub(crate) fn local_page(from: &str, url: &str) -> Option<(String, String)> {
    // a URL, or another host's
    if scheme(url) || url.starts_with("//") {
        return None;
    }
    let (path, fragment) = match url.split_once('#') {
        Some((p, f)) => (p, format!("#{f}")),
        None => (url, String::new()),
    };
    if !names_page(path) {
        return None;
    }
    // from the source's directory, or from the site's root with `/`
    let mut parts: Vec<&str> = match path.starts_with('/') {
        true => vec![],
        false => from.split('/').collect(),
    };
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
/// root): relative, so a site works wherever it is served; from a path
/// (`/a/404.html`, a page shown at any depth), that path's directory and
/// `to`.
pub(crate) fn relative(from: &str, to: &str) -> String {
    if from.starts_with('/')
        && let Some((dir, _)) = from.rsplit_once('/')
    {
        return format!("{dir}/{}", encode(to));
    }
    match from.matches('/').count() {
        0 if to.is_empty() => "./".into(),
        0 => href(to),
        n => format!("{}{}", "../".repeat(n), encode(to)),
    }
}

/// A path as a relative URL: [`encode`]d, and `./` before it when its first
/// segment holds a `:`, which a browser would read as a scheme (`AB:CD/`
/// is scheme `ab`). Every relative URL para.site writes is made by this
/// (or by [`relative`], which uses it).
pub(crate) fn href(path: &str) -> String {
    match scheme(path) {
        true => format!("./{}", encode(path)),
        false => encode(path),
    }
}

/// Whether `url` has a scheme, as para.site reads one: a `:` in its first
/// segment (before any `/`, `?` or `#`). Wider than a browser's rule (a
/// letter, then letters, digits, `+-.`), and the rule [`href`] writes by.
pub(crate) fn scheme(url: &str) -> bool {
    let first = url.split(['/', '?', '#']).next().unwrap_or_default();
    first.contains(':')
}

/// A path with the characters a URL cannot hold raw percent-encoded: a
/// space, a control character, `"<>\^`{|}` (a page or a term named `a b`
/// is at `a%20b/`). `%`, `?` and `#` are kept, so a URL already encoded, or
/// with a query or a fragment, is written as it is.
pub(crate) fn encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' | '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}' => out += &format!("%{:02X}", c as u8),
            c if c.is_ascii_control() => out += &format!("%{:02X}", c as u8),
            c => out.push(c),
        }
    }
    out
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
        assert_eq!(
            local_page("a/b.md", "/c/d.md#sec:x"),
            Some(("c/d.md".into(), "#sec:x".into()))
        );
        assert_eq!(local_page("b.md", "../x.md"), None);
        assert_eq!(local_page("b.md", "//x.org/a.md"), None);
        assert_eq!(local_page("b.md", "https://x.org/a.md"), None);
        assert_eq!(local_page("b.md", "c.html"), None);
        assert_eq!(relative("a/b/", "c/"), "../../c/");
        assert_eq!(relative("", ""), "./");
        assert_eq!(relative("a/", ""), "../");
        assert_eq!(relative("404.html", ""), "./");
        assert_eq!(relative("/a/404.html", "c/"), "/a/c/");
        assert_eq!(relative("/404.html", ""), "/");
        // a first segment holding `:` is no scheme; a space is encoded
        assert_eq!(relative("", "AB:CD/"), "./AB:CD/");
        assert_eq!(relative("a/", "AB:CD/"), "../AB:CD/");
        assert_eq!(relative("", "a/b:c/"), "a/b:c/");
        assert_eq!(relative("t/", "t/a b/"), "../t/a%20b/");
        assert_eq!(href("x:y.html"), "./x:y.html");
        assert_eq!(href("a/?q=b:c#d:e"), "a/?q=b:c#d:e");
        assert_eq!(
            encode("a b/%20/\"<>`{|}^\\\u{7f}é"),
            "a%20b/%20/%22%3C%3E%60%7B%7C%7D%5E%5C%7Fé"
        );
    }

    #[test]
    fn places() {
        let c = |dir: &str, out: &str, listed| Collection {
            dir: dir.into(),
            out: out.into(),
            listed,
            profiles: vec![if out == "s" { "s" } else { "html" }.into()],
            ext: vec![".md".into(), ".ipynb".into()],
            exclude: vec!["x.md".into(), "y/".into()],
        };
        let mut cs = vec![c("", "", false), c("posts", "", true), c("pages", "p", false)];
        cs.push(c("src", "s", true));
        cs.push(Collection {
            ext: vec![".markdown".into()],
            ..c("posts", "slides", false)
        });
        let at = |path: &str| {
            let mut r = Record::default();
            place(&mut r, path, collection(&cs, path).unwrap(), |p| p == "s");
            (r.url, r.listed, r.category)
        };
        assert_eq!(at("posts/a/b.md"), ("a/b/".into(), true, "a".into()));
        assert_eq!(at("posts/b.md"), ("b/".into(), true, "".into()));
        assert_eq!(at("postscript.md"), ("postscript/".into(), false, "".into()));
        assert_eq!(at("pages/index.md"), ("p/".into(), false, "".into()));
        assert_eq!(at("404.md"), ("404.html".into(), false, "".into()));
        assert_eq!(at("pages/404.md"), ("p/404/".into(), false, "".into()));
        assert_eq!(at("posts/a/n.ipynb"), ("a/n/".into(), true, "a".into()));
        assert_eq!(at("posts/a/s.markdown"), ("slides/a/s/".into(), false, "".into()));
        assert_eq!(at("src/a/b.c.md"), ("s/a/b.c.html".into(), true, "a".into()));
        let mut r = Record {
            output_file: "intro".into(),
            ..Record::default()
        };
        place(&mut r, "src/a/10-intro.md", &cs[3], |p| p == "s");
        assert_eq!(r.url, "s/a/intro.html");
        r.output_file = "b.html".into();
        place(&mut r, "x/a.md", &cs[0], |_| false);
        assert_eq!(r.url, "x/b/");
        assert!(collection(&cs[1..], "posts/x.txt").is_none());
        assert!(collection(&cs[1..], "posts/x.md").is_none());
        assert!(collection(&cs[1..], "posts/y/a.md").is_none());
        assert!(collection(&cs[1..], "posts/xy.md").is_some());
        assert_eq!(page_dir("a/b.html"), "a/");
        assert_eq!(page_dir("a/b/"), "a/b/");
        assert_eq!(out_file("a/", "present.html"), "a/present.html");
        assert_eq!(out_file("404.html", "index.html"), "404.html");
        assert_eq!(out_of("a/b.html", "{stem}.pdf"), "a/b.pdf");
        assert_eq!(out_of("a/b.html", "{stem}-slides.html"), "a/b-slides.html");
        assert_eq!(out_of("a/b/", "present.html"), "a/b/present.html");
    }
}
