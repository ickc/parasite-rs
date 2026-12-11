//! The navigation: the bar's links and menus and the sidebars' trees, from
//! the config, resolved once a build (a link to a source is its page's, an
//! entry without text says that page's title, an `auto` entry is the pages
//! under a directory). What an `auto` entry fills is a file of its own
//! that a page names and fetches (the `para` theme's script): each sidebar
//! (`assets/sidebar.html`, `assets/sidebar-N.html` for the `N`th of
//! `[[sidebars]]`), and a menu of the bar holding an `auto` entry
//! (`assets/menu-N.html`, the `N`th such menu). So a page depends on which
//! sidebar it shows and on the bar as written, not on what a directory
//! holds; and, with `page-navigation`, on its previous and next in its
//! sidebar's order. The rest of the bar is on each page, relative to it,
//! its own entry current.

use std::collections::BTreeMap;

use panir::MetaValue;

use crate::config::{NavItem, Sidebar};
use crate::record::relative;

/// The pages: each source's URL and title (`""`: none), by its path.
pub(crate) type Pages<'a> = BTreeMap<&'a str, (&'a str, &'a str)>;

/// An entry, resolved: its link from the output's root (`local`) or a URL.
#[derive(Debug, Default)]
struct Item {
    text: String,
    href: Option<(String, bool)>,
    menu: Vec<Item>,
    /// A fetched menu's file, from the root (its entries are there).
    src: Option<String>,
}

/// A sidebar: its entries, and its pages in order (URL from the root,
/// text).
type Side = (Vec<Item>, Vec<(String, String)>);

/// A file a page fetches: its path from the root, its title, its entries.
pub(crate) type Fetched = (String, String, MetaValue);

/// The bar and the sidebars, resolved, and the bar's key (a site input:
/// every page shows it).
#[derive(Debug, Default)]
pub(crate) struct Nav {
    bar: Vec<Item>,
    /// The bar's fetched menus: each one's file (from the root), text and
    /// entries.
    menus: Vec<(String, String, Vec<Item>)>,
    /// The sidebars, each with its pages in order (URL from the root,
    /// text): `sidebar` (on the pages the others do not name; it may be
    /// empty), then `[[sidebars]]` (on the pages they name).
    sides: Vec<Side>,
    /// Previous and next links (`page-navigation`).
    near: bool,
    pub key: String,
}

impl Nav {
    /// `fetch`: the theme fetches files (`para`); the bar's fetched
    /// menus' files are named from it (`assets/menu-`).
    pub fn new(
        bar: &[NavItem],
        side: &[NavItem],
        sides: &[Sidebar],
        near: bool,
        fetch: Option<&str>,
        pages: &Pages,
    ) -> Nav {
        // a menu holding an `auto` entry, with a theme that fetches: a
        // file of its own, the bar keeping its text and the file's name
        let mut menus = Vec::new();
        let mut one = |i: &NavItem| match fetch {
            Some(prefix) if i.auto.is_none() && i.href.is_none() && filled(&i.menu) => {
                let mut item = item(i, pages);
                let file = format!("{prefix}{}.html", menus.len() + 1);
                menus.push((file.clone(), item.text.clone(), std::mem::take(&mut item.menu)));
                item.src = Some(file);
                vec![item]
            }
            _ => items(std::slice::from_ref(i), pages),
        };
        let bar: Vec<Item> = bar.iter().flat_map(&mut one).collect();
        let one = |list: &[NavItem]| {
            let items = items(list, pages);
            let mut order = Vec::new();
            self::pages(&items, &mut order);
            let order = order.into_iter().map(|(u, t)| (u.into(), t.into())).collect();
            (items, order)
        };
        let sides = std::iter::once(side)
            .chain(sides.iter().map(|s| &s.contents[..]))
            .map(one)
            .collect();
        let key = crate::key(&[format!("{bar:?}")]);
        Nav {
            bar,
            menus,
            sides,
            near,
            key,
        }
    }

