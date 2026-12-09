//! The navigation: the bar's links and menus and the sidebar's tree, from
//! the config, resolved once a build (a link to a source is its page's, an
//! entry without text says that page's title); on each page, relative to
//! it, with its own entry current and, from the sidebar's order, its
//! previous and next.

use std::collections::BTreeMap;

use panir::MetaValue;

use crate::config::NavItem;
use crate::record::relative;

/// An entry, resolved: its link from the output's root (`local`) or a URL.
#[derive(Debug, Default)]
struct Item {
    text: String,
    href: Option<(String, bool)>,
    menu: Vec<Item>,
}

/// The bar and the sidebar, resolved, and their key (a site input: every
/// page shows them).
#[derive(Debug, Default)]
pub(crate) struct Nav {
    bar: Vec<Item>,
    side: Vec<Item>,
    pub key: String,
}

impl Nav {
    /// `page` gives a source's URL and title, if it is one.
    pub fn new<'a>(
        bar: &[NavItem],
        side: &[NavItem],
        page: impl Fn(&str) -> Option<(&'a str, &'a str)>,
    ) -> Nav {
        let resolve = |items: &[NavItem]| items.iter().map(|i| item(i, &page)).collect();
        let (bar, side) = (resolve(bar), resolve(side));
        let key = crate::key(&[format!("{bar:?}{side:?}")]);
        Nav { bar, side, key }
    }

    /// What the template is given on the page at `url`: `nav`, `sidebar`,
    /// `prev` and `next`.
    pub fn meta(&self, url: &str) -> BTreeMap<String, MetaValue> {
        let mut m = BTreeMap::new();
        for (name, items, open) in [("nav", &self.bar, false), ("sidebar", &self.side, true)] {
            if !items.is_empty() {
                m.insert(name.into(), list(items, url, open));
            }
        }
        let mut order = Vec::new();
        pages(&self.side, &mut order);
        if let Some(i) = order.iter().position(|o| o.0 == url) {
            let near = [("prev", i.checked_sub(1)), ("next", Some(i + 1))];
            for (name, (href, text)) in near.into_iter().filter_map(|(n, j)| Some((n, order.get(j?)?))) {
                m.insert(
                    name.into(),
                    map([("href", s(&relative(url, href))), ("text", s(text))]),
                );
            }
        }
        m
    }
}

fn item<'a>(i: &NavItem, page: &impl Fn(&str) -> Option<(&'a str, &'a str)>) -> Item {
    let menu = i.menu.iter().map(|m| item(m, page)).collect();
    let mut text = i.text.clone();
    let href = match i.href.as_deref() {
        None => None,
        Some(href) if href.contains(':') || href.starts_with(['/', '#']) => Some((href.into(), false)),
        Some(href) => {
            let (path, fragment) = href.split_at(href.find('#').unwrap_or(href.len()));
            let path = path.trim_start_matches("./");
            match page(path) {
                Some((url, title)) => {
                    if text.is_empty() {
                        text = title.into();
                    }
                    Some((format!("{url}{fragment}"), true))
                }
                None => Some((href.into(), true)),
            }
        }
    };
    Item { text, href, menu }
}

/// The sidebar's pages, in order: (URL from the root, text).
fn pages<'a>(items: &'a [Item], out: &mut Vec<(&'a str, &'a str)>) {
    for i in items {
        if let Some((href, true)) = &i.href
            && !href.contains('#')
        {
            out.push((href, &i.text));
        }
        pages(&i.menu, out);
    }
}

fn list(items: &[Item], url: &str, open: bool) -> MetaValue {
    let one = |i: &Item| {
        let mut m = BTreeMap::from([("text".to_string(), s(&i.text))]);
        match &i.href {
            Some((href, true)) => {
                m.insert("href".into(), s(&relative(url, href)));
                m.insert("current".into(), MetaValue::MetaBool(href == url));
            }
            Some((href, false)) => drop(m.insert("href".into(), s(href))),
            None if i.text == "---" => drop(m.insert("separator".into(), MetaValue::MetaBool(true))),
            None => {}
        }
        if !i.menu.is_empty() {
            m.insert("menu".into(), list(&i.menu, url, open));
            m.insert("open".into(), MetaValue::MetaBool(open));
        }
        MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), v)).collect())
    };
    MetaValue::MetaList(items.iter().map(one).collect())
}

fn map<const N: usize>(fields: [(&str, MetaValue); N]) -> MetaValue {
    MetaValue::MetaMap(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

fn s(x: &str) -> MetaValue {
    MetaValue::MetaString(x.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_and_placed() {
        let side: Vec<NavItem> = toml::from_str::<toml::Table>(
            r#"x = [{ href = "a.md" }, { text = "S", menu = [{ href = "b/c.md", text = "C" }, { text = "---" }, { text = "H" }] }, { href = "https://x.org", text = "X" }]"#,
        )
        .unwrap()["x"]
            .clone()
            .try_into()
            .unwrap();
        let page = |p: &str| match p {
            "a.md" => Some(("a.html", "A")),
            "b/c.md" => Some(("b/c.html", "C!")),
            _ => None,
        };
        let nav = Nav::new(&[], &side, page);
        let m = nav.meta("b/c.html");
        let text = |k: &str| m.get(k).map(panir::stringify);
        assert_eq!(text("prev").as_deref(), Some("../a.htmlA"));
        assert_eq!(text("next"), None);
        let MetaValue::MetaList(l) = &m["sidebar"] else {
            panic!()
        };
        assert_eq!(panir::stringify(&l[0]), "false../a.htmlA");
        assert_eq!(panir::stringify(&l[1]), "true../b/c.htmlCtrue---HtrueS");
        assert_eq!(panir::stringify(&l[2]), "https://x.orgX");
    }
}
