//! Media by reference: the local files a page names (its images, its
//! links, raw HTML's `src` and `href`), found when it is read.

use std::collections::BTreeMap;
use std::path::Path;

use panir::{Block, Inline, Visit, VisitMut};

use crate::files::confined;
use crate::{Document, Result, Trust};

/// A directory of the site in the output: its path in the site, in the
/// output, and whether its files are copied by reference (`[media]`)
/// rather than whole (`[files]`).
pub(crate) type Dir<'a> = (&'a str, &'a str, bool);

/// The files `doc`, read from `source`, names (DESIGN, "Media"), its
/// front matter's `image` (a preview) among them: as
/// written → (where in the output, the site's file copied there by
/// reference or `""`). A URL (percent-decoded) is resolved from the
/// source's directory, else from the site's root, else from the page's
/// directory in the output, `page` (`/x`: from the root only). A file in a
/// directory of `dirs` is at its place there; a file named by its place
/// in the output of a `[media]` directory is found in that directory; an
/// image elsewhere is given to `own` (its bytes and extension), whose
/// name for it replaces its URL. Untrusted, a file is read inside the
/// site only.
pub(crate) fn find(
    doc: &mut Document,
    source: &str,
    page: &str,
    root: &Path,
    trust: Trust,
    dirs: &[Dir],
    mut own: impl FnMut(Vec<u8>, &str) -> Result<String>,
) -> Result<BTreeMap<String, (String, String)>> {
    let is_file = |p: &str| confined(root, &root.join(p), trust).is_ok_and(|p| p.is_file());
    let mut files = BTreeMap::new();
    let mut renamed = BTreeMap::new();
    let preview = doc.meta.get("image").map(|i| (panir::stringify(i), false));
    for (url, image) in named(doc).into_iter().chain(preview) {
        let Some(path) = local(&url).map(decode) else {
            continue;
        };
        if crate::record::names_page(&path) || files.contains_key(&url) || renamed.contains_key(&url) {
            continue;
        }
        let candidates = match path.strip_prefix('/') {
            Some(p) => vec![normal("", p)],
            None => vec![
                normal(source.rsplit_once('/').map_or("", |s| s.0), &path),
                normal("", &path),
                normal(page, &path),
            ],
        };
        'found: for c in candidates.into_iter().flatten() {
            for &(dir, out, by_ref) in dirs {
                if let Some(rest) = under(&c, dir)
                    && is_file(&c)
                {
                    let src = if by_ref { c.clone() } else { String::new() };
                    files.insert(url.clone(), (join(out, rest), src));
                    break 'found;
                }
                if let Some(rest) = under(&c, out).filter(|_| by_ref)
                    && is_file(&join(dir, rest))
                {
                    files.insert(url.clone(), (c.clone(), join(dir, rest)));
                    break 'found;
                }
            }
            if image && is_file(&c) {
                let real = confined(root, &root.join(&c), trust)?;
                let bytes = std::fs::read(&real).map_err(crate::files::io(&real))?;
                let name = c.rsplit('/').next().unwrap_or_default();
                let ext = name.rsplit_once('.').map_or("", |e| e.1).to_string();
                renamed.insert(url.clone(), own(bytes, &ext)?);
                break 'found;
            }
        }
    }
    if !renamed.is_empty() {
        rename(doc, &renamed);
    }
    Ok(files)
}

/// The URLs `doc` names, as written, and whether each is an image's.
pub(crate) fn named(doc: &Document) -> Vec<(String, bool)> {
    let mut named = Named(Vec::new());
    named.visit_pandoc(doc);
    named.0
}

/// Each image of `doc` whose URL is a key of `names` given its value, and
/// each link to it (a gallery's picture linking to itself).
pub(crate) fn rename(doc: &mut Document, names: &BTreeMap<String, String>) {
    struct Rename<'a>(&'a BTreeMap<String, String>);
    impl VisitMut for Rename<'_> {
        fn visit_inline(&mut self, x: &mut Inline) {
            let url = match x {
                Inline::Image(i) => Some(&mut i.target.url),
                Inline::Link(l) => Some(&mut l.target.url),
                _ => None,
            };
            if let Some(url) = url
                && let Some(n) = self.0.get(url.as_str())
            {
                *url = n.as_str().into();
            }
            panir::walk_inline(self, x);
        }
    }
    Rename(names).visit_pandoc(doc);
}

struct Named(Vec<(String, bool)>);

impl Visit for Named {
    fn visit_inline(&mut self, x: &Inline) {
        match x {
            Inline::Image(i) => self.0.push((i.target.url.to_string(), true)),
            Inline::Link(l) => self.0.push((l.target.url.to_string(), false)),
            Inline::RawInline(r) if r.format == "html" => self.raw(&r.text),
            _ => {}
        }
        panir::walk_inline_ref(self, x);
    }

    fn visit_block(&mut self, x: &Block) {
        if let Block::RawBlock(r) = x
            && r.format == "html"
        {
            self.raw(&r.text);
        }
        panir::walk_block_ref(self, x);
    }
}

impl Named {
    /// Raw HTML's `src="…"` (an image's, a video's) and `href="…"`.
    fn raw(&mut self, html: &str) {
        for (attr, image) in [(" src=\"", true), (" href=\"", false)] {
            for (i, _) in html.match_indices(attr) {
                let value = &html[i + attr.len()..];
                if let Some(end) = value.find('"') {
                    self.0.push((value[..end].to_string(), image));
                }
            }
        }
    }
}

/// The path of a local URL: no scheme, no host, not a fragment alone;
/// without its query and fragment.
pub(crate) fn local(url: &str) -> Option<&str> {
    let path = url.split(['#', '?']).next().unwrap_or_default();
    let scheme = path.find(':').is_some_and(|i| !path[..i].contains('/'));
    (!path.is_empty() && !scheme && !path.starts_with("//")).then_some(path)
}

/// `%XX` decoded (as pandoc's reader encodes `>` in `a->b.svg`).
pub(crate) fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(x)) => {
                out.push(x);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.into())
}

/// `path` from the directory `dir` (both from the site's root), `.` and
/// `..` resolved; none if it leaves the root.
pub(crate) fn normal(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            c => parts.push(c),
        }
    }
    Some(parts.join("/"))
}

/// The rest of `path` below the directory `dir` (`""`: the root).
fn under<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    match dir {
        "" => Some(path),
        d => path.strip_prefix(d)?.strip_prefix('/'),
    }
}

fn join(dir: &str, rest: &str) -> String {
    match dir {
        "" => rest.into(),
        d => format!("{d}/{rest}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(local("../media/a.png#x"), Some("../media/a.png"));
        assert_eq!(local("/img/a.jpg"), Some("/img/a.jpg"));
        for not in ["https://x.org/a.png", "#sec", "//x.org/a", "mailto:a@b", ""] {
            assert_eq!(local(not), None, "{not}");
        }
        assert_eq!(
            normal("posts/a", "../../media/x.png").as_deref(),
            Some("media/x.png")
        );
        assert_eq!(normal("posts", "../../x.png"), None);
        assert_eq!(under("media/a/b.png", "media"), Some("a/b.png"));
        assert_eq!(under("media_html/a", "media"), None);
        assert_eq!(decode("a-%3Eb%C3%B7.svg%"), "a->b÷.svg%");
        let mut n = Named(vec![]);
        n.raw(r#"<video data-src="no" src="media/v.mp4"></video><a href="m.html">"#);
        assert_eq!(n.0, [("media/v.mp4".into(), true), ("m.html".into(), false)]);
    }
}