    /// The sidebar of the page at `url`, by its index: the first of
    /// `[[sidebars]]` naming it, else `sidebar` if there is one.
    fn side(&self, url: &str) -> Option<usize> {
        let named = |s: &Side| s.1.iter().any(|o| o.0 == url);
        let i = self.sides.iter().skip(1).position(named).map_or(0, |i| i + 1);
        (!self.sides.get(i)?.0.is_empty()).then_some(i)
    }

    /// The previous and next pages of the page at `url` in its sidebar's
    /// order, with `page-navigation`: (URL from the root, text) each.
    fn near(&self, url: &str) -> [Option<&(String, String)>; 2] {
        let order = match self.side(url) {
            Some(i) if self.near => &self.sides[i].1[..],
            _ => &[],
        };
        let Some(i) = order.iter().position(|o| o.0 == url) else {
            return [None, None];
        };
        [i.checked_sub(1).and_then(|j| order.get(j)), order.get(i + 1)]
    }

    /// What the template is given on the page at `url`: `nav`, `sidebar`
    /// (its sidebar's file, relative to it), `prev` and `next`.
    pub fn meta(&self, url: &str) -> BTreeMap<String, MetaValue> {
        let mut m = BTreeMap::new();
        if !self.bar.is_empty() {
            m.insert("nav".into(), list(&self.bar, url, false, "menu"));
        }
        if let Some(i) = self.side(url) {
            m.insert("sidebar".into(), s(&relative(url, &file(i))));
        }
        for (name, near) in ["prev", "next"].into_iter().zip(self.near(url)) {
            if let Some((href, text)) = near {
                m.insert(
                    name.into(),
                    map([("href", s(&relative(url, href))), ("text", s(text))]),
                );
            }
        }
        m
    }

    /// What of the navigation the page at `url` depends on beyond the
    /// bar: which sidebar it shows, and its previous and next.
    pub fn key_of(&self, url: &str) -> String {
        format!("{:?}{:?}", self.side(url), self.near(url))
    }

    /// Each sidebar's file, and its entries for the template from there
    /// (none current: the page's script marks its own), its sections open.
    pub fn sidebars(&self) -> Vec<Fetched> {
        let shown = self.sides.iter().enumerate().filter(|s| !s.1.0.is_empty());
        let one = |(i, s): (usize, &Side)| (file(i), "Pages".into(), list(&s.0, &file(i), true, "menu"));
        shown.map(one).collect()
    }

    /// Each fetched menu of the bar's file, as the sidebars' (its sections
    /// closed, as in the bar).
    pub fn menus(&self) -> Vec<Fetched> {
        let one = |(f, t, items): &(String, String, Vec<Item>)| {
            (f.clone(), t.clone(), list(items, f, false, "menu"))
        };
        self.menus.iter().map(one).collect()
    }

    /// How deep its deepest list of entries is (1: entries with no
    /// sections), in the bar, its fetched menus and the sidebars.
    pub fn depth(&self) -> usize {
        let menus = self.menus.iter().map(|m| &m.2);
        let sides = self.sides.iter().map(|s| &s.0);
        std::iter::once(&self.bar)
            .chain(menus)
            .chain(sides)
            .map(|l| depth(l))
            .max()
            .unwrap_or(0)
    }

    /// The first page of the sidebar on every page, else of the first
    /// sidebar, from the root.
    pub fn first(&self) -> Option<&str> {
        self.sides.iter().find_map(|s| s.1.first()).map(|o| o.0.as_str())
    }
}

/// The file of the sidebar of index `i`: `sidebar`'s, else the `i`th of
/// `[[sidebars]]`.
fn file(i: usize) -> String {
    match i {
        0 => "assets/sidebar.html".into(),
        i => format!("assets/sidebar-{i}.html"),
    }
}

/// Whether entries hold an `auto` entry, at any depth.
fn filled(list: &[NavItem]) -> bool {
    list.iter().any(|i| i.auto.is_some() || filled(&i.menu))
}

fn items(list: &[NavItem], pages: &Pages) -> Vec<Item> {
    let one = |i: &NavItem| match &i.auto {
        Some(dir) => auto(dir.trim_matches('/'), pages),
        None => vec![item(i, pages)],
    };
    list.iter().flat_map(one).collect()
}

