//! A listing in a page (Quarto's `listing` in its front matter): the
//! pages its `contents` name, from their records, as a list or a table,
//! put in the div of its `id` or after the page's content (DESIGN,
//! "Listings in a page").

use panir::{
    Alignment, Attr, Block, Caption, Cell, ColSpec, ColWidth, Div, Inline, Link, MetaValue, Row, Span, Table,
    TableBody, TableFoot, TableHead, Target,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

use crate::record::{Record, relative};

/// A listing, as its page's front matter asks for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// The div it fills (`""`: it follows the page's content).
    pub id: String,
    /// Globs from the page's directory (`*` within a name, `**` any
    /// directories; a name alone at any depth below it, but at the root);
    /// none: every page below it.
    pub contents: Vec<String>,
    /// A table of `fields` (Quarto's `type: table`), else a list of
    /// titles, dates, subtitles and descriptions (any other type).
    pub table: bool,
    /// What it is sorted by, in order, each descending or not (`"date
    /// desc"`); none: the date, newest first, then the title.
    pub sort: Vec<(String, bool)>,
    /// `sort: false`: in the order of `contents` (a page by the first it
    /// matches), as Quarto lists them.
    #[serde(default)]
    pub unsorted: bool,
    /// A table's columns (default: the title, the date, the description).
    pub fields: Vec<String>,
}

/// The listings `meta` (a page's `listing`) asks for: `default`, `table`,
/// a map, or a list of maps.
pub(crate) fn listings(meta: Option<&MetaValue>) -> Vec<Listing> {
    let words = |v: Option<&MetaValue>| match v {
        Some(MetaValue::MetaList(l)) => l.iter().map(literal).collect(),
        Some(v) => vec![literal(v)],
        None => vec![],
    };
    let one = |v: &MetaValue| match v {
        MetaValue::MetaMap(m) => {
            let field = |k: &str| m.get(k).map(panir::stringify).unwrap_or_default();
            let sort = words(m.get("sort")).iter().map(|s| sort_key(s)).collect();
            Listing {
                id: field("id"),
                contents: words(m.get("contents")),
                table: field("type") == "table",
                sort,
                unsorted: matches!(m.get("sort"), Some(MetaValue::MetaBool(false))),
                fields: words(m.get("fields")),
            }
        }
        v => Listing {
            table: panir::stringify(v) == "table",
            ..Listing::default()
        },
    };
    match meta {
        Some(MetaValue::MetaList(l)) => l.iter().map(one).collect(),
        Some(MetaValue::MetaBool(false)) | None => vec![],
        Some(v) => vec![one(v)],
    }
}

/// A metadata value's text as written: pandoc reads `*/*.md` as Markdown,
/// emphasis between the stars; they are put back.
fn literal(v: &MetaValue) -> String {
    fn text(inlines: &[Inline]) -> String {
        let one = |i: &Inline| match i {
            Inline::Emph(c) => format!("*{}*", text(c)),
            Inline::Strong(c) => format!("**{}**", text(c)),
            i => panir::stringify(i),
        };
        inlines.iter().map(one).collect()
    }
    match v {
        MetaValue::MetaInlines(i) => text(i),
        v => panir::stringify(v),
    }
}

/// `"date desc"` → `("date", true)`.
fn sort_key(s: &str) -> (String, bool) {
    let mut words = s.split_whitespace();
    let field = words.next().unwrap_or_default().to_string();
    (field, words.next() == Some("desc"))
}

