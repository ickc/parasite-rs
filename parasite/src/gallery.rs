//! A gallery from a folder of pictures (DESIGN, "Galleries"), a transform
//! built in, at the read: a div naming a folder (`::: {gallery=pics}`)
//! gets the class `gallery` and, after what it holds, a list of the
//! folder's pictures in name order, each a picture linking to itself, its
//! `alt` its file's name made readable, `loading="lazy"`, the link
//! carrying the picture's size for the lightbox. The pictures are then
//! found and copied as every file a page names ("Media"); the folder is
//! one of the page's inputs, by its listing.

use std::fs;
use std::path::{Path, PathBuf};

use panir::{Attr, Block, Image, Inline, Link, Target, VisitMut};

use crate::files::confined;
use crate::{Document, Error, Result, Trust};

/// The div's attribute naming the folder.
pub(crate) const ATTRIBUTE: &str = "gallery";
/// What is a picture, by its extension (in lower case).
const PICTURES: [&str; 7] = ["avif", "gif", "jpeg", "jpg", "png", "svg", "webp"];

/// Each gallery of `doc`, read from the source `source`, filled with its
/// folder's pictures: the folders, resolved (the page's inputs). A folder
/// is looked for from the source's directory, then from the site's root
/// (`/x`: the root only); untrusted, inside the site only.
pub(crate) fn galleries(doc: &mut Document, source: &str, root: &Path, trust: Trust) -> Result<Vec<PathBuf>> {
    struct G<'a> {
        source: &'a str,
        root: &'a Path,
        trust: Trust,
        folders: Vec<PathBuf>,
        error: Option<Error>,
    }
    impl VisitMut for G<'_> {
        fn visit_block(&mut self, x: &mut Block) {
            if let Block::Div(d) = x
                && let Some(folder) = d.attr.get(ATTRIBUTE).map(String::from)
            {
                match self.fill(&folder) {
                    Ok((real, list)) => {
                        self.folders.push(real);
                        d.attr.attributes.retain(|(k, _)| k.as_str() != ATTRIBUTE);
                        d.attr.classes.push(ATTRIBUTE.into());
                        d.content.push(list);
                    }
                    Err(e) => drop(self.error.get_or_insert(e)),
                }
            }
            panir::walk_block(self, x);
        }
    }
    impl G<'_> {
        /// The folder named `folder`, resolved, and the list of its pictures.
        fn fill(&self, folder: &str) -> Result<(PathBuf, Block)> {
            let fail = |why: &str| Error(format!("gallery `{folder}`: {why}"));
            let written = folder.trim_end_matches('/');
            let candidates = match written.strip_prefix('/') {
                Some(p) => vec![crate::media::normal("", p)],
                None => vec![
                    crate::media::normal(self.source.rsplit_once('/').map_or("", |s| s.0), written),
                    crate::media::normal("", written),
                ],
            };
            let real = (candidates.into_iter().flatten())
                .filter(|c| !c.is_empty())
                .find_map(|c| {
                    confined(self.root, &self.root.join(c), self.trust)
                        .ok()
                        .filter(|r| r.is_dir())
                })
                .ok_or_else(|| fail("no such folder in the site"))?;
            let mut names: Vec<String> = fs::read_dir(&real)
                .map_err(|e| fail(&e.to_string()))?
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.') && picture(n))
                .filter(|n| confined(self.root, &real.join(n), self.trust).is_ok_and(|p| p.is_file()))
                .collect();
            names.sort();
            let items = names.iter().map(|n| {
                let url = format!("{written}/{}", encode(n));
                vec![Block::Plain(vec![item(
                    &url,
                    n,
                    imagesize::size(real.join(n)).ok(),
                )])]
            });
            let list = Block::BulletList(items.collect());
            Ok((real, list))
        }
    }
    let mut g = G {
        source,
        root,
        trust,
        folders: vec![],
        error: None,
    };
    g.visit_pandoc(doc);
    match g.error {
        Some(e) => Err(e),
        None => Ok(g.folders),
    }
}

/// A picture at `url`, called `name`: a link to it holding it.
fn item(url: &str, name: &str, size: Option<imagesize::ImageSize>) -> Inline {
    let image = Image {
        attr: Attr {
            attributes: vec![("loading".into(), "lazy".into())],
            ..Attr::default()
        },
        content: vec![Inline::Str(readable(name).into())],
        target: Target {
            url: url.into(),
            title: "".into(),
        },
    };
    // (PhotoSwipe's names: the size it opens the picture at)
    let size = size.map_or(vec![], |s| {
        vec![
            ("data-pswp-width".into(), s.width.to_string().into()),
            ("data-pswp-height".into(), s.height.to_string().into()),
        ]
    });
    Inline::Link(Box::new(Link {
        attr: Attr {
            attributes: size,
            ..Attr::default()
        },
        content: vec![Inline::Image(Box::new(image))],
        target: Target {
            url: url.into(),
            title: "".into(),
        },
    }))
}

/// Whether the file `name` is a picture, by its extension.
fn picture(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|e| e.1.to_ascii_lowercase());
    ext.is_some_and(|e| PICTURES.contains(&e.as_str()))
}

/// A file's name made readable: without its extension, `-` and `_` as
/// spaces (`2024-05_beach.jpg`: "2024 05 beach").
fn readable(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |s| s.0);
    let words: Vec<&str> = stem.split(['-', '_', ' ']).filter(|w| !w.is_empty()).collect();
    match words.is_empty() {
        true => name.into(),
        false => words.join(" "),
    }
}

/// A file's name in a URL: every byte but letters, digits and `-._~`
/// percent-encoded (`media::decode` reads it back).
fn encode(name: &str) -> String {
    let mut out = String::new();
    for b in name.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A folder's listing, what a page's key holds of a folder it shows: its
/// entries' names, sorted.
pub(crate) fn listing(dir: &Path) -> std::io::Result<Vec<u8>> {
    let mut names: Vec<String> = fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
        .collect();
    names.sort();
    Ok(names.join("\n").into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(readable("2024-05_beach.JPG"), "2024 05 beach");
        assert_eq!(readable("-.png"), "-.png");
        assert!(picture("a.JPeG") && picture("b.webp") && !picture("c.txt") && !picture("png"));
        assert_eq!(encode("a b#c.jpg"), "a%20b%23c.jpg");
        assert_eq!(crate::media::decode(&encode("é ü.png")), "é ü.png");
    }
}
