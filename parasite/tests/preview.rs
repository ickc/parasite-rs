//! An editor's preview (DESIGN, "The library and the editor"): one page
//! from unsaved text, and what it asks for by URL, with no build; on
//! made-up sites.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use parasite::{Options, Resource, Site, Trust};
use tempfile::TempDir;

/// A small site of the `para` theme: posts and pages, a static folder,
/// a media folder, a picture beside a post, a gallery, maths, a deck
/// profile, a notebook, the post graph, search, a feed and a sidebar.
struct Made {
    tmp: TempDir,
}

const CONFIG: &str = r#"
[site]
title = "Made up"
theme = "para"
feed = true
sitemap = true
footer = "© {years}"

[[collections]]
dir = "posts"
listed = true
ext = [".md", ".ipynb"]

[[collections]]
dir = "pages"
out = "pages"

[files]
static = ""

[media]
media = "media"

[mathjax]
tex.packages = ["physics"]

[profiles.slides]
writer = "revealjs"
template = "revealjs.html"
file = "slides.html"

[[sidebar]]
auto = "pages"

[graph]

[search]
"#;

/// A PNG's signature and header, `w` by `h`: what a gallery reads of it.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([8, 2, 0, 0, 0]);
    b
}

const NOTE: &str = "---\ntitle: A note\ndate: 2001-02-03\n---\n\nSee [the other](other.md#x), [about](../pages/about.md), \
     ![a picture](pic.png) ![shared](../media/m.png) and [a file](../static/files/f.txt). $e^{i\\pi} = -1$\n\n\
     ::: {gallery=pics}\nHoliday.\n:::\n";

impl Made {
    fn new() -> Self {
        let made = Made {
            tmp: tempfile::tempdir().unwrap(),
        };
        let site = made.site();
        for d in ["posts/pics", "pages", "static/files", "media"] {
            fs::create_dir_all(site.join(d)).unwrap();
        }
        fs::write(site.join("parasite.toml"), CONFIG).unwrap();
        fs::write(site.join("posts/note.md"), NOTE).unwrap();
        fs::write(
            site.join("posts/other.md"),
            "---\ntitle: Other\ndate: 2000-01-01\n---\n\n# X {#x}\n",
        )
        .unwrap();
        fs::write(site.join("pages/about.md"), "# About\n").unwrap();
        fs::write(site.join("pages/index.md"), "# Pages\n").unwrap();
        fs::write(site.join("posts/pic.png"), png(4, 3)).unwrap();
        fs::write(site.join("posts/pics/01.png"), png(2, 2)).unwrap();
        fs::write(site.join("media/m.png"), png(5, 5)).unwrap();
        fs::write(site.join("static/files/f.txt"), "F").unwrap();
        made
    }

    fn site(&self) -> PathBuf {
        self.tmp.path().join("site")
    }

    fn open(&self, trust: Trust) -> Site {
        let cache = Some(self.tmp.path().join("cache"));
        let options = Options {
            cache,
            ..Options::default()
        };
        Site::open(self.site(), trust, options).unwrap()
    }
}

/// Every file and folder under `dir`, with its size and modification time.
fn tree(dir: &Path) -> BTreeMap<PathBuf, (u64, std::time::SystemTime)> {
    let mut all = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let m = fs::symlink_metadata(e.path()).unwrap();
            if m.is_dir() {
                todo.push(e.path());
            }
            all.insert(e.path(), (m.len(), m.modified().unwrap()));
        }
    }
    all
}

/// The local URLs a page's HTML names (`src` and `href`), resolved from
/// the page's URL `at`, as a browser would: from the output's root.
fn asked(html: &str, at: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for attr in [" src=\"", " href=\"", " data-src=\""] {
        for (i, _) in html.match_indices(attr) {
            let value = &html[i + attr.len()..];
            let value = &value[..value.find('"').unwrap()];
            let value = value.split(['#', '?']).next().unwrap();
            if value.is_empty() || value.contains(':') || value.starts_with("//") {
                continue;
            }
            let mut parts: Vec<&str> = at.split('/').collect();
            parts.pop();
            if value.starts_with('/') {
                parts.clear();
            }
            for c in value.split('/') {
                match c {
                    "." => {}
                    ".." => drop(parts.pop()),
                    c => parts.push(c),
                }
            }
            urls.push(parts.join("/"));
        }
    }
    urls.sort();
    urls.dedup();
    urls
}