impl Listing {
    /// Whether it lists the source `path`, on the page whose source is in
    /// the directory `dir` (`""`: the root).
    pub fn names(&self, dir: &str, path: &str) -> bool {
        let rel = match dir {
            "" => path,
            d => match path.strip_prefix(d).and_then(|r| r.strip_prefix('/')) {
                Some(r) => r,
                None => return false,
            },
        };
        let rel: Vec<&str> = rel.split('/').collect();
        let one = |c: &String| {
            let mut pattern: Vec<&str> = c.trim_start_matches("./").split('/').collect();
            // a name alone, on a page below the root, is at any depth
            // below it (as in a .gitignore: the Python build's rule)
            if pattern.len() == 1 && !dir.is_empty() {
                pattern.insert(0, "**");
            }
            glob(&pattern, &rel)
        };
        self.contents.is_empty() || self.contents.iter().any(one)
    }

    /// Its pages (by source, in the directory `dir`) in its order.
    pub fn sort(&self, dir: &str, items: &mut [(&str, &Record)]) {
        if self.unsorted {
            // by the first of `contents` naming it (a stable sort: then
            // by source)
            let at = |p: &str| {
                let one = |c: &String| Listing {
                    contents: vec![c.clone()],
                    ..Listing::default()
                };
                self.contents.iter().position(|c| one(c).names(dir, p))
            };
            items.sort_by_key(|i| at(i.0));
            return;
        }
        let default = [("date".to_string(), true), ("title".to_string(), false)];
        let keys = if self.sort.is_empty() {
            &default[..]
        } else {
            &self.sort
        };
        items.sort_by(|(_, a), (_, b)| {
            let order = keys.iter().map(|(field, desc)| {
                let (a, b) = (value(a, field).to_lowercase(), value(b, field).to_lowercase());
                if *desc { b.cmp(&a) } else { a.cmp(&b) }
            });
            order.fold(std::cmp::Ordering::Equal, std::cmp::Ordering::then)
        });
    }

    /// Its block, on the page at `url`; dates as `date_format` says (a
    /// site's), else as written.
    pub fn block(&self, url: &str, items: &[&Record], date_format: Option<&str>) -> Block {
        let date = |d: &str| {
            let formatted = date_format.and_then(|f| crate::derive::format_date(d, f));
            formatted.unwrap_or_else(|| d.to_string())
        };
        let link = |r: &Record| {
            Inline::Link(Box::new(Link {
                attr: Attr::default(),
                content: vec![Inline::Str(value(r, "title").as_ref().into())],
                target: Target {
                    url: relative(url, &r.url).into(),
                    title: "".into(),
                },
            }))
        };
        let text = |r: &Record, field: &str| match field {
            "title" => vec![link(r)],
            "date" if !r.date.is_empty() => vec![Inline::Str(date(&r.date).into())],
            f => match value(r, f) {
                v if v.is_empty() => vec![],
                v => vec![Inline::Str(v.as_ref().into())],
            },
        };
        let content = match self.table {
            false => {
                let item = |r: &&Record| {
                    let mut line = vec![link(r)];
                    if !r.date.is_empty() {
                        let date = Span {
                            attr: class("date"),
                            content: vec![Inline::Str(date(&r.date).into())],
                        };
                        line.extend([Inline::Space, Inline::Span(Box::new(date))]);
                    }
                    for field in ["subtitle", "description"] {
                        let more = text(r, field);
                        if !more.is_empty() {
                            line.push(Inline::LineBreak);
                            line.extend(more);
                        }
                    }
                    vec![Block::Plain(line)]
                };
                Block::BulletList(items.iter().map(item).collect())
            }
            true => {
                let fields: Vec<&str> = match self.fields.is_empty() {
                    true => vec!["title", "date", "description"],
                    false => self.fields.iter().map(String::as_str).collect(),
                };
                let cell = |content: Vec<Inline>| Cell {
                    attr: Attr::default(),
                    alignment: Alignment::AlignDefault,
                    row_span: 1,
                    col_span: 1,
                    content: vec![Block::Plain(content)],
                };
                let row = |cells: Vec<Cell>| Row {
                    attr: Attr::default(),
                    cells,
                };
                let name = |f: &&str| {
                    let mut c = f.chars();
                    let first = c.next().into_iter().flat_map(char::to_uppercase);
                    cell(vec![Inline::Str(first.chain(c).collect::<String>().into())])
                };
                let body = items
                    .iter()
                    .map(|r| row(fields.iter().map(|f| cell(text(r, f))).collect()));
                let spec = ColSpec {
                    alignment: Alignment::AlignDefault,
                    width: ColWidth::ColWidthDefault,
                };
                Block::Table(Box::new(Table {
                    attr: Attr::default(),
                    caption: Caption {
                        short: None,
                        content: vec![],
                    },
                    col_specs: vec![spec; fields.len()],
                    head: TableHead {
                        attr: Attr::default(),
                        rows: vec![row(fields.iter().map(name).collect())],
                    },
                    bodies: vec![TableBody {
                        attr: Attr::default(),
                        row_head_columns: 0,
                        head: vec![],
                        body: body.collect(),
                    }],
                    foot: TableFoot::default(),
                }))
            }
        };
        Block::Div(Box::new(Div {
            attr: Attr {
                identifier: self.id.as_str().into(),
                ..class("listing")
            },
            content: vec![content],
        }))
    }
}

