//! The post graph: `graph.json` in paragraphic's format (version 1), from
//! the records alone, as the Python build made it from its records: the
//! posts are the nodes, a post's links to another (to any of its outputs)
//! the edges, counted; its tags its categories; its citations and
//! external links the sources two posts can share.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use panir::MetaValue;

use crate::Record;
use crate::config::Graph;
use crate::media::{decode, local};
use crate::record::{local_page, page_dir};

/// A page as the graph sees it: its source, its record, its outputs'
/// files (the first is its node's id), and the entries of the
/// bibliography it cites from (its own, else the site's) with the URLs
/// each names.
pub(crate) struct Page<'a> {
    pub path: &'a str,
    pub record: &'a Record,
    pub outs: Vec<String>,
    pub references: &'a BTreeMap<String, Vec<String>>,
    /// What its listings link to (paragraphic counted a listing's links
    /// as the page's): pages by their sources, and URLs.
    pub listed: Vec<String>,
}

#[derive(Serialize)]
struct Json<'a> {
    version: u8,
    groups: Vec<String>,
    colours: usize,
    nodes: Vec<Node<'a>>,
    links: Vec<Link<'a>>,
}

#[derive(Serialize)]
struct Node<'a> {
    id: &'a str,
    title: String,
    date: &'a str,
    categories: Vec<String>,
    citations: Vec<String>,
    external: Vec<String>,
    sources: Vec<String>,
}

#[derive(Serialize)]
struct Link<'a> {
    source: &'a str,
    target: &'a str,
    count: usize,
}

/// `graph.json` of the posts among `pages` (or every page); `site` is the
/// site's URL (a link to it is a link into the site); an external link to
/// a URL a bibliography's entry names is that work.
pub(crate) fn graph(pages: &[Page], config: &Graph, site: &str) -> Vec<u8> {
    let site = match site {
        "" => String::new(),
        s => format!("{}/", s.trim_end_matches('/')),
    };
    // the posts, or with `directories` or `categories` every page; never
    // one `exclude` names
    let all = config.directories > 0 || config.categories.is_some();
    let shown = |p: &&Page| (all || p.record.listed) && !config.exclude.contains(&p.outs[0]);
    let mut nodes: Vec<&Page> = pages.iter().filter(shown).collect();
    nodes.sort_by(|a, b| a.outs[0].cmp(&b.outs[0]));
    // every output of a node stands for it; so does its source
    let mut alias: BTreeMap<&str, &str> = BTreeMap::new();
    for n in &nodes {
        alias.insert(n.path, &n.outs[0]);
        for o in &n.outs {
            alias.entry(o).or_insert(&n.outs[0]);
        }
    }
    let mut work: BTreeMap<String, &str> = BTreeMap::new();
    for (k, urls) in nodes.iter().flat_map(|n| n.references) {
        for u in urls.iter().filter_map(|u| external(u, &site)) {
            work.entry(u).or_insert(k);
        }
    }
    // every page by its file, for a directory's index page
    let by_file: BTreeMap<&str, &Page> = pages.iter().map(|p| (p.outs[0].as_str(), p)).collect();
    let mut counts: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    let mut json = Json {
        version: 1,
        groups: vec![],
        colours: config.colours,
        nodes: vec![],
        links: vec![],
    };
    for n in &nodes {
        let id = n.outs[0].as_str();
        let r = n.record;
        // a listed page, by its source
        let sources = n.listed.iter().filter_map(|s| alias.get(s.as_str()));
        for &q in sources.filter(|q| **q != id) {
            *counts.entry((id, q)).or_default() += 1;
        }
        for url in &r.urls {
            let target = match local_page(n.path, url) {
                Some((source, _)) => Some(source),
                None => resolve(id, url, &site),
            };
            if let Some(&q) = target.as_deref().and_then(|t| alias.get(t))
                && q != id
            {
                *counts.entry((id, q)).or_default() += 1;
            }
        }
        // its tags, its categories, or its directory `directories` deep
        let categories = match (all, &config.categories) {
            (false, _) => r.tags.clone(),
            (true, Some(field)) => match r.meta.get(field) {
                Some(MetaValue::MetaList(l)) => l.iter().map(panir::stringify).collect(),
                Some(v) => vec![panir::stringify(v)],
                None => vec![],
            },
            (true, None) => {
                // the folder its source is in, as the output has it (a
                // page `a/b.md` at `a/b/` is in `a`; `a/index.md` too)
                let mut dirs: Vec<&str> = page_dir(id).split('/').filter(|d| !d.is_empty()).collect();
                let stem = n.path.rsplit('/').next().unwrap_or_default();
                let index = stem.split('.').next() == Some("index");
                if !index && id.ends_with("/index.html") {
                    dirs.pop();
                }
                let dir = dirs[..dirs.len().min(config.directories)].join("/");
                // named by its index page's title, else by itself
                let index = format!("{dir}/index.html");
                let named = by_file.get(index.as_str());
                let named = named.map(|p| title(p.record, "", config.title.as_deref()));
                match named.filter(|t| !t.is_empty()) {
                    _ if dir.is_empty() => vec![],
                    Some(t) => vec![t],
                    None => vec![dir],
                }
            }
        };
        for t in categories.iter().filter(|t| !config.uncoloured.contains(t)) {
            *groups.entry(t.clone()).or_default() += 1;
        }
        let urls = r.urls.iter().chain(&n.listed);
        let external: BTreeSet<String> = urls.filter_map(|u| external(u, &site)).collect();
        // what the bibliography has of what it cites: what citeproc lists
        let all = r.cites.iter().any(|c| c == "*");
        let cited: Vec<String> = (n.references.keys())
            .filter(|k| all || r.cites.binary_search(k).is_ok())
            .cloned()
            .collect();
        let works = external.iter().map(|u| match work.get(u) {
            Some(k) => format!("cite:{k}"),
            None => format!("url:{u}"),
        });
        let sources: BTreeSet<String> = cited.iter().map(|c| format!("cite:{c}")).chain(works).collect();
        json.nodes.push(Node {
            id,
            title: title(r, id, config.title.as_deref()),
            date: &r.date,
            categories,
            citations: cited,
            external: external.into_iter().collect(),
            sources: sources.into_iter().collect(),
        });
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    json.groups = groups.into_iter().map(|g| g.0).collect();
    json.links = counts
        .into_iter()
        .map(|((source, target), count)| Link {
            source,
            target,
            count,
        })
        .collect();
    let mut out = Vec::new();
    let pretty = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, pretty);
    json.serialize(&mut ser).expect("JSON of strings and numbers");
    out.push(b'\n');
    out
}