fn item(i: &NavItem, pages: &Pages) -> Item {
    let menu = items(&i.menu, pages);
    let mut text = i.text.clone();
    let href = match i.href.as_deref() {
        None => None,
        Some(href) if crate::record::scheme(href) || href.starts_with(['/', '#']) => {
            Some((href.into(), false))
        }
        Some(href) => {
            let (path, fragment) = href.split_at(href.find('#').unwrap_or(href.len()));
            let path = path.trim_start_matches("./");
            match pages.get(path) {
                Some((url, title)) => {
                    if text.is_empty() {
                        text = if title.is_empty() { path } else { title }.into();
                    }
                    Some((format!("{url}{fragment}"), true))
                }
                None => Some((href.into(), true)),
            }
        }
    };
    Item {
        text,
        href,
        menu,
        src: None,
    }
}

/// Quarto's `auto`: the pages under `dir` (`""`: all) as a tree, a
/// directory a section linking to its `index` page if it has one (the
/// root's is left out); in each, pages then sections, by name in upper
/// case, a section with an index by `index` (Quarto's order). An entry is
/// called by its page's title, else by its name.
fn auto(dir: &str, pages: &Pages) -> Vec<Item> {
    #[derive(Default)]
    struct Tree<'a> {
        pages: Vec<(&'a str, (&'a str, &'a str))>,
        dirs: BTreeMap<&'a str, Tree<'a>>,
    }
    let stem = |n: &str| n.rsplit_once('.').map_or(n, |s| s.0).to_string();
    let page = |n: &str, (url, title): (&str, &str)| Item {
        text: if title.is_empty() {
            name(&stem(n))
        } else {
            title.into()
        },
        href: Some((url.into(), true)),
        ..Item::default()
    };
    fn entries(t: &Tree, page: &dyn Fn(&str, (&str, &str)) -> Item) -> Vec<Item> {
        let index = |n: &&str| n.rsplit_once('.').is_some_and(|s| s.0 == "index");
        let mut out = Vec::new();
        for (n, p) in t.pages.iter().filter(|p| !index(&p.0)) {
            let stem = n.rsplit_once('.').map_or(*n, |s| s.0);
            out.push((false, stem.to_uppercase(), page(n, *p)));
        }
        for (n, sub) in &t.dirs {
            let menu = entries(sub, page);
            let (key, mut item) = match sub.pages.iter().find(|p| index(&p.0)) {
                Some((i, p)) => ("INDEX".into(), page(i, *p)),
                None => (
                    n.to_uppercase(),
                    Item {
                        text: name(n),
                        ..Item::default()
                    },
                ),
            };
            let section = !menu.is_empty() || item.href.is_none();
            item.menu = menu;
            out.push((section, key, item));
        }
        out.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        out.into_iter().map(|e| e.2).collect()
    }
    let mut tree = Tree::default();
    for (path, p) in pages {
        let Some(rel) = (match dir {
            "" => Some(*path),
            d => path.strip_prefix(d).and_then(|r| r.strip_prefix('/')),
        }) else {
            continue;
        };
        let (dirs, file) = rel.rsplit_once('/').unwrap_or(("", rel));
        let mut node = &mut tree;
        for d in dirs.split('/').filter(|d| !d.is_empty()) {
            node = node.dirs.entry(d).or_default();
        }
        node.pages.push((file, *p));
    }
    entries(&tree, &page)
}