/// Put `block`, a listing's, in the div of its `id` among `blocks` (at any
/// depth), else after them.
pub(crate) fn place(blocks: &mut Vec<Block>, id: &str, block: Block) {
    fn fill(blocks: &mut [Block], id: &str, block: &mut Option<Block>) {
        for b in blocks {
            if let Block::Div(d) = b {
                if !id.is_empty() && d.attr.identifier.as_str() == id {
                    // the listing's own div, its classes: the one there is it
                    if let Some(Block::Div(l)) = block.take() {
                        d.attr.classes.extend(l.attr.classes);
                        d.content.extend(l.content);
                    }
                    return;
                }
                fill(&mut d.content, id, block);
            }
            if block.is_none() {
                return;
            }
        }
    }
    let mut block = Some(block);
    fill(blocks, id, &mut block);
    blocks.extend(block);
}

/// What a listing shows of a page, whatever its fields: a key of the
/// listing's page.
pub(crate) fn shown(r: &Record) -> String {
    let fields = ["title", "subtitle", "date", "author", "description", "categories"];
    let values = fields.map(|f| value(r, f));
    format!("{}\0{}", r.url, values.join("\0"))
}

/// What a page's record says of `field`, for a listing: the title is its
/// title or first heading, the description its own or else its first
/// paragraph's beginning.
fn value<'a>(r: &'a Record, field: &str) -> Cow<'a, str> {
    Cow::Borrowed(match field {
        "title" if r.title.is_empty() => &r.heading,
        "title" => &r.title,
        "subtitle" => &r.subtitle,
        "date" => &r.date,
        "author" => &r.author,
        "description" if r.description.is_empty() => &r.excerpt,
        "description" => &r.description,
        "categories" => return Cow::Owned(r.categories.join(", ")),
        _ => "",
    })
}

fn class(c: &str) -> Attr {
    Attr {
        classes: vec![c.into()],
        ..Attr::default()
    }
}

/// Whether a collection's `exclude` glob (`_*`, `materials/exercise-*.md`)
/// leaves out `rel` (from the collection's directory): it names the file
/// or a directory holding it; a name alone, at any depth (Quarto's `_*`).
pub(crate) fn excludes(pattern: &str, rel: &str) -> bool {
    let mut pattern: Vec<&str> = pattern.split('/').collect();
    if pattern.len() == 1 {
        pattern.insert(0, "**");
    }
    let names: Vec<&str> = rel.split('/').collect();
    (1..=names.len()).any(|n| glob(&pattern, &names[..n]))
}

/// Whether the path's names match the glob's: `*` any characters within
/// a name, `**` any number of names.
fn glob(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern.split_first(), path.split_first()) {
        (None, None) => true,
        (Some((&"**", rest)), _) => glob(rest, path) || (!path.is_empty() && glob(pattern, &path[1..])),
        (Some((p, rest)), Some((n, more))) => name(p, n) && glob(rest, more),
        _ => false,
    }
}