/// A node's title: the page's field `[graph] title` names, else its
/// title, else its file.
fn title(r: &Record, id: &str, field: Option<&str>) -> String {
    match field.and_then(|f| r.meta.get(f)).map(panir::stringify) {
        Some(t) if !t.is_empty() => t,
        _ if r.title.is_empty() => id.into(),
        _ => r.title.clone(),
    }
}

/// The output file a link on the page `page` (an output file) leads to,
/// if it stays in the site: `a/` is `a/index.html`.
fn resolve(page: &str, url: &str, site: &str) -> Option<String> {
    let url = url.trim();
    let url = match url.strip_prefix(site).filter(|_| !site.is_empty()) {
        Some(rest) => format!("/{rest}"),
        None => url.to_string(),
    };
    let path = local(&url)?;
    let mut parts: Vec<&str> = match path.starts_with('/') {
        true => vec![],
        false => page_dir(page).split('/').filter(|p| !p.is_empty()).collect(),
    };
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    let dir = matches!(path.rsplit('/').next(), Some("" | "." | "..")) || parts.is_empty();
    let mut out = decode(&parts.join("/"));
    if dir {
        out = match out.is_empty() {
            true => "index.html".into(),
            false => format!("{out}/index.html"),
        };
    }
    Some(out)
}