/// The editor holds a `Site` across threads: a compile-time test.
#[test]
fn a_site_is_send_and_sync() {
    fn shared<T: Send + Sync>() {}
    shared::<Site>();
    shared::<Resource>();
}

/// A site opened and a page previewed, never built: nothing is written
/// into the site (no output folder, nothing beside the page); the picture
/// a preview puts beside its page is in the cache's `preview/`, by its hash.
#[test]
fn a_preview_writes_nothing_into_the_site() {
    let made = Made::new();
    let before = tree(&made.site());
    let site = made.open(Trust::Untrusted);
    let html = site.preview(&made.site().join("posts/note.md"), NOTE).unwrap();
    let html = String::from_utf8(html).unwrap();
    assert!(html.contains("A note"), "{html}");
    assert_eq!(tree(&made.site()), before);
    assert!(!made.site().join("output").exists());
    let kept: Vec<String> = fs::read_dir(made.tmp.path().join("cache/preview"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    // the picture beside it and the gallery's
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(
        kept.iter().all(|k| html.contains(&format!("src=\"{k}\""))),
        "{html}"
    );
}

/// What the previewed page asks for, each answered: its theme's files and
/// the MathJax config as bytes, the gallery's lightbox among them; its
/// pictures, the media and static files as the site's files; the pages it
/// links to as their sources. What only a whole build makes is none.
#[test]
fn what_a_preview_asks_for() {
    let made = Made::new();
    let site = made.open(Trust::Untrusted);
    let note = made.site().join("posts/note.md");
    let url = site.page_url(&note).unwrap();
    assert_eq!(url, "note/");
    let html = String::from_utf8(site.preview(&note, NOTE).unwrap()).unwrap();
    let root = made.site().canonicalize().unwrap();
    let mut answered = BTreeMap::new();
    for u in asked(&html, &url) {
        let what = match site.resource(&u) {
            Some(Resource::Bytes { bytes }) => format!("bytes {}", !bytes.is_empty()),
            Some(Resource::File(f)) => format!("file {}", f.file_name().unwrap().to_string_lossy()),
            Some(Resource::Page(p)) => format!("page {}", p.strip_prefix(&root).unwrap().display()),
            None => "none".into(),
        };
        answered.insert(u, what);
    }
    // the picture beside it and the gallery's (outside the media folders):
    // by their hash, beside the page
    let beside: Vec<String> = answered
        .keys()
        .filter(|u| u.starts_with("note/") && u.ends_with(".png"))
        .cloned()
        .collect();
    assert_eq!(beside.len(), 2, "{answered:?}");
    for b in beside {
        assert_eq!(answered.remove(&b).unwrap(), format!("file {}", &b[5..]));
    }
    let expected: BTreeMap<String, String> = [
        // the front page (the bar's): the posts' listing, a build's
        ("", "none"),
        ("assets/js/mathjax-config.js", "bytes true"),
        ("assets/para.css", "bytes true"),
        ("assets/para.js", "bytes true"),
        ("assets/photoswipe/gallery.js", "bytes true"),
        ("assets/photoswipe/photoswipe.css", "bytes true"),
        ("files/f.txt", "file f.txt"),
        ("graph.json", "none"),
        ("media/m.png", "file m.png"),
        ("other/", "page posts/other.md"),
        ("paragraphic-local.js", "bytes true"),
        ("paragraphic.css", "bytes true"),
        ("pages/about/", "page pages/about.md"),
    ]
    .into_iter()
    .map(|(u, w)| (u.to_string(), w.to_string()))
    .collect();
    // the tags' and the categories' pages, if the theme links them
    answered.retain(|u, _| !u.starts_with("tags/") && !u.starts_with("categories/"));
    assert_eq!(answered, expected, "{html}");
    // the lightbox's own modules, which its script imports
    for m in ["photoswipe-lightbox.esm.min.js", "photoswipe.esm.min.js"] {
        let u = format!("assets/photoswipe/{m}");
        assert!(matches!(site.resource(&u), Some(Resource::Bytes { .. })), "{u}");
    }
    // a deck's reveal.js, a page's own file, and the root's index
    assert!(matches!(
        site.resource("assets/revealjs/dist/reveal.js"),
        Some(Resource::Bytes { .. })
    ));
    let page = |u: &str| match site.resource(u) {
        Some(Resource::Page(p)) => p.strip_prefix(&root).unwrap().display().to_string(),
        other => format!("{other:?}"),
    };
    assert_eq!(page("note/index.html"), "posts/note.md");
    assert_eq!(page("/other/"), "posts/other.md");
    assert_eq!(page("pages/"), "pages/index.md");
    assert_eq!(page("pages/about/index.html"), "pages/about.md");
    // nothing outside the output's root, nothing hidden, no other file
    for not in [
        "../site/parasite.toml",
        "files/../../parasite.toml",
        "parasite.toml",
        "posts/note.md",
        "files/.hidden",
        "sitemap.xml",
        "archive/",
        "pagefind/pagefind.js",
        "x/../files/f.txt",
    ] {
        assert_eq!(site.resource(not), None, "{not}");
    }
}

/// A page's URL as the build places it: the root's index, a page at
/// `{stem}.html`, a version in another language, and one a build placed
/// elsewhere (`output-file`); and the source back from that URL.
#[test]
fn a_page_url_and_back() {
    let made = Made::new();
    let site = made.site();
    fs::write(
        site.join("parasite.toml"),
        format!("{CONFIG}\n[translations.fr]\n"),
    )
    .unwrap();
    fs::write(site.join("posts/other.fr.md"), "# Autre\n").unwrap();
    fs::write(site.join("pages/moved.md"), "---\noutput-file: there.html\n---\n").unwrap();
    let s = made.open(Trust::Untrusted);
    let url = |p: &str| s.page_url(&site.join(p));
    // (not built: by its path)
    assert_eq!(url("pages/moved.md").as_deref(), Some("pages/moved/"));
    assert_eq!(url("pages/index.md").as_deref(), Some("pages/"));
    assert_eq!(url("posts/note.md").as_deref(), Some("note/"));
    assert_eq!(url("posts/other.fr.md").as_deref(), Some("other/index.fr.html"));
    // not pages: the config, a static file, a file outside the site
    assert_eq!(url("parasite.toml"), None);
    assert_eq!(url("static/files/f.txt"), None);
    assert_eq!(s.page_url(made.tmp.path()), None);
    let root = site.canonicalize().unwrap();
    assert_eq!(
        s.resource("pages/"),
        Some(Resource::Page(root.join("pages/index.md")))
    );
    assert_eq!(
        s.resource("pages/index.html"),
        Some(Resource::Page(root.join("pages/index.md")))
    );
    // the front page, the posts' listing: a build's
    assert_eq!(s.resource(""), None);
    // built: as the build placed it
    let mut built = made.open(Trust::Untrusted);
    built.build().unwrap();
    let s = made.open(Trust::Untrusted);
    assert_eq!(
        s.page_url(&site.join("pages/moved.md")).as_deref(),
        Some("pages/there/")
    );
    assert_eq!(
        s.resource("pages/there/"),
        Some(Resource::Page(root.join("pages/moved.md")))
    );
    assert_eq!(
        s.resource("other/index.fr.html"),
        Some(Resource::Page(root.join("posts/other.fr.md")))
    );
    // a site with pages at `{stem}.html`
    let stem = fs::read_to_string(site.join("parasite.toml")).unwrap();
    fs::write(
        site.join("parasite.toml"),
        format!("{stem}\n[profiles.html]\nfile = \"{{stem}}.html\"\n"),
    )
    .unwrap();
    let options = Options {
        cache: Some(made.tmp.path().join("cache-stem")),
        ..Options::default()
    };
    let s = Site::open(&site, Trust::Untrusted, options).unwrap();
    assert_eq!(
        s.page_url(&site.join("posts/note.md")).as_deref(),
        Some("note.html")
    );
    assert_eq!(
        s.resource("note.html"),
        Some(Resource::Page(root.join("posts/note.md")))
    );
}

/// The forms a preview's text comes in: maths, a gallery, a notebook's
/// JSON; a notebook's other text, a gallery of no folder, and a path that
/// is no page are errors that say why.
#[test]
fn what_a_preview_takes() {
    let made = Made::new();
    let site = made.open(Trust::Untrusted);
    let at = |p: &str| made.site().join(p);
    let html = |p: &str, text: &str| String::from_utf8(site.preview(&at(p), text).unwrap()).unwrap();
    let note = html("posts/note.md", NOTE);
    assert!(note.contains(r"\(e^{i\pi} = -1\)"), "{note}");
    assert!(note.contains("mathjax-config.js"), "{note}");
    assert!(note.contains(r#"class="gallery""#), "{note}");
    assert!(note.contains("photoswipe/gallery.js"), "{note}");
    // links made to the pages', images' and files' places in the output
    assert!(note.contains(r#"href="../other/#x""#), "{note}");
    assert!(note.contains(r#"href="../pages/about/""#), "{note}");
    assert!(note.contains(r#"src="../media/m.png""#), "{note}");
    // a notebook from its JSON
    let nb = serde_json::json!({
        "nbformat": 4, "nbformat_minor": 5, "metadata": {},
        "cells": [
            {"cell_type": "raw", "metadata": {}, "source": "---\ntitle: Book\n---"},
            {"cell_type": "markdown", "metadata": {}, "source": "Cell *text*."}
        ]
    });
    let book = html("posts/book.ipynb", &nb.to_string());
    assert!(
        book.contains("<title>Book") && book.contains("<em>text</em>"),
        "{book}"
    );
    // in another form (Jupytext's Markdown): an error saying so
    let jupytext = "---\njupyter:\n  kernelspec:\n    name: python3\n---\n\nCell *text*.\n";
    let e = site
        .preview(&at("posts/book.ipynb"), jupytext)
        .unwrap_err()
        .to_string();
    assert!(e.contains("previewed from its JSON"), "{e}");
    // front matter that does not parse: pandoc's error
    let e = site.preview(&at("posts/note.md"), "---\ntitle: [unclosed\n---\n\nText.\n");
    assert!(e.unwrap_err().to_string().contains("Error parsing YAML metadata"));
    // a gallery of no folder: the page's error, as in a build
    let e = site
        .preview(&at("posts/note.md"), "::: {gallery=nowhere}\n:::\n")
        .unwrap_err()
        .to_string();
    assert!(e.contains("gallery `nowhere`"), "{e}");
    // no page: the config, a static file, the output, outside the site
    for p in [
        at("parasite.toml"),
        at("static/files/f.txt"),
        made.tmp.path().join("x.md"),
    ] {
        let e = site.preview(&p, "x").unwrap_err().to_string();
        assert!(e.ends_with("not a source of the site"), "{e}");
    }
    // a page not yet saved: previewed all the same
    assert!(html("posts/new.md", "# New\n").contains("New"));
}

/// Previews at once, from several threads, of pages putting the same
/// picture beside them: each whole.
#[test]
fn previews_at_once() {
    let made = Made::new();
    let site = made.open(Trust::Untrusted);
    let note = made.site().join("posts/note.md");
    let pages: Vec<Vec<u8>> = std::thread::scope(|s| {
        let all: Vec<_> = (0..8)
            .map(|_| s.spawn(|| site.preview(&note, NOTE).unwrap()))
            .collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert!(pages.windows(2).all(|w| w[0] == w[1]));
    let kept: Vec<_> = fs::read_dir(made.tmp.path().join("cache/preview"))
        .unwrap()
        .collect();
    assert_eq!(kept.len(), 2, "{kept:?}");
}

/// Untrusted, a preview starts no program and runs no Lua: filters that
/// would leave a marker file leave none. Trusted, they do (so the test
/// tests something).
#[test]
fn an_untrusted_preview_runs_nothing() {
    let made = Made::new();
    let site = made.site();
    let marks = made.tmp.path().join("marks");
    fs::create_dir(&marks).unwrap();
    let lua = marks.join("lua");
    let ext = marks.join("external");
    fs::create_dir(site.join("f")).unwrap();
    fs::write(
        site.join("f/mark.lua"),
        format!("io.open({:?}, 'w'):close()\n", lua.to_str().unwrap()),
    )
    .unwrap();
    fs::write(
        site.join("f/mark.sh"),
        format!("#!/bin/sh\n: > '{}'\nexec cat\n", ext.display()),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(site.join("f/mark.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let filters = "[read]\nfilters = [{ lua = \"f/mark.lua\" }, { external = \"f/mark.sh\" }]\n\n\
                   [filters]\n\"mark\" = { external = \"f/mark.sh\" }\n";
    fs::write(site.join("parasite.toml"), format!("{CONFIG}\n{filters}")).unwrap();
    let text = "---\nfilters: [mark]\n---\n\nText.\n";
    let note = site.join("posts/note.md");
    made.open(Trust::Untrusted).preview(&note, text).unwrap();
    assert!(!lua.exists() && !ext.exists());
    made.open(Trust::Trusted).preview(&note, text).unwrap();
    assert!(lua.exists());
    assert_eq!(ext.exists(), cfg!(feature = "subprocess"));
}

/// An untrusted site's static folder holding a link out of the site: not
/// served, as not copied; a trusted site's is.
#[cfg(unix)]
#[test]
fn a_link_out_of_an_untrusted_site_is_not_served() {
    let made = Made::new();
    let outside = made.tmp.path().join("secret.txt");
    fs::write(&outside, "S").unwrap();
    std::os::unix::fs::symlink(&outside, made.site().join("static/files/s.txt")).unwrap();
    std::os::unix::fs::symlink(made.tmp.path(), made.site().join("static/up")).unwrap();
    std::os::unix::fs::symlink(&outside, made.site().join("media/s.png")).unwrap();
    let site = made.open(Trust::Untrusted);
    for u in ["files/s.txt", "up/secret.txt", "media/s.png"] {
        assert_eq!(site.resource(u), None, "{u}");
    }
    let real = outside.canonicalize().unwrap();
    let trusted = made.open(Trust::Trusted);
    assert_eq!(
        trusted.resource("files/s.txt"),
        Some(Resource::File(real.clone()))
    );
    assert_eq!(trusted.resource("media/s.png"), Some(Resource::File(real)));
    // a folder reached through a link is not walked, trusted or not
    assert_eq!(trusted.resource("up/secret.txt"), None);
}

/// A made-up environment's `bin` (as a pixi or conda environment's):
/// `envfilter`, a JSON filter that runs `helper` (found on the `PATH` it
/// is given) to put `Env-$MARK` in place of `Text`; and `pdf2svg`, which
/// writes an SVG naming `$MARK`.
#[cfg(all(unix, feature = "subprocess"))]
fn environment(at: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = at.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let scripts = [
        ("envfilter", "#!/bin/sh\nexec helper\n"),
        (
            "helper",
            "#!/bin/sh\nexec sed \"s/\\\"Text\\\"/\\\"Env-$MARK\\\"/\"\n",
        ),
        (
            "pdf2svg",
            "#!/bin/sh\nprintf '<svg xmlns=\"http://www.w3.org/2000/svg\"><title>%s</title></svg>' \"$MARK\" > \"$2\"\n",
        ),
    ];
    for (name, text) in scripts {
        fs::write(bin.join(name), text).unwrap();
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    bin
}

/// The builder's `Options::programs`: a program named by the site is
/// found in its directories first, and every program the build starts (an
/// external filter, what it starts in turn, pdf2svg) is given its `PATH`
/// and variables; per site, so two sites in one process each have their
/// own; and without it the process's `PATH` alone, where the made-up
/// filter is not.
#[cfg(all(unix, feature = "subprocess"))]
#[test]
fn the_builders_programs_are_found_and_given_their_environment() {
    use parasite::Programs;
    let made = Made::new();
    let site = made.site();
    let filters = "[read]\nfilters = [{ external = \"envfilter\" }]\n";
    fs::write(site.join("parasite.toml"), format!("{CONFIG}\n{filters}")).unwrap();
    fs::write(site.join("posts/p.pdf"), b"%PDF-1.4\n").unwrap();
    let note = site.join("posts/note.md");
    let text = "Text\n\n![a PDF](p.pdf)\n";
    let open = |mark: &str, n: &str| {
        let programs = Programs {
            path: vec![environment(&made.tmp.path().join(n))],
            env: vec![("MARK".into(), mark.into())],
        };
        let options = Options {
            cache: Some(made.tmp.path().join(format!("cache-{n}"))),
            programs,
            ..Options::default()
        };
        Site::open(&site, Trust::Trusted, options).unwrap()
    };
    let (one, two) = (open("one", "env-one"), open("two", "env-two"));
    for (s, mark) in [(&one, "one"), (&two, "two")] {
        let page = String::from_utf8(s.preview(&note, text).unwrap()).unwrap();
        assert!(page.contains(&format!("Env-{mark}")), "{page}");
        // the picture: pdf2svg's SVG, by its hash, in the preview's folder
        let svg = page.split('"').find(|a| a.ends_with(".svg")).unwrap();
        let svg = made
            .tmp
            .path()
            .join(format!("cache-env-{mark}/preview"))
            .join(Path::new(svg).file_name().unwrap());
        assert!(fs::read_to_string(&svg).unwrap().contains(mark), "{svg:?}");
    }
    // without: the filter is not on this process's `PATH`
    let e = made.open(Trust::Trusted).preview(&note, text).unwrap_err();
    assert!(e.to_string().contains("envfilter"), "{e}");
}