/// Whether a name matches a pattern with `*`.
fn name(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, tail)) => {
            let Some(rest) = name.strip_prefix(head) else {
                return false;
            };
            (0..=rest.len())
                .filter(|i| rest.is_char_boundary(*i))
                .any(|i| self::name(tail, &rest[i..]))
        }
    }
}

/// The beginning of a document's first paragraph (not in a list or any
/// other block), as plain text, about `max` characters at most, cut at a
/// space with "…" (Quarto's description of a page without one, 175).
pub(crate) fn excerpt(blocks: &[Block], max: usize) -> String {
    let Some(text) = blocks.iter().find_map(|b| match b {
        Block::Para(p) => Some(panir::stringify(p)),
        _ => None,
    }) else {
        return String::new();
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    for w in &words {
        let len = out.chars().count() + usize::from(!out.is_empty()) + w.chars().count();
        if len > max {
            return out + "…";
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        let l = |c: &str| Listing {
            contents: vec![c.into()],
            ..Listing::default()
        };
        assert!(l("*.md").names("notes", "notes/a.md"));
        assert!(l("*.md").names("notes", "notes/b/a.md"));
        assert!(!l("*.md").names("", "notes/a.md"));
        assert!(!l("*.md").names("notes", "other/a.md"));
        assert!(l("*/*.md").names("source", "source/g/b.md"));
        assert!(!l("*/*.md").names("source", "source/b.md"));
        assert!(l("**/*.md").names("notes", "notes/a.md"));
        assert!(l("**/*.md").names("notes", "notes/x/y/a.md"));
        assert!(l("group-*.md").names("rooms", "rooms/group-2026-11.md"));
        assert!(!l("group-*.md").names("rooms", "rooms/index.md"));
        assert!(Listing::default().names("", "a/b.md"));
        let l = Listing {
            contents: vec!["b/index.md".into(), "a/*.md".into()],
            unsorted: true,
            ..Listing::default()
        };
        let r = Record::default();
        let mut items = [("a/index.md", &r), ("b/index.md", &r)];
        l.sort("", &mut items);
        assert_eq!(items.map(|i| i.0), ["b/index.md", "a/index.md"]);
    }

    #[test]
    fn exclude_globs() {
        assert!(excludes("_*", "_toc.md"));
        assert!(excludes("_*", "books/x/_text.md"));
        assert!(excludes("_*", "_templates/map.md"));
        assert!(!excludes("_*", "books/x_y.md"));
        assert!(excludes("materials/exercise-*.md", "materials/exercise-lessons.md"));
        assert!(!excludes("materials/exercise-*.md", "materials/README.md"));
        assert!(!excludes("materials/exercise-*.md", "x/materials/exercise-a.md"));
    }

    /// `*/*.md` as pandoc reads it (emphasis), its stars put back.
    #[test]
    fn literal_globs() {
        let star = |c: Vec<Inline>| Inline::Emph(c);
        let v = MetaValue::MetaInlines(vec![
            star(vec![Inline::Str("/".into())]),
            Inline::Str(".md".into()),
        ]);
        assert_eq!(literal(&v), "*/*.md");
    }

    #[test]
    fn excerpts() {
        let doc: crate::Document = panir::from_str(
            r#"{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[{"t":"Header","c":[1,["",[],[]],[{"t":"Str","c":"T"}]]},{"t":"Para","c":[{"t":"Str","c":"one"},{"t":"LineBreak"},{"t":"Str","c":"two"},{"t":"Space"},{"t":"Str","c":"three"}]}]}"#,
        )
        .unwrap();
        assert_eq!(excerpt(&doc.blocks, 175), "one two three");
        assert_eq!(excerpt(&doc.blocks, 8), "one two…");
    }
}