/// An http(s) link off the site, its scheme and host in lower case,
/// without its fragment.
fn external(url: &str, site: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let rest = rest.split('#').next().unwrap_or_default();
    let (host, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    if host.is_empty() {
        return None;
    }
    let out = format!("{scheme}://{}{tail}", host.to_ascii_lowercase());
    (site.is_empty() || !format!("{out}/").starts_with(site)).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With `categories`, every page a node coloured by its categories,
    /// but those `exclude` names; a listing's pages are its links, its
    /// items' URLs its external links; a page's own bibliography its
    /// citations.
    #[test]
    fn categories_and_listings() {
        let config: Graph = toml::from_str("categories = \"categories\"\nexclude = [\"404.html\"]").unwrap();
        let text = |c: &&str| MetaValue::MetaString(c.to_string().into());
        let record = |categories: &[&str]| Record {
            meta: BTreeMap::from([(
                "categories".to_string(),
                MetaValue::MetaList(categories.iter().map(text).collect()),
            )]),
            cites: vec!["k".into()],
            ..Record::default()
        };
        let (a, b, gone) = (record(&["x"]), record(&["x", "y"]), record(&[]));
        let refs = BTreeMap::from([("k".to_string(), vec![])]);
        let none = BTreeMap::new();
        let page = |path, record, out: &str, references, listed: &[&str]| Page {
            path,
            record,
            outs: vec![out.into()],
            references,
            listed: listed.iter().map(|l| l.to_string()).collect(),
        };
        let pages = [
            page("a.md", &a, "a.html", &none, &["b.md", "https://w.org/"]),
            page("b.md", &b, "b.html", &refs, &[]),
            page("404.md", &gone, "404.html", &none, &[]),
        ];
        let json: serde_json::Value = serde_json::from_slice(&graph(&pages, &config, "")).unwrap();
        assert_eq!(json["groups"], serde_json::json!(["x", "y"]));
        assert_eq!(json["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(
            json["links"],
            serde_json::json!([{"source": "a.html", "target": "b.html", "count": 1}])
        );
        assert_eq!(
            json["nodes"][0]["external"],
            serde_json::json!(["https://w.org/"])
        );
        assert_eq!(json["nodes"][1]["citations"], serde_json::json!(["k"]));
        assert_eq!(json["nodes"][0]["citations"], serde_json::json!([]));
    }

    /// With `directories`, a page's group is its directory, named by the
    /// title of the directory's index page if it has one, else by itself.
    #[test]
    fn a_directory_is_named_by_its_index() {
        let config: Graph = toml::from_str("directories = 2").unwrap();
        let titled = |t: &str| Record {
            title: t.into(),
            ..Record::default()
        };
        let (guide, a, x, top) = (titled("The guide"), titled("A"), titled("X"), titled(""));
        let none = BTreeMap::new();
        let page = |path, record, out: &str| Page {
            path,
            record,
            outs: vec![out.into()],
            references: &none,
            listed: vec![],
        };
        let pages = [
            page("guide/index.md", &guide, "guide/index.html"),
            page("guide/a.md", &a, "guide/a/index.html"),
            page("docs/reading/x.md", &x, "docs/reading/x/index.html"),
            page("top.md", &top, "top.html"),
        ];
        let json: serde_json::Value = serde_json::from_slice(&graph(&pages, &config, "")).unwrap();
        let groups = |i: usize| json["nodes"][i]["categories"].clone();
        assert_eq!(json["groups"], serde_json::json!(["The guide", "docs/reading"]));
        assert_eq!(groups(0), serde_json::json!(["docs/reading"]));
        assert_eq!(groups(1), serde_json::json!(["The guide"]));
        assert_eq!(groups(2), serde_json::json!(["The guide"]));
        assert_eq!(groups(3), serde_json::json!([]));
    }

    #[test]
    fn links() {
        let site = "https://x.org/blog/";
        let at = |url| resolve("a/b/index.html", url, site);
        assert_eq!(at("../c/").as_deref(), Some("a/c/index.html"));
        assert_eq!(at("../../").as_deref(), Some("index.html"));
        assert_eq!(at("/d/e.html#x").as_deref(), Some("d/e.html"));
        assert_eq!(at("https://x.org/blog/f/").as_deref(), Some("f/index.html"));
        assert_eq!(at("https://y.org/"), None);
        assert_eq!(at("#top"), None);
        assert_eq!(
            external("HTTPS://Y.org/A#b", site).as_deref(),
            Some("https://y.org/A")
        );
        assert_eq!(external("https://x.org/blog/f/", site), None);
        assert_eq!(external("mailto:a@b", site), None);
    }
}