/// A title from a file's or directory's name, as Quarto makes one:
/// `1-intro_call` is `1 Intro Call`, the small words of a title in lower
/// case but the first and the last; a name with a space is kept.
fn name(n: &str) -> String {
    const SMALL: [&str; 18] = [
        "a", "an", "the", "for", "and", "nor", "but", "or", "yet", "so", "with", "at", "by", "to", "in",
        "from", "of", "on",
    ];
    if n.contains(' ') {
        return n.into();
    }
    let words: Vec<&str> = n.split(['-', '_']).filter(|w| !w.is_empty()).collect();
    let word = |(i, w): (usize, &&str)| match i == 0 || i + 1 == words.len() || !SMALL.contains(w) {
        true => {
            let mut c = w.chars();
            c.next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .chain(c)
                .collect()
        }
        false => w.to_string(),
    };
    words.iter().enumerate().map(word).collect::<Vec<_>>().join(" ")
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

/// The entries `items` for the template, their own entries under `key`:
/// `menu`, and in those `items`, and so on by turns (pandoc's templates,
/// iterating `it.menu`, set the entry's own `menu` to the entry: so the
/// theme's partials, `item.html` and `item2.html`, take turns; one a level:
/// `nav_levels`).
fn list(items: &[Item], url: &str, open: bool, key: &str) -> MetaValue {
    let next = if key == "menu" { "items" } else { "menu" };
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
        if let Some(src) = &i.src {
            m.insert("src".into(), s(&relative(url, src)));
        }
        if !i.menu.is_empty() {
            m.insert(key.into(), list(&i.menu, url, open, next));
            m.insert("open".into(), MetaValue::MetaBool(open));
        }
        MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), v)).collect())
    };
    MetaValue::MetaList(items.iter().map(one).collect())
}

/// How deep `items` go: 0 for none, 1 for entries without sections.
fn depth(items: &[Item]) -> usize {
    items.iter().map(|i| 1 + depth(&i.menu)).max().unwrap_or(0)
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
        let pages = Pages::from([("a.md", ("a.html", "A")), ("b/c.md", ("b/c.html", "C!"))]);
        let nav = Nav::new(&[], &side, &[], true, None, &pages);
        let m = nav.meta("b/c.html");
        let text = |k: &str| m.get(k).map(panir::stringify);
        assert_eq!(text("prev").as_deref(), Some("../a.htmlA"));
        assert_eq!(text("next"), None);
        assert_eq!(text("sidebar").as_deref(), Some("../assets/sidebar.html"));
        // without `page-navigation`, none
        let off = Nav::new(&[], &side, &[], false, None, &pages);
        assert_eq!(off.meta("b/c.html").get("prev"), None);
        assert_ne!(off.key_of("b/c.html"), nav.key_of("b/c.html"));
        // the sidebar's own file: its links from there, none current
        let sides = nav.sidebars();
        assert_eq!(sides.len(), 1);
        assert_eq!(sides[0].0, "assets/sidebar.html");
        let MetaValue::MetaList(l) = &sides[0].2 else {
            panic!()
        };
        assert_eq!(panir::stringify(&l[0]), "false../a.htmlA");
        assert_eq!(panir::stringify(&l[1]), "false../b/c.htmlCtrue---HtrueS");
        assert_eq!(panir::stringify(&l[2]), "https://x.orgX");
    }

    /// `auto`: pages, then sections; a directory's index its section's
    /// link; the root's index left out; a name for a page without a title.
    #[test]
    fn auto_as_quarto() {
        let pages = Pages::from([
            ("index.md", ("index.html", "Home")),
            ("CONTEXT.md", ("CONTEXT.html", "")),
            ("b-of-the-c.md", ("b-of-the-c.html", "")),
            ("notes/x.md", ("notes/x.html", "X")),
            ("notes/1-intro_call/y.md", ("notes/1-intro_call/y.html", "Y")),
            ("p/index.md", ("p/index.html", "P")),
            ("p/z.md", ("p/z.html", "Z")),
            ("q/index.md", ("q/index.html", "Q")),
        ]);
        let side: Vec<NavItem> = vec![toml::from_str("auto = \"\"").unwrap()];
        let nav = Nav::new(&[], &side, &[], false, None, &pages);
        let text = |items: &[Item]| items.iter().map(|i| i.text.clone()).collect::<Vec<_>>();
        let items = &nav.sides[0].0;
        assert_eq!(text(items), ["B of the C", "CONTEXT", "Q", "P", "Notes"]);
        assert_eq!(items[3].href, Some(("p/index.html".into(), true)));
        assert_eq!(text(&items[3].menu), ["Z"]);
        assert_eq!(text(&items[4].menu), ["X", "1 Intro Call"]);
        assert_eq!(nav.first(), Some("b-of-the-c.html"));
        let side: Vec<NavItem> = vec![toml::from_str("auto = \"p\"").unwrap()];
        assert_eq!(
            text(&Nav::new(&[], &side, &[], false, None, &pages).sides[0].0),
            ["Z"]
        );
    }
}
