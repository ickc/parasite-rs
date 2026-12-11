//! The fixture site, the node counts, and the trust table.

use std::fs;
use std::path::{Path, PathBuf};

use parasite::{Options, Site, Stats, Trust};
use tempfile::TempDir;

/// A copy of `tests/site` in a temporary directory, with a cache beside it.
struct Fixture {
    tmp: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        copy(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/site"),
            &tmp.path().join("site"),
        );
        Fixture { tmp }
    }

    /// A blog of `n` posts, each linking to the one before, all in one
    /// category and with one tag (the posts of 300 days a year), and a
    /// page; the newest 5 on the front page, a feed and a sitemap.
    fn blog(n: usize) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let f = Fixture { tmp };
        fs::create_dir_all(f.site().join("posts/c")).unwrap();
        fs::create_dir_all(f.site().join("pages")).unwrap();
        fs::create_dir_all(f.site().join("static")).unwrap();
        fs::write(f.site().join("parasite.toml"), BLOG).unwrap();
        fs::write(f.site().join("pages/about.md"), "# About\n").unwrap();
        for i in 0..n {
            f.post(i);
        }
        f
    }

    fn post(&self, i: usize) {
        let date = format!("{}-{:02}-{:02}", 2000 + i / 300, i % 300 / 25 + 1, i % 25 + 1);
        let text = format!(
            "---\ntitle: Post {i}\ndate: {date}\ntags: [t]\n---\n\nAfter [the one before](p{}.md).\n",
            i.saturating_sub(1)
        );
        fs::write(self.site().join(format!("posts/c/p{i}.md")), text).unwrap();
    }

    fn site(&self) -> PathBuf {
        self.tmp.path().join("site")
    }

    fn open(&self, trust: Trust) -> parasite::Result<Site> {
        self.open_with(trust, None)
    }

    fn open_with(&self, trust: Trust, output: Option<PathBuf>) -> parasite::Result<Site> {
        let cache = Some(self.tmp.path().join("cache"));
        Site::open(
            self.site(),
            trust,
            Options {
                output,
                cache,
                ..Options::default()
            },
        )
    }

    fn out(&self, page: &str) -> String {
        fs::read_to_string(self.site().join("output").join(page)).unwrap()
    }
}

const BLOG: &str = r#"
[site]
title = "A blog"
url = "https://example.org/blog"
newest = 5
feed = true
sitemap = true
footer = "© {years}"

[[collections]]
dir = "posts"
listed = true

[[collections]]
dir = "pages"

[[nav]]
text = "Home"
href = ""
[[nav]]
text = "More"
menu = [{ text = "Archive", href = "archive/" }, { text = "Elsewhere", href = "https://example.org" }]

[files]
static = ""

[profiles.slides]
writer = "slidy"
template = "slidy.html"
file = "present.html"
label = "Slides"

[graph]

[search]
"#;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        match e.file_type().unwrap().is_dir() {
            true => copy(&e.path(), &to.join(e.file_name())),
            false => drop(fs::copy(e.path(), to.join(e.file_name())).unwrap()),
        }
    }
}

/// The last build's warnings but that this build has no search (without
/// the feature `search`).
fn warned(site: &Site) -> Vec<String> {
    let lite = |w: &&String| w.as_str() != "search: this build has none: skipped";
    site.warnings().iter().filter(lite).cloned().collect()
}

fn stats(read: usize, render: usize, write: usize) -> Stats {
    Stats {
        read,
        render,
        write,
        search: 0,
    }
}

#[test]
fn the_fixture_builds_valid_xhtml() {
    for trust in [Trust::Untrusted, Trust::Trusted] {
        let f = Fixture::new();
        let mut site = f.open(trust).unwrap();
        // three pages and the theme's style sheets
        assert_eq!(site.build().unwrap(), stats(3, 4, 4));
        assert_eq!(site.check().unwrap().faults, vec![]);
        let index = f.out("index.html");
        assert!(index.contains(r#"href="a/""#), "{index}");
        assert!(index.contains(r#"href="sub/b/#sec""#), "{index}");
        assert!(index.contains(r#"href="https://pandoc.org""#), "{index}");
        assert!(index.contains("Fixture &amp; friends"), "{index}");
        assert!(
            index.contains("<title>1 &lt; 2 &amp; 3 | Fixture &amp; friends</title>"),
            "{index}"
        );
        let b = f.out("sub/b/index.html");
        assert!(b.contains(r#"href="../../a/""#), "{b}");
        assert!(b.contains(r#"href="missing.md""#), "{b}");
        assert!(
            b.contains("<title>sub/b.md | Fixture &amp; friends</title>"),
            "{b}"
        );
        assert!(b.contains(r#"href="../../assets/css/all-nocdn.css""#), "{b}");
        assert!(f.site().join("output/assets/css/all-nocdn.css").is_file());
        // no posts, no listings
        assert!(!f.site().join("output/archive").exists());
    }
}

/// `para check` reads what the last build wrote, as its record says: an
/// HTML file another step put in the output (another tool's API docs) is
/// not para.site's, and is read only when every file is asked for; with no
/// build recorded, it says so.
#[test]
fn check_reads_what_the_build_wrote() {
    let f = Fixture::new();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    let other = f.site().join("output/api/x.html");
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, "<p>another tool's<br></p>").unwrap();
    let checked = site.check().unwrap();
    assert_eq!((checked.files, checked.faults), (3, vec![]));
    assert_eq!(f.open(Trust::Untrusted).unwrap().check().unwrap().faults, vec![]);
    let all = site.check_all().unwrap();
    assert_eq!(all.files, 4);
    assert_eq!(all.faults.len(), 1, "{all:?}");
    assert_eq!(all.faults[0].0, "api/x.html");
    let options = Options {
        cache: Some(f.tmp.path().join("new-cache")),
        ..Options::default()
    };
    let fresh = Site::open(f.site(), Trust::Untrusted, options).unwrap();
    let e = fresh.check().unwrap_err().to_string();
    assert!(
        e.ends_with("no build recorded in the cache: build first, or check every file"),
        "{e}"
    );
    assert_eq!(fresh.check_all().unwrap().faults.len(), 1);
}

#[test]
fn nothing_changed_runs_nothing() {
    let f = Fixture::new();
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    assert_eq!(
        f.open(Trust::Untrusted).unwrap().build().unwrap(),
        Stats::default()
    );
    // touched, the same bytes: hashed, not read
    fs::write(f.site().join("a.md"), fs::read(f.site().join("a.md")).unwrap()).unwrap();
    assert_eq!(
        f.open(Trust::Untrusted).unwrap().build().unwrap(),
        Stats::default()
    );
}

/// Every setting the read consults is in the reads' settings: each field of
/// `[read]` and `[read.ipynb]`, the files they name, and `[media]` and
/// `[files]` (where the read finds the files a page names). A change to one
/// reads every page again, with a warm cache, as an empty one would; the
/// same config again reads nothing (DESIGN, "Keys").
#[test]
fn a_read_setting_changed_reads_every_page() {
    let f = Fixture::new();
    let site = f.site();
    fs::write(site.join("a.md"), "# A.B\n").unwrap();
    fs::write(site.join("q.wasm"), wat::parse_str(WASM_FILTER).unwrap()).unwrap();
    fs::write(site.join("m.yml"), "who: one\n").unwrap();
    fs::write(site.join("refs.json"), "[]\n").unwrap();
    fs::write(
        site.join("s.csl"),
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0"><info><title>S</title><id>s</id><updated>2000-01-01T00:00:00+00:00</updated></info><citation><layout><text variable="title"/></layout></citation></style>"#,
    )
    .unwrap();
    fs::create_dir(site.join("m")).unwrap();
    fs::create_dir(site.join("st")).unwrap();
    let build = |field: &str| {
        let config = format!("[site]\ntitle = \"T\"\n\n{field}\n");
        fs::write(f.site().join("parasite.toml"), config).unwrap();
        f.open(Trust::Untrusted).unwrap().build().unwrap()
    };
    build("");
    assert!(f.out("a/index.html").contains(r#"id="a.b""#));
    let fields = [
        "[read]\nfrom = \"markdown+gfm_auto_identifiers\"",
        "[read]\ndefault-image-extension = \"png\"",
        "[read]\nfilters = [{ wasm = \"q.wasm\" }]",
        "[read]\nbibliography = \"refs.json\"",
        "[read]\nbibliography = \"refs.json\"\ncsl = \"s.csl\"",
        "[read]\nmetadata-file = \"m.yml\"",
        "[read]\ninclude-roots = []",
        "[read.ipynb]\nfrom = \"ipynb\"",
        "[read.ipynb]\noutput = \"all\"",
        "[read.ipynb]\nkeep-inputs = true",
        "[read.ipynb]\ndisplay = true",
        "[media]\nm = \"m\"",
        "[files]\nst = \"st\"",
    ];
    for field in fields {
        assert_eq!(build(field).read, 3, "{field}");
        assert_eq!(build(field).read, 0, "{field}, again");
        if field.contains("gfm") {
            assert!(f.out("a/index.html").contains(r#"id="ab""#), "{field}");
        }
    }
    // a file a setting names, changed
    build("[read]\nmetadata-file = \"m.yml\"");
    fs::write(site.join("m.yml"), "who: two\n").unwrap();
    assert_eq!(build("[read]\nmetadata-file = \"m.yml\"").read, 3);
}

/// A relative link whose first segment holds a `:` would be read by a
/// browser as a URL of that scheme (`AB:CD/` is scheme `ab`): every
/// relative link para.site writes starts `./` then. A term, a category and
/// a page named so are linked from the overviews, the front page and the
/// archive; a name with a space is linked percent-encoded, as pandoc's
/// reader writes a link holding one.
#[test]
fn a_name_holding_a_colon_is_no_scheme() {
    let f = Fixture::blog(2);
    let site = f.site();
    fs::create_dir(site.join("posts/x:y")).unwrap();
    fs::write(
        site.join("posts/x:y/p.md"),
        "---\ntitle: P\ndate: 2001-01-01\ntags: [\"AB:CD\", \"a b\"]\n---\n\nText.\n",
    )
    .unwrap();
    fs::write(
        site.join("parasite.toml"),
        BLOG.replace("dir = \"pages\"", "dir = \"pages\"\nout = \"\"")
            .replace(
                "[files]",
                "[[nav]]\ntext = \"N\"\nhref = \"pages/n:m.md\"\n\n[files]",
            ),
    )
    .unwrap();
    fs::write(site.join("pages/n:m.md"), "# N\n").unwrap();
    let mut s = f.open(Trust::Untrusted).unwrap();
    s.build().unwrap();
    let has = |page: &str, all: &[&str]| {
        let text = f.out(page);
        for a in all {
            assert!(text.contains(a), "{page}: {a}\n{text}");
        }
        assert!(!text.contains("a b/"), "{page}\n{text}");
    };
    has(
        "tags/index.html",
        &[r#"href="./AB:CD/""#, r#"href="a%20b/""#, r#"href="../x:y/p/""#],
    );
    has("categories/index.html", &[r#"href="./x:y/""#]);
    has("index.html", &[r#"href="./x:y/p/""#, r#"href="./n:m/""#]);
    has(
        "x:y/p/index.html",
        &[r#"href="../../tags/AB:CD/""#, r#"href="../../tags/a%20b/""#],
    );
    assert!(f.site().join("output/tags/a b/index.html").is_file());
    assert!(f.out("sitemap-2001.xml").contains("/blog/x:y/p/"));
    assert_eq!(s.check().unwrap().faults, vec![]);
}

/// Every file under `dir`, from it, sorted.
fn files_under(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            match p.is_dir() {
                true => todo.push(p),
                false => found.push(p.strip_prefix(dir).unwrap().to_string_lossy().into_owned()),
            }
        }
    }
    found.sort();
    found
}

/// An output is skipped only when its key is unchanged and the file there
/// is the one para.site wrote (its size and time): built into another
/// directory holding files of the same names (another generator's, an
/// older build's), every output is written there; a file of ours replaced
/// behind para.site's back is written again; a file that is not ours is
/// never removed, even where one of ours was (DESIGN, "Keys").
#[test]
fn another_output_is_written_whole() {
    let f = Fixture::blog(10);
    let a = f.site().join("output");
    let b = f.tmp.path().join("b");
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    let ours = files_under(&a);
    for o in &ours {
        let p = b.join(o);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "another generator's").unwrap();
    }
    let into_b = || {
        f.open_with(Trust::Untrusted, Some(b.clone()))
            .unwrap()
            .build()
            .unwrap()
    };
    into_b();
    for o in &ours {
        assert!(
            fs::read(a.join(o)).unwrap() == fs::read(b.join(o)).unwrap(),
            "{o}"
        );
    }
    assert_eq!(into_b(), Stats::default());
    // one of ours replaced in place: written again, and only it
    fs::write(b.join("c/p3/index.html"), "edited by hand").unwrap();
    assert_eq!(into_b(), stats(0, 1, 1));
    let p3 = |d: &Path| fs::read(d.join("c/p3/index.html")).unwrap();
    assert!(p3(&a) == p3(&b));
    // a page gone whose file is no longer ours: the file stays
    fs::write(b.join("about/index.html"), "not ours").unwrap();
    fs::remove_file(f.site().join("pages/about.md")).unwrap();
    into_b();
    assert_eq!(
        fs::read_to_string(b.join("about/index.html")).unwrap(),
        "not ours"
    );
    // the index knows the last output's files alone: back in the first,
    // the page's old file there is left as files para.site never wrote are
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    assert!(a.join("about/index.html").exists());
}

/// The post graph's page as a page of the site (`[graph] page = "x.md"`):
/// rendered as any page, the viewer after its content, the page every
/// local graph links to, and not itself a node. Named but missing: a
/// warning, and no page.
#[test]
fn the_graph_page_is_a_page_of_the_site() {
    let f = Fixture::blog(3);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    let config = config.replace(
        "[graph]\n",
        "[graph]\npage = \"pages/graph.md\"\ndirectories = 1\n",
    );
    fs::write(f.site().join("parasite.toml"), &config).unwrap();
    fs::write(
        f.site().join("pages/graph.md"),
        "# The graph\n\nHow the posts link.\n",
    )
    .unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert!(warned(&site).is_empty(), "{:?}", warned(&site));
    assert_eq!(site.check().unwrap().faults, vec![]);
    let page = f.out("graph/index.html");
    let words = page.find("How the posts link.").unwrap();
    let viewer = page
        .find(r#"<div class="paragraphic" data-src="../graph.json"></div>"#)
        .unwrap();
    assert!(words < viewer, "{page}");
    assert!(
        page.contains(r#"<script src="https://cdnjs.cloudflare.com/ajax/libs/d3/7.9.0/d3.min.js"></script>"#)
    );
    assert!(
        page.contains(r#"<script src="../paragraphic.js"></script>"#),
        "{page}"
    );
    let post = f.out("c/p1/index.html");
    assert!(post.contains(r#"data-page="../../graph/""#), "{post}");
    let graph = f.out("graph.json");
    assert!(graph.contains(r#""about/index.html""#), "{graph}");
    assert!(!graph.contains(r#""graph/index.html""#), "{graph}");
    assert_eq!(
        f.open(Trust::Untrusted).unwrap().build().unwrap(),
        Stats::default()
    );

    // a page named that the site has not: no graph page, and why
    fs::remove_file(f.site().join("pages/graph.md")).unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    let want = "[graph] page `pages/graph.md`: no such page: the graph has none";
    assert_eq!(warned(&site), vec![want.to_string()]);
    assert!(!f.site().join("output/graph/index.html").exists());
    assert!(!f.out("c/p1/index.html").contains("data-page="));
}

/// DESIGN's test: one more post in a blog of 10 and of 1,000 runs the
/// same nodes: it is read, rendered and written, and so are the front
/// page, the archive's year, its tag's page and year, its category's page
/// and year, the overviews of the tags and of the categories (which list
/// every term's posts), the feed, the sitemap's piece of the year and
/// `graph.json`: 1 read, 12 renders, 12 writes. (The newest 5 are shown,
/// so both blogs have a page a year for the tag and the category.) A post
/// in two profiles (page and slides) is one read and one more render and
/// write: 1, 13, 13. An older post retitled (not among the newest): itself,
/// the three year pages listing it, the two overviews and `graph.json`: 1,
/// 7, 7. Apart from the nodes, the search step indexes the site again
/// (Pagefind sees the whole site) and writes the few files that changed.
#[test]
fn one_more_post_costs_the_same() {
    let mut counts = Vec::new();
    let mut two = Vec::new();
    let mut retitled = Vec::new();
    for n in [10, 1000] {
        let f = Fixture::blog(n);
        let mut site = f.open(Trust::Untrusted).unwrap();
        site.build().unwrap();
        f.post(n);
        counts.push(f.open(Trust::Untrusted).unwrap().build().unwrap());
        // and through the editor's door: no walk
        f.post(n + 1);
        counts.push(
            site.update(&[f.site().join(format!("posts/c/p{}.md", n + 1))])
                .unwrap(),
        );
        // (`site`, opened before p{n}, left it out of the index: build all)
        f.open(Trust::Untrusted).unwrap().build().unwrap();
        let text = fs::read_to_string(f.site().join(format!("posts/c/p{}.md", n + 1))).unwrap();
        let text = text.replacen("tags:", "format: [html, slides]\ntags:", 1);
        fs::write(f.site().join(format!("posts/c/p{}.md", n + 2)), text).unwrap();
        two.push(f.open(Trust::Untrusted).unwrap().build().unwrap());
        let p2 = f.site().join("posts/c/p2.md");
        let text = fs::read_to_string(&p2).unwrap();
        fs::write(&p2, text.replace("title: Post 2", "title: Post two")).unwrap();
        retitled.push(f.open(Trust::Untrusted).unwrap().build().unwrap());
        let overview = f.out("tags/index.html");
        assert!(
            overview.contains(r#"<h2><a href="t/">t</a></h2>"#)
                && overview.contains(r#"<a href="../c/p2/">2000-01-03 — Post two</a>"#),
            "{overview}"
        );
    }
    eprintln!("one more post: {counts:?}; in two profiles: {two:?}; retitled: {retitled:?}");
    let nodes = |s: &Stats| Stats { search: 0, ..*s };
    assert!(counts.iter().all(|c| nodes(c) == stats(1, 12, 12)), "{counts:?}");
    assert!(two.iter().all(|c| nodes(c) == stats(1, 13, 13)), "{two:?}");
    assert!(
        retitled.iter().all(|c| nodes(c) == stats(1, 7, 7)),
        "{retitled:?}"
    );
    // the search step: a few of Pagefind's files (the new page's fragment,
    // an index chunk or two, its meta and entry, the filters)
    let search = if cfg!(feature = "search") { 1..=8 } else { 0..=0 };
    assert!(
        counts.iter().chain(&two).all(|c| search.contains(&c.search)),
        "{counts:?}"
    );
}

/// The site's years (`{years}` in the footer) are one value derived from
/// the records: an undated page and every derived page show it, a dated
/// post its own year. A post inside the range costs the constant (above);
/// one in a new year renders and writes, besides itself and the nodes a
/// post always wakes, every page showing the range. In a blog of `y`
/// years, a post of a new year in its category (no tag): the undated page,
/// the front page, the archive and its `y + 1` years, the categories, the
/// category and its `y + 1` years, the tags, the tag and its `y` years,
/// the graph's and the search's pages; with the post itself, the feed, the
/// sitemap's new piece and its index and `graph.json`: `3y + 16` renders
/// and writes (19 in a blog of 10, of one year; 28 in one of 1,000, of
/// four), against 10 for a post inside the range. Removing it: the same
/// but for its page and its years' pages and sitemap piece, `3y + 12`.
#[test]
fn the_site_years_are_one_value() {
    for (n, y) in [(10, 1), (1000, 4)] {
        let f = Fixture::blog(n);
        let build = || f.open(Trust::Untrusted).unwrap().build().unwrap();
        build();
        let range = |page: &str| {
            let text = f.out(page);
            let at = text.find("© ").unwrap();
            text[at + "© ".len()..]
                .split('\n')
                .next()
                .unwrap()
                .trim()
                .to_string()
        };
        let all = if y == 1 {
            "2000".into()
        } else {
            format!("2000–{}", 1999 + y)
        };
        assert_eq!(range("about/index.html"), all);
        assert_eq!(range("archive/2000/index.html"), all);
        assert_eq!(range("c/p1/index.html"), "2000");
        let post = f.site().join("posts/c/new.md");
        fs::write(&post, "---\ntitle: New\ndate: 2100-01-01\n---\n").unwrap();
        // (the search page: a derived page, if this build has search)
        let search = usize::from(cfg!(feature = "search"));
        let wide = 3 * y + 15 + search;
        assert_eq!(build(), stats(1, wide, wide));
        assert_eq!(range("about/index.html"), "2000–2100");
        assert_eq!(range("c/new/index.html"), "2100");
        // the post holding the extreme gone: the range as it was
        fs::remove_file(&post).unwrap();
        let shown = 3 * y + 11 + search;
        assert_eq!(build(), stats(0, shown, shown));
        assert_eq!(range("about/index.html"), all);
    }
}

/// A post naming a file of the media directory: the file is copied, a
/// node of its own (a write), and nothing else runs for it: 1 read, 12
/// renders and 13 writes in a blog of 10 and of 1,000 (the image is new
/// with the post).
#[test]
fn one_more_post_naming_an_image_costs_the_same() {
    let mut counts = Vec::new();
    for n in [10, 1000] {
        let f = Fixture::blog(n);
        let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
        fs::write(
            f.site().join("parasite.toml"),
            format!("{config}\n[media]\nmedia = \"media\"\n"),
        )
        .unwrap();
        fs::create_dir(f.site().join("media")).unwrap();
        f.open(Trust::Untrusted).unwrap().build().unwrap();
        f.post(n);
        let post = f.site().join(format!("posts/c/p{n}.md"));
        let text = fs::read_to_string(&post).unwrap();
        fs::write(&post, format!("{text}\n![x](../../media/{n}.png)\n")).unwrap();
        fs::write(f.site().join(format!("media/{n}.png")), "PNG").unwrap();
        counts.push(f.open(Trust::Untrusted).unwrap().build().unwrap());
        let page = f.out(&format!("c/p{n}/index.html"));
        assert!(page.contains(&format!(r#"src="../../media/{n}.png""#)), "{page}");
        assert_eq!(f.out(&format!("media/{n}.png")), "PNG");
    }
    eprintln!("one more post naming an image: {counts:?}");
    assert!(
        counts
            .iter()
            .all(|c| Stats { search: 0, ..*c } == stats(1, 12, 13)),
        "{counts:?}"
    );
}

/// A notebook (pannb's transform built in, its image beside its page),
/// media by reference, a draft, and the small fields: toc, logo,
/// include-after, copyright, .nojekyll, MathJax's macros-file.
#[test]
fn notebooks_media_and_drafts() {
    let f = Fixture::blog(1);
    let site = f.site();
    let config = fs::read_to_string(site.join("parasite.toml"))
        .unwrap()
        .replace(
            "dir = \"posts\"\nlisted = true",
            "dir = \"posts\"\nlisted = true\next = [\".md\", \".ipynb\"]",
        )
        .replace(
            "[site]\n",
            "[site]\ncopyright = \"(c) {years}\"\nlogo = \"logo.svg\"\nnojekyll = true\n",
        );
    let config = format!(
        "{config}\n[media]\nmedia = \"media\"\nmedia_html = \"media\"\n\n[read.ipynb]\noutput = \"all\"\n\n[mathjax]\nmacros-file = \"macros.json\"\n\n[profiles.html]\ninclude-after = '<script src=\"https://example.org/a.js\"></script>'\n"
    );
    fs::write(site.join("parasite.toml"), config).unwrap();
    fs::write(site.join("macros.json"), r#"{"R": "{\\mathbb{R}}"}"#).unwrap();
    for d in ["media", "media_html", "img"] {
        fs::create_dir(site.join(d)).unwrap();
    }
    fs::write(site.join("media/a.png"), "A").unwrap();
    fs::write(site.join("media_html/b.html"), "<p>B</p>").unwrap();
    fs::write(site.join("media/unused.png"), "U").unwrap();
    fs::write(site.join("img/c.png"), "C").unwrap();
    fs::write(
        site.join("posts/c/m.md"),
        "---\ntitle: M\ndate: 2000-02-01\ntoc: true\n---\n\n# One\n\n![a](../../media/a.png) ![a](/media/a.png) [b](../../media/b.html) ![c](../../img/c.png)\n\n<video src=\"media/a.png\"></video>\n",
    )
    .unwrap();
    fs::write(
        site.join("posts/c/d.md"),
        "---\ntitle: D\ndate: 2000-03-01\ndraft: true\n---\n",
    )
    .unwrap();
    let png =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let nb = serde_json::json!({
        "nbformat": 4, "nbformat_minor": 5, "metadata": {},
        "cells": [
            {"cell_type": "raw", "metadata": {}, "source": "---\ntitle: Notebook\ndate: 2000-04-01\n---"},
            {"cell_type": "markdown", "metadata": {}, "source": "A \"quoted\" word.[^n]\n\n[^n]: The cell's note."},
            {"cell_type": "code", "execution_count": 1, "metadata": {}, "source": "print(1)", "outputs": [
                {"output_type": "execute_result", "execution_count": 1, "metadata": {},
                 "data": {"text/html": "<table><tr><td>cellvalue</td></tr></table>", "text/plain": "x"}},
                {"output_type": "display_data", "metadata": {}, "data": {"image/png": png, "text/plain": "fig"}}
            ]}
        ]
    });
    fs::write(site.join("posts/c/nb.ipynb"), nb.to_string()).unwrap();

    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    assert!(
        site.warnings().contains(&"1 drafts: not built".to_string()),
        "{:?}",
        site.warnings()
    );
    let out = f.site().join("output");
    assert!(!out.join("c/d").exists());
    assert!(!f.out("index.html").contains(">D<"));
    // media: by reference, from the page; an image elsewhere, by its hash
    assert_eq!(f.out("media/a.png"), "A");
    assert_eq!(f.out("media/b.html"), "<p>B</p>");
    assert!(!out.join("media/unused.png").exists());
    let m = f.out("c/m/index.html");
    assert!(
        m.contains(r#"src="../../media/a.png""#) && m.contains(r#"href="../../media/b.html""#),
        "{m}"
    );
    let c = format!("{}.png", "32096c2e0eff33d844ee6d675407ace18289357d");
    assert!(m.contains(&format!(r#"src="{c}""#)), "{m}");
    assert_eq!(f.out(&format!("c/m/{c}")), "C");
    assert!(m.contains(r#"id="TOC""#), "{m}");
    assert!(
        m.contains(r#"<img alt="A blog" class="d-inline-block align-top" id="logo" src="../../logo.svg" />"#),
        "{m}"
    );
    assert!(
        m.contains(r#"<script src="https://example.org/a.js"></script>"#),
        "{m}"
    );
    // the notebook: jupytext's front matter, the result read as HTML, the
    // code dropped, the image beside the page
    let nb = f.out("c/nb/index.html");
    assert!(nb.contains("<title>Notebook | A blog</title>"), "{nb}");
    assert!(
        nb.contains("<td>cellvalue</td>") && !nb.contains("print(1)"),
        "{nb}"
    );
    // its Markdown cells read with `smart` and `footnotes` by default
    assert!(nb.contains("A “quoted” word."), "{nb}");
    assert!(
        nb.contains(r##"href="#fn1""##) && nb.contains("The cell’s note."),
        "{nb}"
    );
    let img = fs::read_dir(out.join("c/nb")).unwrap().filter_map(|e| {
        let n = e.unwrap().file_name().into_string().unwrap();
        n.ends_with(".png").then_some(n)
    });
    let img: Vec<String> = img.collect();
    assert_eq!(img.len(), 1, "{img:?}");
    assert!(nb.contains(&format!(r#"src="{}""#, img[0])), "{nb}");
    assert!(f.out("rss.xml").contains("<copyright>(c) 2000</copyright>"));
    assert!(
        f.out("assets/js/mathjax-config.js")
            .contains(r#""R": "{\\mathbb{R}}""#)
    );
    assert!(out.join(".nojekyll").is_file());
    // nothing changed: nothing runs, nothing is copied again
    assert_eq!(
        f.open(Trust::Untrusted).unwrap().build().unwrap(),
        Stats::default()
    );
}

/// A notebook's output in several forms, read with the default `best`:
/// the form pandoc chooses for HTML (the HTML of a displayed table, not
/// its plain text), though the read is one for every profile.
#[test]
fn a_notebook_output_by_its_best_form() {
    let f = Fixture::blog(0);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    let config = config.replace("dir = \"pages\"", "dir = \"pages\"\next = [\".md\", \".ipynb\"]");
    fs::write(f.site().join("parasite.toml"), config).unwrap();
    let png =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let nb = serde_json::json!({
        "nbformat": 4, "nbformat_minor": 5, "metadata": {},
        "cells": [
            {"cell_type": "code", "execution_count": 1, "metadata": {}, "source": "display(t)", "outputs": [
                {"output_type": "display_data", "metadata": {},
                 "data": {"text/html": "<table><tr><td>shown</td></tr></table>", "text/plain": "<IPython.core.display.HTML object>"}},
                {"output_type": "execute_result", "execution_count": 1, "metadata": {},
                 "data": {"text/html": "<table><tr><td>result</td></tr></table>", "text/plain": "plain result"}},
                {"output_type": "display_data", "metadata": {}, "data": {"image/png": png, "text/plain": "<Figure>"}},
                {"output_type": "stream", "name": "stdout", "text": "\u{1b}[31mred\u{1b}[0m words"}
            ]}
        ]
    });
    fs::write(f.site().join("pages/nb.ipynb"), nb.to_string()).unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    let nb = f.out("nb/index.html");
    assert!(nb.contains("<td>shown</td>") && !nb.contains("IPython"), "{nb}");
    assert!(
        nb.contains("<td>result</td>") && !nb.contains("plain result"),
        "{nb}"
    );
    assert!(nb.contains(".png\"") && !nb.contains("Figure"), "{nb}");
    // escapes left out, as pandoc's `best` does
    assert!(nb.contains("red words") && !nb.contains("ansi-red"), "{nb}");
}

/// A PNG's signature and header, `w` by `h`: what a gallery reads of it.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([8, 2, 0, 0, 0]);
    b
}

/// A gallery (`::: {gallery=FOLDER}`): its folder's pictures in name order,
/// each linking to itself with its size, its `alt` its name made readable,
/// copied as media are; the lightbox written into the site and loaded by
/// that page alone. The folder's listing is the page's input: a picture
/// added costs that page's read, render and write and the picture's copy
/// (1, 1, 2) in a blog of 10 and of 1,000 posts; one removed, 1, 1, 1. A
/// folder outside the media directories: its pictures beside the page, by
/// their hash, the links too. A folder that is not there: the page's error.
#[test]
fn a_gallery_from_a_folder() {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for n in [10, 1000] {
        let f = Fixture::blog(n);
        let site = f.site();
        let config = fs::read_to_string(site.join("parasite.toml")).unwrap();
        fs::write(
            site.join("parasite.toml"),
            format!("{config}\n[media]\nmedia = \"media\"\n"),
        )
        .unwrap();
        fs::create_dir_all(site.join("media/photos")).unwrap();
        fs::create_dir_all(site.join("pages/trip")).unwrap();
        fs::write(site.join("media/photos/b_2.png"), png(40, 30)).unwrap();
        fs::write(site.join("media/photos/a-1.JPG.png"), png(30, 40)).unwrap();
        fs::write(site.join("media/photos/notes.txt"), "not a picture").unwrap();
        fs::write(site.join("media/photos/.hidden.png"), png(1, 1)).unwrap();
        fs::write(site.join("pages/trip/sea.png"), png(2, 1)).unwrap();
        fs::write(
            site.join("pages/photos.md"),
            "---\ntitle: Photos\n---\n\n::: {#pics gallery=/media/photos}\nThe summer's.\n:::\n",
        )
        .unwrap();
        fs::write(site.join("pages/trip.md"), "::: {gallery=trip}\n:::\n").unwrap();
        let build = || f.open(Trust::Untrusted).unwrap().build();
        build().unwrap();
        let mut opened = f.open(Trust::Untrusted).unwrap();
        assert_eq!(opened.build().unwrap(), Stats::default());
        assert_eq!(opened.check().unwrap().faults, vec![]);
        let page = f.out("photos/index.html");
        assert!(page.contains(r#"<div id="pics" class="gallery">"#), "{page}");
        let (said, a, b) = (
            page.find("The summer’s.").unwrap(),
            page.find(r#"<a href="../media/photos/a-1.JPG.png" data-pswp-width="30" data-pswp-height="40"><img src="../media/photos/a-1.JPG.png" loading="lazy" alt="a 1.JPG" /></a>"#),
            page.find(r#"alt="b 2""#),
        );
        assert!(a.is_some_and(|a| said < a) && a < b, "{page}");
        assert!(!page.contains("notes.txt") && !page.contains("hidden"), "{page}");
        assert_eq!(
            fs::read(site.join("output/media/photos/b_2.png")).unwrap(),
            png(40, 30)
        );
        // beside the page by its hash, the link and the picture alike
        let sea = format!("{}.png", sha1(&png(2, 1)));
        let trip = f.out("trip/index.html");
        assert!(
            trip.contains(&format!(
                r#"<a href="{sea}" data-pswp-width="2" data-pswp-height="1"><img src="{sea}""#
            )),
            "{trip}"
        );
        assert!(site.join("output/trip").join(&sea).is_file());
        // the lightbox: written once, loaded where a gallery is
        assert!(
            page.contains(r#"<script type="module" src="../assets/photoswipe/gallery.js"></script>"#),
            "{page}"
        );
        assert!(!f.out("c/p1/index.html").contains("photoswipe"));
        for a in [
            "gallery.js",
            "photoswipe.css",
            "photoswipe.esm.min.js",
            "photoswipe-lightbox.esm.min.js",
        ] {
            assert!(site.join("output/assets/photoswipe").join(a).is_file(), "{a}");
        }
        // a picture added; one removed
        fs::write(site.join("media/photos/c.png"), png(5, 5)).unwrap();
        added.push(build().unwrap());
        assert!(f.out("photos/index.html").contains(r#"alt="c""#));
        assert!(site.join("output/media/photos/c.png").is_file());
        fs::remove_file(site.join("media/photos/b_2.png")).unwrap();
        removed.push(build().unwrap());
        assert!(!f.out("photos/index.html").contains(r#"alt="b 2""#));
        // through the editor's door: the picture names its folder's page
        let mut opened = f.open(Trust::Untrusted).unwrap();
        fs::write(site.join("media/photos/e.png"), png(5, 5)).unwrap();
        let s = opened.update(&[site.join("media/photos/e.png")]).unwrap();
        assert_eq!(Stats { search: 0, ..s }, stats(1, 1, 2));
        // a folder that is not there
        fs::write(site.join("pages/gone.md"), "::: {gallery=nowhere}\n:::\n").unwrap();
        let e = build().err().unwrap().to_string();
        assert!(
            e.contains("pages/gone.md: gallery `nowhere`: no such folder in the site"),
            "{e}"
        );
    }
    eprintln!("a picture added: {added:?}; removed: {removed:?}");
    let nodes = |s: &Stats| Stats { search: 0, ..*s };
    assert!(added.iter().all(|c| nodes(c) == stats(1, 1, 2)), "{added:?}");
    assert!(removed.iter().all(|c| nodes(c) == stats(1, 1, 1)), "{removed:?}");
}

/// The SHA-1 of `bytes`, in hex.
fn sha1(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

/// A post's `subtitle` under its title wherever a listing shows a post as
/// more than a line: the front page (its cards and its list), in both
/// themes, and a listing in a page; absent when it has none.
#[test]
fn a_subtitle_in_listings() {
    for theme in ["bootblog4", "para"] {
        let f = Fixture::blog(3);
        let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
        let with = format!("feed = true\ntheme = \"{theme}\"\ngrid = 1");
        fs::write(
            f.site().join("parasite.toml"),
            config.replace("feed = true", &with),
        )
        .unwrap();
        for i in [1, 2] {
            let text = format!(
                "---\ntitle: Post {i}\nsubtitle: The *sub* {i}\ndate: 2000-01-0{}\n---\n\nText.\n",
                i + 1
            );
            fs::write(f.site().join(format!("posts/c/p{i}.md")), text).unwrap();
        }
        fs::write(
            f.site().join("pages/list.md"),
            "---\ntitle: List\nlisting:\n  contents: \"/posts/c/*.md\"\n---\n",
        )
        .unwrap();
        let mut site = f.open(Trust::Untrusted).unwrap();
        site.build().unwrap();
        assert_eq!(site.check().unwrap().faults, vec![], "{theme}");
        let front = f.out("index.html");
        // the card (the newest) and the list
        for i in [1, 2] {
            assert!(front.contains(&format!("The sub {i}")), "{theme}: {front}");
        }
        assert_eq!(front.matches("The sub").count(), 2, "{theme}: {front}");
        let list = f.out("list/index.html");
        assert!(list.contains("The sub 2"), "{theme}: {list}");
    }
}

/// The feed at the file its readers subscribe to, linked from every page.
#[test]
fn feed_file() {
    let f = Fixture::blog(2);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    let config = config.replace("feed = true", "feed = true\nfeed-file = \"index.xml\"");
    fs::write(f.site().join("parasite.toml"), config).unwrap();
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    assert!(f.out("index.xml").contains("<item>"));
    assert!(!f.site().join("output/rss.xml").exists());
    let post = f.out("c/p1/index.html");
    assert!(post.contains(r#"href="../../index.xml""#), "{post}");
    // in both themes, and never to a feed not written (a site of no posts)
    for theme in ["bootblog4", "para"] {
        let f = Fixture::blog(2);
        let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
        let named = format!("feed = true\nfeed-file = \"index.xml\"\ntheme = \"{theme}\"");
        fs::write(
            f.site().join("parasite.toml"),
            config.replace("feed = true", &named),
        )
        .unwrap();
        f.open(Trust::Untrusted).unwrap().build().unwrap();
        let post = f.out("c/p1/index.html");
        assert!(post.contains(r#"href="../../index.xml""#), "{theme}: {post}");
        assert!(!post.contains("rss.xml"), "{theme}: {post}");
        let empty = Fixture::blog(0);
        let config = fs::read_to_string(empty.site().join("parasite.toml")).unwrap();
        let config = config.replace("feed = true", &format!("feed = true\ntheme = \"{theme}\""));
        fs::write(empty.site().join("parasite.toml"), config).unwrap();
        empty.open(Trust::Untrusted).unwrap().build().unwrap();
        assert!(!empty.site().join("output/rss.xml").exists());
        let about = empty.out("about/index.html");
        assert!(!about.contains("application/rss+xml"), "{theme}: {about}");
        // the first post writes the feed, and the page links to it
        empty.post(0);
        empty.open(Trust::Untrusted).unwrap().build().unwrap();
        let about = empty.out("about/index.html");
        assert!(about.contains(r#"href="../rss.xml""#), "{theme}: {about}");
    }
}

/// A profile's metadata file: its keys under a page's own, in that
/// profile's outputs; a change to it renders its pages again.
#[test]
fn a_profile_metadata_file() {
    let f = Fixture::blog(2);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    let config = format!("{config}\n[profiles.html]\nmetadata-file = \"m.yml\"\n");
    fs::write(f.site().join("parasite.toml"), config).unwrap();
    fs::write(f.site().join("m.yml"), "subtitle: From the file\n").unwrap();
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    let post = f.out("c/p1/index.html");
    assert!(post.contains("From the file"), "{post}");
    fs::write(f.site().join("m.yml"), "subtitle: Changed\n").unwrap();
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    assert!(f.out("c/p1/index.html").contains("Changed"));
}

/// Open Graph's image: the page's `image`, or else its first that is a
/// file of the site, with its alt text; its description: `description`,
/// else `abstract`'s opening sentences, else none (the site's only on the
/// front page);
/// a deck's the same tags as the page's, in both themes.
#[test]
fn open_graph_image() {
    for theme in ["bootblog4", "para"] {
        open_graph(theme);
    }
}

fn open_graph(theme: &str) {
    let f = Fixture::blog(0);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    let with = format!("feed = true\nopen-graph = true\ndescription = \"The site\"\ntheme = \"{theme}\"");
    let config = config.replace("feed = true", &with);
    // (reveal.js's template is the `para` theme's)
    let deck = match theme {
        "para" => {
            "[profiles.deck]\nwriter = \"revealjs\"\ntemplate = \"revealjs.html\"\nfile = \"deck.html\"\n"
        }
        _ => "",
    };
    let decks: &[&str] = match theme {
        "para" => &["c/later/present.html", "c/later/deck.html"],
        _ => &["c/later/present.html"],
    };
    fs::write(f.site().join("parasite.toml"), format!("{config}\n{deck}")).unwrap();
    fs::create_dir_all(f.site().join("static/img")).unwrap();
    for i in ["a", "b"] {
        fs::write(f.site().join(format!("static/img/{i}.png")), "PNG").unwrap();
    }
    let post = |name: &str, image: &str| {
        let text = format!(
            "---\ntitle: {name}\ndate: 2000-01-01\n{image}---\n\n![A](../../static/img/a.png){{fig-alt='A \"q\"'}}\n"
        );
        fs::write(f.site().join(format!("posts/c/{name}.md")), text).unwrap();
    };
    post("first", "");
    // an author's description is whole, however long
    let own = "Its own, ".to_string() + &"written by its author at length. ".repeat(8);
    let own = own.trim_end();
    post(
        "chosen",
        &format!("image: ../../static/img/b.png\ndescription: {own}\ntags: [t]\n"),
    );
    // a first image that is no file of the site (a figure a filter fills);
    // an abstract of two paragraphs, the first over 200 characters
    let second = "The second sentence says a little more about the post, enough to make the preview long.";
    let third = "The third sentence goes on further still and pushes the text past the bound of two hundred characters.";
    let text = format!(
        "---\ntitle: later\ndate: 2000-01-01\nabstract: |\n  An *abstract*, \"quoted\". {second}\n  {third}\n\n  Two.\nformat: [html, slides, deck]\n---\n\n![Fig](#fig-x)\n\n![B](../../static/img/b.png)\n"
    );
    let text = match theme {
        "para" => text,
        _ => text.replace(", deck]", "]"),
    };
    fs::write(f.site().join("posts/c/later.md"), text).unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![], "{theme}");
    let tag = |page: &str, property: &str| {
        let page = f.out(page);
        let attr = if property.starts_with("og:") {
            "property"
        } else {
            "name"
        };
        let at = (page.find(&format!(r#"<meta {attr}="{property}" content=""#)))
            .unwrap_or_else(|| panic!("{theme}: {property}: {page}"));
        page[at..].split('"').nth(3).unwrap().to_string()
    };
    let og = |name: &str| tag(&format!("c/{name}/index.html"), "og:image");
    assert_eq!(og("first"), "https://example.org/blog/img/a.png");
    assert_eq!(og("chosen"), "https://example.org/blog/img/b.png");
    assert_eq!(og("later"), "https://example.org/blog/img/b.png");
    // its alt text in the attribute's quotes
    let first = f.out("c/first/index.html");
    assert!(
        first.contains(r#"<meta property="og:image:alt" content="A &quot;q&quot;" />"#),
        "{first}"
    );
    // its description, both tags: its own, its abstract's, else none;
    // the site's on the front page only (not a term's, the archive's)
    let name = |page: &str| tag(page, "og:description") + "|" + &tag(page, "description");
    // the abstract's opening sentences within 200 characters
    let abstract_ = format!("An abstract, “quoted”. {second}");
    assert_eq!(name("c/chosen/index.html"), format!("{own}|{own}"));
    assert_eq!(name("c/later/index.html"), format!("{abstract_}|{abstract_}"));
    // the page's abstract (shown by `para`) is whole
    let later = f.out("c/later/index.html");
    let whole = later.contains("pushes") && later.contains("Two.");
    assert!(whole || theme != "para", "{theme}: {later}");
    assert_eq!(name("index.html"), "The site|The site");
    for page in ["c/first/index.html", "tags/t/index.html", "archive/index.html"] {
        let page = f.out(page);
        assert!(!page.contains("description\""), "{theme}: {page}");
    }
    // nor in the front page's list (a post without one shows none)
    assert_eq!(f.out("index.html").matches("The site").count(), 2, "{theme}");
    // the feed: the site's for its channel, an item's own or none
    let feed = f.out("rss.xml");
    assert_eq!(feed.matches("<description>").count(), 2, "{feed}");
    assert!(feed.contains("<description>The site</description>"), "{feed}");
    assert!(
        feed.contains(&format!("<description>{own}</description>")),
        "{feed}"
    );
    // the decks: the page's tags
    for deck in decks {
        assert_eq!(tag(deck, "og:image"), "https://example.org/blog/img/b.png");
        assert_eq!(tag(deck, "og:description"), abstract_);
        assert!(tag(deck, "og:title").starts_with("later"), "{deck}");
    }
}

/// A profile whose pages are files, `{stem}.html` (a site of talks, each a file).
#[test]
fn pages_at_stem_html() {
    let f = Fixture::blog(2);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    fs::write(
        f.site().join("parasite.toml"),
        format!("{config}\n[profiles.html]\nfile = \"{{stem}}.html\"\n"),
    )
    .unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    let p1 = f.out("c/p1.html");
    assert!(p1.contains(r#"href="../c/p0.html""#), "{p1}");
    assert!(f.site().join("output/about.html").is_file());
    assert!(f.out("index.html").contains(r#"href="c/p1.html""#));
}

/// A reveal.js deck beside its article (a site's talks): its
/// file `{stem}-slides.html`, pandoc's writer with the page's options
/// (Quarto's names), reveal.js copied in once; valid XHTML. One more talk
/// costs its read and its two outputs.
#[test]
fn a_deck_beside_its_article() {
    const CONFIG: &str = r#"[site]
title = "Talks"
theme = "para"
date-format = "D MMMM YYYY"

[profiles.html]
file = "{stem}.html"

[profiles.revealjs]
writer = "revealjs"
template = "revealjs.html"
file = "{stem}-slides.html"
"#;
    let f = Fixture::new();
    let site = f.site();
    fs::write(site.join("parasite.toml"), CONFIG).unwrap();
    let talk = |name: &str| {
        let text = "---\ntitle: A talk\ndate: 2026-10-20T02:13\nformat:\n  html:\n    include-in-header:\n      - text: |\n          <style>div.notes { display: none; }</style>\n  revealjs:\n    slide-level: 2\n    slide-number: true\n    width: 1280\n---\n\n::: {.content-hidden when-format=\"revealjs\"}\nThe article only.\n:::\n\n# Part\n\n## A slide {.smaller}\n\nText.\n\n::: notes\nSaid.\n:::\n";
        fs::write(site.join(format!("talks/{name}.md")), text).unwrap();
    };
    fs::create_dir_all(site.join("talks")).unwrap();
    talk("a");
    let mut s = f.open(Trust::Untrusted).unwrap();
    s.build().unwrap();
    assert_eq!(s.check().unwrap().faults, vec![]);
    let deck = f.out("talks/a-slides.html");
    assert!(
        deck.contains(r#"<script src="../assets/revealjs/dist/reveal.js"></script>"#),
        "{deck}"
    );
    assert!(
        deck.contains("slideNumber: 'c/t',") && deck.contains("width: 1280,"),
        "{deck}"
    );
    assert!(deck.contains(r#"class="slide level2 smaller""#), "{deck}");
    assert!(deck.contains(r#"<p class="date">20 October 2026</p>"#), "{deck}");
    assert!(!deck.contains("The article only."), "{deck}");
    let article = f.out("talks/a.html");
    assert!(
        article.contains("<style>div.notes { display: none; }</style>"),
        "{article}"
    );
    assert!(
        article.contains(r#"<a href="a-slides.html">revealjs</a>"#),
        "{article}"
    );
    assert!(site.join("output/assets/revealjs/dist/plugin/notes.js").is_file());
    talk("b");
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(1, 2, 2));
    // a profile's own `output-file` (a note with a deck): the article
    // there, and linked there; the deck at the source's name
    let text = "---\ntitle: D\nformat:\n  revealjs:\n    min-scale: 0.1\n  html:\n    output-file: d-article.html\n---\n\n# S\n";
    fs::write(site.join("talks/d.md"), text).unwrap();
    fs::write(site.join("talks/e.md"), "# E\n\n[D](d.md)\n").unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(2, 3, 3));
    let article = f.out("talks/d-article.html");
    assert!(
        article.contains(r#"<a href="d-slides.html">revealjs</a>"#),
        "{article}"
    );
    let deck = f.out("talks/d-slides.html");
    assert!(deck.contains("minScale: 0.1,"), "{deck}");
    let e = f.out("talks/e.html");
    assert!(e.contains(r#"<a href="../talks/d-article.html">D</a>"#), "{e}");
}

#[test]
fn a_blog() {
    let f = Fixture::blog(12);
    fs::create_dir_all(f.site().join("static/img")).unwrap();
    fs::write(f.site().join("static/img/x.png"), "PNG").unwrap();
    // the site's own HTML, copied as it is: not checked
    fs::write(f.site().join("static/raw.html"), "<p>raw<br></p>").unwrap();
    fs::write(f.site().join("pages/404.md"), "# Not here\n").unwrap();
    fs::write(
        f.site().join("posts/undated.md"),
        "---\ntitle: When\ntags: [u]\nformat: [html, slides]\n---\n",
    )
    .unwrap();
    // unlisted: built at its URL, shown nowhere else
    fs::write(
        f.site().join("posts/c/hidden.md"),
        "---\ntitle: Hidden\ndate: 2000-01-09\ntags: [t]\nunlisted: true\n---\n\nHush.\n",
    )
    .unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    assert_eq!(
        warned(&site),
        ["1 posts have no date (YYYY-MM-DD…): in no listing"]
    );
    // `404.html` links from the site's path, its `url`'s
    let missing = f.out("404.html");
    assert!(
        missing.contains(r#"href="/blog/assets/css/all-nocdn.css""#),
        "{missing}"
    );
    // again: nothing, the search step included
    assert_eq!(
        f.open(Trust::Untrusted).unwrap().build().unwrap(),
        Stats::default()
    );
    let mut outputs = Vec::new();
    let out = f.site().join("output");
    let mut todo = vec![out.clone()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            match p.is_dir() {
                true => todo.push(p),
                false => outputs.push(p.strip_prefix(&out).unwrap().to_str().unwrap().to_string()),
            }
        }
    }
    outputs.sort();
    // Pagefind's files, named by their content's hash
    let (search, mut outputs): (Vec<String>, Vec<String>) =
        outputs.into_iter().partition(|o| o.starts_with("pagefind/"));
    outputs.sort();
    let searched = cfg!(feature = "search");
    for f in [
        "pagefind-entry.json",
        "pagefind-ui.js",
        "pagefind-ui.css",
        "wasm.en.pagefind",
    ]
    .into_iter()
    .filter(|_| searched)
    {
        assert!(search.contains(&format!("pagefind/{f}")), "{search:?}");
    }
    // a fragment a page: the posts, the dated and the undated, and the pages
    let fragments = search.iter().filter(|f| f.starts_with("pagefind/fragment/"));
    assert_eq!(
        fragments.count(),
        if searched { 12 + 1 + 2 } else { 0 },
        "{search:?}"
    );
    if searched {
        let entry = f.out("pagefind/pagefind-entry.json");
        assert!(entry.contains(r#""page_count":15"#), "{entry}");
    }
    let mut want = vec![
        "404.html",
        "about/index.html",
        "archive/2000/index.html",
        "archive/index.html",
        "assets/css/all-nocdn.css",
        "categories/c/2000/index.html",
        "categories/c/index.html",
        "categories/index.html",
        "c/hidden/index.html",
        "graph.json",
        "graph/index.html",
        "img/x.png",
        "index.html",
        "paragraphic-local.js",
        "paragraphic.css",
        "paragraphic.js",
        "raw.html",
        "robots.txt",
        "rss.xml",
        "search/index.html",
        "sitemap-2000.xml",
        "sitemap-undated.xml",
        "sitemap.xml",
        "tags/index.html",
        "tags/t/2000/index.html",
        "tags/t/index.html",
        "undated/index.html",
        "undated/present.html",
    ];
    want.retain(|o| searched || *o != "search/index.html");
    let posts: Vec<String> = (0..12).map(|i| format!("c/p{i}/index.html")).collect();
    want.extend(posts.iter().map(String::as_str));
    want.sort();
    assert_eq!(outputs, want);

    for o in [
        "index.html",
        "rss.xml",
        "sitemap-2000.xml",
        "tags/t/index.html",
        "archive/2000/index.html",
        "graph.json",
    ] {
        assert!(!f.out(o).contains("hidden"), "{o}: {}", f.out(o));
    }
    let front = f.out("index.html");
    assert!(
        front.contains(r#"<a href="c/p11/" class="u-url">Post 11</a>"#),
        "{front}"
    );
    assert!(!front.contains("Post 6<"), "{front}");
    assert!(
        front.contains(r#"<a href="archive/" rel="next">Older posts</a>"#),
        "{front}"
    );
    assert!(front.contains("<title>A blog</title>"), "{front}");
    assert!(front.contains(r#"<script src="./paragraphic-local.js" data-src="./graph.json""#));
    if searched {
        assert!(front.contains(r#"action="./search/" role="search""#), "{front}");
        let search = f.out("search/index.html");
        assert!(search.contains(r#"<link rel="stylesheet" href="../pagefind/pagefind-ui.css" />"#));
        assert!(
            search.contains("new URL('../pagefind/', document.baseURI)"),
            "{search}"
        );
    }
    assert!(f.out("graph/index.html").contains(r#"data-src="../graph.json""#));
    // the post graph: the dated and undated posts, each linking to the one before
    let graph: serde_json::Value = serde_json::from_str(&f.out("graph.json")).unwrap();
    let nodes = graph["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 13);
    assert_eq!(nodes[0]["id"], "c/p0/index.html");
    assert_eq!(nodes[0]["title"], "Post 0");
    assert_eq!(nodes[0]["categories"], serde_json::json!(["t"]));
    assert_eq!(graph["groups"], serde_json::json!(["t", "u"]));
    let links = graph["links"].as_array().unwrap();
    assert_eq!(links.len(), 11, "{links:?}");
    assert_eq!(
        links[0],
        serde_json::json!({"source": "c/p1/index.html", "target": "c/p0/index.html", "count": 1})
    );
    assert!(front.contains("© 2000"), "{front}");
    let post = f.out("c/p3/index.html");
    assert!(post.contains(r#"href="../../tags/t/" rel="tag">t</a>"#), "{post}");
    assert!(
        post.contains(r#"<a href="../../archive/" class="dropdown-item">Archive</a>"#),
        "{post}"
    );
    assert!(
        post.contains(r#"<a href="https://example.org" class="dropdown-item">"#),
        "{post}"
    );
    assert!(
        post.contains(r#"<a href="../../" class="nav-link">Home</a>"#),
        "{post}"
    );
    let year = f.out("tags/t/2000/index.html");
    assert!(year.contains("<h2>January</h2>"), "{year}");
    assert!(
        year.contains(r#"href="../../../c/p0/">2000-01-01 — Post 0</a>"#),
        "{year}"
    );
    let tag = f.out("tags/t/index.html");
    assert!(tag.contains(r#"<a href="2000/">2000</a>"#), "{tag}");
    let rss = f.out("rss.xml");
    assert_eq!(rss.matches("<item>").count(), 5, "{rss}");
    assert!(
        rss.contains("<link>https://example.org/blog/c/p11/</link>"),
        "{rss}"
    );
    assert!(
        rss.contains("<pubDate>12 Jan 2000 00:00:00 +0000</pubDate>"),
        "{rss}"
    );
    let map = f.out("sitemap-undated.xml");
    assert!(
        map.contains("<loc>https://example.org/blog/about/</loc>"),
        "{map}"
    );
    // the front page in it, the error page not
    assert!(map.contains("<loc>https://example.org/blog/</loc>"), "{map}");
    assert!(!map.contains("404"), "{map}");
    assert_eq!(
        f.out("robots.txt"),
        "Sitemap: https://example.org/blog/sitemap.xml\n"
    );
    for xml in ["rss.xml", "sitemap.xml", "sitemap-2000.xml"] {
        parasite::check::xhtml(&f.out(xml)).unwrap();
    }
    // a static file changed: copied again, nothing else
    fs::write(f.site().join("static/img/x.png"), "PNG2").unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 0, 1));
    assert_eq!(f.out("img/x.png"), "PNG2");
    // the site's own robots.txt is written in place of ours
    let robots = "User-Agent: *\nDisallow: /x/\n";
    fs::write(f.site().join("static/robots.txt"), robots).unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 0, 1));
    assert_eq!(f.out("robots.txt"), robots);
    // a tag that would leave the output: left out, with a warning
    fs::write(
        f.site().join("posts/c/p0.md"),
        "---\ndate: 2000-01-01\ntags: [\"..\", ok]\n---\n",
    )
    .unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert!(
        site.warnings().iter().any(|w| w.starts_with("1 tags are empty")),
        "{:?}",
        site.warnings()
    );
    assert!(f.site().join("output/tags/ok/index.html").is_file());
}

/// A wasm filter, as text: every `q` of the document made `Q`.
const WASM_FILTER: &str = r#"(module
  (import "wasi_snapshot_preview1" "fd_read" (func $read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func (export "_start") (local $n i32) (local $i i32)
    (loop $more
      (i32.store (i32.const 0) (i32.const 64))
      (i32.store (i32.const 4) (i32.const 65000))
      (drop (call $read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 8)))
      (local.set $n (i32.load (i32.const 8)))
      (if (i32.gt_u (local.get $n) (i32.const 0)) (then
        (local.set $i (i32.const 0))
        (block $done (loop $each
          (br_if $done (i32.ge_u (local.get $i) (local.get $n)))
          (if (i32.eq (i32.load8_u (i32.add (i32.const 64) (local.get $i))) (i32.const 113))
            (then (i32.store8 (i32.add (i32.const 64) (local.get $i)) (i32.const 81))))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br $each)))
        (i32.store (i32.const 4) (local.get $n))
        (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))
        (br $more))))))"#;

/// Profiles, content per profile, the filters of each kind under each
/// trust, citeproc and MathJax.
#[test]
fn profiles_and_filters() {
    let f = Fixture::blog(1);
    let site = f.site();
    let config = format!(
        r#"{BLOG}
[read]
filters = [{{ wasm = "f/q.wasm" }}, {{ lua = "f/l.lua" }}, {{ quarto = "f/ql.lua" }}, {{ external = "f/ext.sh" }}]
bibliography = "refs.yaml"
metadata-file = "m.yml"

[filters]
"here.sh" = {{ external = "f/ext.sh" }}

[profiles.html]
label = "Report"
css = ["https://example.org/x.css"]
email-obfuscation = "javascript"
filters = [{{ external = "f/ext.sh" }}]

[profiles.slides.filters]

[profiles.pdf]
writer = "pdf"

[mathjax]
tex.packages = ["physics"]
"#
    )
    .replace("[profiles.slides.filters]\n", "");
    fs::write(site.join("parasite.toml"), config).unwrap();
    fs::create_dir(site.join("f")).unwrap();
    fs::write(site.join("f/q.wasm"), wat::parse_str(WASM_FILTER).unwrap()).unwrap();
    // a Lua filter (pandoc's: no `quarto`), and one written for Quarto
    // (behind the shim of its API), which sees the metadata file's keys
    fs::write(
        site.join("f/l.lua"),
        "function Str(s) if s.text == 'lua' and quarto == nil then return pandoc.Str('LUA') end end\n",
    )
    .unwrap();
    fs::write(
        site.join("f/ql.lua"),
        "function Pandoc(d)\n\
           local name = function(p) return p:match('[^/]*$') end\n\
           local by = pandoc.utils.stringify(d.meta.who or '')\n\
           local mark = by .. '-' .. name(quarto.doc.input_file) .. '-' .. name(quarto.project.directory)\n\
           d.blocks:insert(pandoc.Para({ pandoc.Str('read-by-' .. mark) }))\n\
           return d\n\
         end\n",
    )
    .unwrap();
    fs::write(site.join("m.yml"), "who: Meta\n").unwrap();
    // (each run marks the first mark left with the directory it runs in)
    fs::write(
        site.join("f/ext.sh"),
        "#!/bin/sh\nexec sed \"s/extmark/EXT-$(basename \"$PWD\")/\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(site.join("f/ext.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(
        site.join("refs.yaml"),
        "---\nreferences:\n- id: doe\n  type: book\n  title: The Book\n  author: [{family: Doe, given: Jane}]\n  issued: [{year: 2020}]\n---\n",
    )
    .unwrap();
    fs::write(
        site.join("posts/c/two.md"),
        "---\ntitle: Two\ndate: 2001-01-01\nformat:\n  html: default\n  slides:\n    metadata:\n      author: Slide Author\nnocite: |\n  @*\nfilters: [here.sh]\n---\n\n# One\n\nquiet lua extmark extmark extmark $x^2$ <me@example.org>\n\n::: {.content-visible when-format=\"html\"}\nonly-html\n:::\n\n::: {.content-hidden when-format=\"html\"}\nonly-slides\n:::\n",
    )
    .unwrap();

    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    let mut warnings = warned(&site);
    warnings.sort();
    let programs = match cfg!(feature = "subprocess") {
        true => "an untrusted site cannot run programs",
        false => "this build cannot run programs",
    };
    assert_eq!(
        warnings,
        [
            format!("filters.\"here.sh\": filter `f/ext.sh`: {programs}: skipped"),
            format!("profile `html`: filter `f/ext.sh`: {programs}: skipped"),
            format!("profile `pdf`: PDF: {programs}: skipped"),
            format!("read: filter `f/ext.sh`: {programs}: skipped"),
            "read: filter `f/l.lua`: an untrusted site's Lua filters are not run: skipped".into(),
            "read: filter `f/ql.lua`: an untrusted site's Lua filters are not run: skipped".into(),
        ]
    );
    let page = f.out("c/two/index.html");
    let slides = f.out("c/two/present.html");
    for (out, mine, other) in [
        (&page, "only-html", "only-slides"),
        (&slides, "only-slides", "only-html"),
    ] {
        assert!(out.contains(mine) && !out.contains(other), "{out}");
        assert!(out.contains("Quiet lua extmark extmark extmark"), "{out}");
        assert!(out.contains(r#"\(x^2\)"#), "{out}");
        assert!(
            out.contains(r#"<script src="../../assets/js/mathjax-config.js"></script>"#),
            "{out}"
        );
        assert!(out.contains("Doe, Jane"), "{out}");
    }
    assert!(page.contains(r#"<a href="present.html">Slides</a>"#), "{page}");
    // the address by a script (a comment to XML: the check passes), in
    // the profile that asks
    assert!(
        page.contains("document.write") && !page.contains("me@example"),
        "{page}"
    );
    assert!(slides.contains(r#"href="mailto:me@example.org""#), "{slides}");
    assert!(page.contains(r#"href="https://example.org/x.css""#), "{page}");
    assert!(slides.contains(r#"<a href="./">Report</a>"#), "{slides}");
    assert!(
        slides.contains("Slide Author") && !page.contains("Slide Author"),
        "{slides}"
    );
    assert!(slides.contains(r#"class="slide"#), "{slides}");
    assert!(f.out("assets/js/mathjax-config.js").contains(r#""physics""#));
    // the post graph's citations: what the bibliography has (`nocite: @*`)
    let graph: serde_json::Value = serde_json::from_str(&f.out("graph.json")).unwrap();
    let two = &graph["nodes"][1];
    assert_eq!(two["id"], "c/two/index.html");
    assert_eq!(two["citations"], serde_json::json!(["doe"]));
    assert_eq!(two["sources"], serde_json::json!(["cite:doe"]));
    // the other post, in its collection's profile only
    assert!(!f.site().join("output/c/p0/present.html").exists());

    // trusted: the Lua filter, and the program if this build runs them
    let mut site = f.open(Trust::Trusted).unwrap();
    site.build().unwrap();
    let page = f.out("c/two/index.html");
    assert!(page.contains("Quiet LUA"), "{page}");
    if cfg!(all(unix, feature = "subprocess")) {
        // the read's and the profile's in the site's directory (the
        // Python generator's), the page's own in its (Quarto's)
        let here = site
            .output()
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy();
        let marks = format!("EXT-{here} EXT-c EXT-{here}");
        assert!(page.contains(&marks), "{page}");
        assert!(page.contains(&format!("read-by-Meta-two.md-{here}")), "{page}");
        // (the PDF profile is made: no page asks for it)
        assert!(warned(&site).is_empty(), "{:?}", warned(&site));
        // each where its `cwd` says: the read's in the page's directory,
        // the page's own in the site's
        let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
        let config = config
            .replace(
                r#"{ external = "f/ext.sh" }]
bibliography"#,
                r#"{ external = "f/ext.sh", cwd = "page" }]
bibliography"#,
            )
            .replace(
                r#""here.sh" = { external = "f/ext.sh" }"#,
                r#""here.sh" = { external = "f/ext.sh", cwd = "site" }"#,
            );
        fs::write(f.site().join("parasite.toml"), config).unwrap();
        f.open(Trust::Trusted).unwrap().build().unwrap();
        let page = f.out("c/two/index.html");
        let marks = format!("EXT-c EXT-{here} EXT-{here}");
        assert!(page.contains(&marks), "{page}");
    }
}

#[test]
fn a_change_stops_where_its_value_does() {
    let f = Fixture::new();
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    // the text: that page alone (its record is the same)
    let a = |title: &str, date: &str| {
        let text = format!("---\ntitle: {title}\n{date}---\n\nOther words.\n");
        fs::write(f.site().join("a.md"), text).unwrap();
    };
    a("First", "date: 2026-12-09\n");
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(1, 1, 1));
    // the title: not the pages linking to it
    a("Second", "date: 2026-12-09\n");
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(1, 1, 1));
    // the date, the site's only one: the site's years, shown by the
    // others (rendered; no footer here, so the same bytes)
    a("Second", "");
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(1, 3, 1));
    // a site input: every page, nothing read
    fs::write(f.site().join("parasite.toml"), "[site]\ntitle = \"New\"\n").unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 3, 3));
    // a page removed: its output too; its linkers render again (the link
    // is left as written)
    fs::remove_file(f.site().join("a.md")).unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 2, 2));
    assert!(!f.site().join("output/a/index.html").exists());
    // the output removed: written again, nothing read
    fs::remove_dir_all(f.site().join("output")).unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 3, 3));
}

/// The accessibility test's fixture (`scripts/a11y/site`: callouts, a
/// sidebar, menus, search) builds valid XHTML in both built-in themes.
#[test]
fn both_themes_build_the_a11y_fixture() {
    for theme in ["para", "bootblog4"] {
        let tmp = tempfile::tempdir().unwrap();
        let f = Fixture { tmp };
        copy(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/a11y/site"),
            &f.site(),
        );
        let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
        let config = config.replace("theme = \"para\"", &format!("theme = \"{theme}\""));
        fs::write(f.site().join("parasite.toml"), config).unwrap();
        fs::write(f.site().join("404.md"), "# Not here\n\nTry [home](content.md).\n").unwrap();
        let mut site = f.open(Trust::Untrusted).unwrap();
        site.build().unwrap();
        assert_eq!(site.check().unwrap().faults, vec![]);
        let home = f.out("content/index.html");
        let index = f.out("index.html");
        // the front page's two posts, as cards in bootblog4, the preview
        // copied by reference
        assert_eq!(f.out("img/card.svg").len(), 184);
        // a gallery, its pictures copied by reference, its lightbox loaded
        assert!(
            home.contains(r#"<a href="../img/gallery/2-fields.png" data-pswp-width="64" data-pswp-height="96"><img src="../img/gallery/2-fields.png" loading="lazy" alt="2 fields" /></a>"#),
            "{home}"
        );
        assert!(f.site().join("output/img/gallery/3-sunset.png").is_file());
        assert!(home.contains("assets/photoswipe/gallery.js"), "{home}");
        // `404.html`, shown for a missing URL at any depth, links from the
        // site's root (no `url`: `/`)
        let missing = f.out("404.html");
        let css = if theme == "para" {
            "assets/para.css"
        } else {
            "assets/css/all-nocdn.css"
        };
        for href in [css, "content/"] {
            assert!(missing.contains(&format!(r#"href="/{href}""#)), "{missing}");
        }
        assert!(!missing.contains(r#"href="content/""#), "{missing}");
        // the tags' overview: each tag linked to its page, its posts under it
        let tags = f.out("tags/index.html");
        assert!(
            tags.contains(r#"<h2><a href="two/">two</a></h2>"#)
                && tags.contains(r#"<li><a href="../second/">2026-12-02 — A second post</a></li>"#),
            "{tags}"
        );
        if theme == "para" {
            assert!(
                home.contains(r#"<details class="callout callout-caution"><summary"#),
                "{home}"
            );
            assert!(home.contains(r#"<li class="sep"><hr /></li>"#), "{home}");
            // the sidebar's file: a section in a section, a section that is
            // a page; a mermaid block for the browser; an included block
            let side = f.out("assets/sidebar.html");
            assert!(
                side.contains(r#"<summary>A section in a section</summary><ul>"#)
                    && side.contains(r#"<li><a href="../more/">A section that is a page</a><ul>"#),
                "{side}"
            );
            assert!(home.contains(r#"data-src="../assets/sidebar.html""#), "{home}");
            assert!(home.contains(r#"<pre class="mermaid">flowchart LR"#), "{home}");
            assert!(home.contains("An included paragraph with"), "{home}");
            assert!(
                f.out("more/other/index.html")
                    .contains(r#"rel="prev" href="../../content/""#)
            );
            assert!(f.site().join("output/assets/para.js").is_file());
            // the theme's fonts, from font.kolen.dev
            assert!(
                home.contains(r#"<link rel="stylesheet" href="https://font.kolen.dev/assets/faces.css" />"#),
                "{home}"
            );
            let css = f.out("assets/para.css");
            assert!(
                css.contains(r#"--font-body: "TeX Gyre Schola", Georgia"#),
                "{css}"
            );
            assert!(
                index.contains(r#"<li><a href="second/">A second post</a>"#),
                "{index}"
            );
        } else {
            assert_eq!(index.matches(r#"<div class="card "#).count(), 2, "{index}");
            assert!(
                index.contains(r#"src="img/card.svg" alt="A first post with code""#),
                "{index}"
            );
            assert!(!index.contains("postindex"), "{index}");
            // and at the top of its own page (`show-image`)
            let first = f.out("first/index.html");
            assert!(
                first.contains(r#"<img src="../img/card.svg" alt="A first post with code" />"#),
                "{first}"
            );
        }
    }
}

/// The sidebar (the `para` theme's) is a file of its own,
/// `assets/sidebar.html`, that each page showing it names (and its script
/// fetches): a page added to an `auto` sidebar costs itself and the file,
/// 1 read, 2 renders, 2 writes, in a site of 10 and of 1,000, as does a new
/// title of a page it names by its title; a page it does not name, or a
/// change to a page's text, 1, 1, 1. With `page-navigation`, a page added
/// or retitled costs its previous and next pages too (their links): 1, 4,
/// 4. The config is a site input: a change to it renders every page.
#[test]
fn a_sidebar_is_a_file_of_its_own() {
    const SIDEBAR: &str = "sidebar = [{ href = \"p0.md\" }, { text = \"S\", menu = [{ href = \"p1.md\", text = \"One\" }] }, { text = \"Notes\", menu = [{ auto = \"notes\" }] }";
    let config = |near: bool| format!("{SIDEBAR}]\n[site]\ntheme = \"para\"\npage-navigation = {near}\n");
    for n in [10, 1000] {
        let tmp = tempfile::tempdir().unwrap();
        let f = Fixture { tmp };
        fs::create_dir_all(f.site().join("notes")).unwrap();
        fs::write(f.site().join("parasite.toml"), config(false)).unwrap();
        let page = |path: &str, title: &str| {
            let text = format!("---\ntitle: {title}\n---\n\nText of {path}.\n");
            fs::write(f.site().join(path), text).unwrap();
        };
        page("p0.md", "Page 0");
        page("p1.md", "Page 1");
        // the notes, every other number (one goes between two later)
        for i in 0..n {
            page(&format!("notes/n{:04}.md", 2 * i), &format!("Note {}", 2 * i));
        }
        let build = || f.open(Trust::Untrusted).unwrap().build().unwrap();
        build();
        assert_eq!(f.open(Trust::Untrusted).unwrap().check().unwrap().faults, vec![]);
        let one = f.out("p1/index.html");
        assert!(
            one.contains(
                r#"<details class="side" data-src="../assets/sidebar.html"><summary>Pages</summary>"#
            ) && one.contains(r#"<a href="../assets/sidebar.html">All pages</a>"#),
            "{one}"
        );
        assert!(
            !one.contains("rel=\"prev\"") && !one.contains("class=\"pager\""),
            "{one}"
        );
        let side = f.out("assets/sidebar.html");
        assert!(side.contains(r#"<li><a href="../p1/">One</a></li>"#), "{side}");
        assert!(side.contains(r#"<a href="../notes/n0002/">Note 2</a>"#), "{side}");
        assert!(!side.contains("aria-current"), "{side}");
        // a page the sidebar does not name, or a page's text: itself
        page("q.md", "Q");
        assert_eq!(build(), stats(1, 1, 1));
        page("p1.md", "Page 1\n---\n\nMore text.");
        assert_eq!(build(), stats(1, 1, 1));
        // a page added to the sidebar (`auto`): itself and the file
        page("notes/n0005.md", "Note 5");
        assert_eq!(build(), stats(1, 2, 2));
        assert!(f.out("assets/sidebar.html").contains(">Note 5</a>"));
        // the title of a page it names by its title: it and the file
        page("p0.md", "Page zero");
        assert_eq!(build(), stats(1, 2, 2));
        assert!(f.out("assets/sidebar.html").contains(">Page zero</a>"));
        // previous and next turned on: a change to the config, every page
        // and the file (written but the file and `q`, which it names not)
        fs::write(f.site().join("parasite.toml"), config(true)).unwrap();
        let all = n + 4;
        assert_eq!(build(), stats(0, all + 1, all - 1));
        let five = f.out("notes/n0005/index.html");
        assert!(
            five.contains(r#"<link rel="prev" href="../../notes/n0004/" />"#)
                && five.contains(r#"<link rel="next" href="../../notes/n0006/" />"#),
            "{five}"
        );
        // a page added: itself, the file, its previous and next
        page("notes/n0003.md", "Note 3");
        assert_eq!(build(), stats(1, 4, 4));
        assert!(
            f.out("notes/n0004/index.html")
                .contains(r#"rel="prev">← Note 3</a>"#)
        );
        assert!(
            f.out("notes/n0002/index.html")
                .contains(r#"rel="next">Note 3 →</a>"#)
        );
        // retitled: the same four
        page("notes/n0003.md", "Note three");
        assert_eq!(build(), stats(1, 4, 4));
    }
}

/// A menu of the bar that a directory fills (an `auto` entry) is a file of
/// its own, as a sidebar is (a site's bar has four): a page carries its label
/// and a link to the file; a menu written out by hand stays in the page. A
/// page added under that directory costs itself and the files (the menu's,
/// and here the sidebar's of the same directory), with `page-navigation`
/// its previous and next too, in a site of 10 and of 1,000 pages.
#[test]
fn a_bar_menu_a_directory_fills_is_a_file_of_its_own() {
    let config = |near: bool| {
        format!(
            r#"[site]
theme = "para"
page-navigation = {near}

[[nav]]
href = "p0.md"
[[nav]]
text = "By hand"
menu = [{{ href = "p1.md", text = "One" }}]
[[nav]]
text = "Notes"
menu = [{{ text = "Notes" }}, {{ auto = "notes" }}]

[[sidebars]]
contents = [{{ href = "notes/index.md", menu = [{{ auto = "notes" }}] }}]
"#
        )
    };
    for n in [10, 1000] {
        let tmp = tempfile::tempdir().unwrap();
        let f = Fixture { tmp };
        fs::create_dir_all(f.site().join("notes")).unwrap();
        fs::write(f.site().join("parasite.toml"), config(false)).unwrap();
        let page = |path: &str, title: &str| {
            let text = format!("---\ntitle: {title}\n---\n\nText of {path}.\n");
            fs::write(f.site().join(path), text).unwrap();
        };
        page("p0.md", "Page 0");
        page("p1.md", "Page 1");
        page("notes/index.md", "Notes");
        for i in 0..n {
            page(&format!("notes/n{:04}.md", 2 * i), &format!("Note {}", 2 * i));
        }
        let build = || f.open(Trust::Untrusted).unwrap().build().unwrap();
        build();
        assert_eq!(f.open(Trust::Untrusted).unwrap().check().unwrap().faults, vec![]);
        let one = f.out("p1/index.html");
        // the fetched menu: its label, a link to its file; by hand: in place
        assert!(
            one.contains(r#"<li><details name="menu" data-src="../assets/menu-1.html"><summary>Notes</summary><ul><li><a href="../assets/menu-1.html">Notes</a></li></ul></details></li>"#),
            "{one}"
        );
        assert!(
            one.contains(r#"<summary>By hand</summary><ul>"#)
                && one.contains(r#"<li><a href="../p1/" aria-current="page">One</a></li>"#),
            "{one}"
        );
        assert!(!one.contains("n0002"), "{one}");
        let menu = f.out("assets/menu-1.html");
        assert!(
            menu.contains("<title>Notes</title>")
                && menu.contains(r#"<nav aria-label="Notes"><ul>"#)
                && menu.contains(r#"<li><span>Notes</span></li>"#)
                && menu.contains(r#"<li><a href="../notes/n0002/">Note 2</a></li>"#)
                && !menu.contains("aria-current"),
            "{menu}"
        );
        // a page not under it: itself
        page("q.md", "Q");
        assert_eq!(build(), stats(1, 1, 1));
        // a page added under it: itself, the menu's file and the sidebar's
        page("notes/n0005.md", "Note 5");
        assert_eq!(build(), stats(1, 3, 3));
        assert!(f.out("assets/menu-1.html").contains(">Note 5</a>"));
        // retitled: the same
        page("notes/n0005.md", "Note five");
        assert_eq!(build(), stats(1, 3, 3));
        assert!(f.out("assets/menu-1.html").contains(">Note five</a>"));
        // with previous and next: its two neighbours too
        fs::write(f.site().join("parasite.toml"), config(true)).unwrap();
        build();
        page("notes/n0003.md", "Note 3");
        assert_eq!(build(), stats(1, 5, 5));
        // the menu written out by hand: every page and the front page (a
        // listing `para` makes), and the two files rendered again (the
        // config is an input), their bytes unchanged
        let all = n + 6;
        let by_hand = config(true).replace(r#"text = "One" }]"#, r#"text = "Uno" }]"#);
        fs::write(f.site().join("parasite.toml"), by_hand).unwrap();
        assert_eq!(build(), stats(0, all + 2, all));
        assert!(f.out("q/index.html").contains(">Uno</a>"));
    }
}

/// A page's listings (Quarto's `listing`): the pages its `contents` name,
/// as a table or a list, in its div or after its content. A listing page
/// depends on the fields it shows of each page it lists: one more page it
/// lists costs one render and write more (1 read, 2 renders, 2 writes) in a
/// site of 10 and of 1,000 pages, and so does a new title of one; a change
/// to a listed page's text past what the listing shows, 1, 1, 1. Several
/// sidebars: a page shows the one naming it (each a file of its own), none
/// if none does.
#[test]
fn listings_and_sidebars() {
    const CONFIG: &str = r#"[site]
theme = "para"
page-navigation = true

[[sidebars]]
contents = [{ href = "rooms/index.md", menu = [{ href = "rooms/chat-1.md" }] }]
[[sidebars]]
contents = [{ href = "other/p0.md" }, { href = "other/p1.md" }]
"#;
    for n in [10, 1000] {
        let tmp = tempfile::tempdir().unwrap();
        let f = Fixture { tmp };
        let site = f.site();
        fs::create_dir_all(site.join("notes/deep")).unwrap();
        fs::create_dir_all(site.join("rooms")).unwrap();
        fs::create_dir_all(site.join("other")).unwrap();
        fs::write(site.join("parasite.toml"), CONFIG).unwrap();
        // (`*.md`, which pandoc reads as emphasis: the glob is as written)
        fs::write(
            site.join("notes/index.md"),
            "---\ntitle: Notes\nlisting:\n  contents: \"*.md\"\n  type: table\n  sort: title\n  fields: [title, subtitle]\n---\n\nAll notes.\n",
        )
        .unwrap();
        let note = |name: &str, title: &str, text: &str| {
            let front = format!("---\ntitle: {title}\nsubtitle: Sub {title}\n---\n\n{text}\n");
            fs::write(site.join(format!("notes/{name}.md")), front).unwrap();
        };
        note("b", "Beta", "First words of beta.");
        note("a", "alpha", "First words of alpha.");
        // (a name alone is at any depth below the page: the Python build's
        // rule, a .gitignore's)
        note("deep/d", "Deep", "Listed too.");
        fs::write(
            site.join("rooms/index.md"),
            "---\ntitle: Rooms\nlisting:\n  - id: chats\n    contents: \"chat-*.md\"\n    sort: \"date desc\"\n---\n\n## The chats\n\n::: {#chats}\n:::\n\n## After\n",
        )
        .unwrap();
        for (m, d) in [(1, "2026-01-05"), (2, "2026-02-05")] {
            let text = format!("---\ntitle: Chat {m}\ndate: {d}\n---\n\n{m} messages.\n");
            fs::write(site.join(format!("rooms/chat-{m}.md")), text).unwrap();
        }
        for i in 0..n {
            fs::write(site.join(format!("other/p{i}.md")), format!("# P{i}\n")).unwrap();
        }
        let build = || f.open(Trust::Untrusted).unwrap().build().unwrap();
        build();
        let notes = f.out("notes/index.html");
        // the page's own title block, then a table in the titles' order,
        // case and all (the Python build's, Quarto's)
        assert!(notes.contains(r#"<header class="title-block">"#), "{notes}");
        let (a, b) = (notes.find(">alpha</a>"), notes.find(">Beta</a>"));
        let d = notes.find(">Deep</a>");
        assert!(b.is_some() && b < d && d < a, "{notes}");
        assert!(
            notes.contains(r#"<td><a href="../notes/a/">alpha</a></td>"#),
            "{notes}"
        );
        assert!(notes.contains("<td>Sub alpha</td>"), "{notes}");
        // a list in its div, newest first, with the first words
        let rooms = f.out("rooms/index.html");
        let main = &rooms[rooms.find("<main").unwrap()..];
        let (chats, after) = (
            main.find(r#"<div id="chats" class="listing">"#),
            main.find(r#"<h2 id="after">"#),
        );
        let (two, one) = (main.find(">Chat 2</a>"), main.find(">Chat 1</a>"));
        assert!(
            chats.is_some() && chats < two && two < one && one < after,
            "{rooms}"
        );
        assert!(rooms.contains("2 messages.</li>"), "{rooms}");
        // the sidebars: each on the pages it names, with their previous
        // and next; none elsewhere
        let chat = f.out("rooms/chat-1/index.html");
        assert!(
            chat.contains(r#"data-src="../../assets/sidebar-1.html""#),
            "{chat}"
        );
        let side = f.out("assets/sidebar-1.html");
        assert!(
            side.contains(r#"<a href="../rooms/chat-1/">Chat 1</a>"#),
            "{side}"
        );
        assert!(
            chat.contains(r#"<link rel="prev" href="../../rooms/" />"#),
            "{chat}"
        );
        let p1 = f.out("other/p1/index.html");
        assert!(
            p1.contains(r#"<link rel="prev" href="../../other/p0/" />"#),
            "{p1}"
        );
        assert!(p1.contains(r#"data-src="../../assets/sidebar-2.html""#), "{p1}");
        assert!(!f.site().join("output/assets/sidebar.html").exists());
        assert!(!f.out("notes/a/index.html").contains(r#"class="side""#));
        // one more page listed: itself and the listing's page
        note("c", "Gamma", "First words of gamma.");
        assert_eq!(build(), stats(1, 2, 2));
        assert!(f.out("notes/index.html").contains(">Gamma</a>"));
        // a listed page's text past what the listing shows: itself; its
        // title: itself and the listing's page
        note("b", "Beta", "First words of beta.\n\nMore.");
        assert_eq!(build(), stats(1, 1, 1));
        note("b", "Beta again", "First words of beta.\n\nMore.");
        assert_eq!(build(), stats(1, 2, 2));
        // a page no listing and no sidebar names: itself
        fs::write(site.join("other/new.md"), "# New\n").unwrap();
        assert_eq!(build(), stats(1, 1, 1));
        // named by its `output-file`, with an alias: itself and the page
        // sending the reader there
        let moved =
            "---\ntitle: Moved\noutput-file: here.html\naliases: [../old.html, /notes/a/index.html]\n---\n";
        fs::write(site.join("other/moved.md"), moved).unwrap();
        assert_eq!(build(), stats(1, 2, 2));
        assert!(f.out("other/here/index.html").contains(">Moved</h1>"));
        // (from its directory, `other/here/`)
        let old = f.out("other/old.html");
        assert!(old.contains(r#"<a href="../other/here/">"#), "{old}");
        // (not where a page is)
        assert!(!f.out("notes/a/index.html").contains("location.replace"));
    }
}

/// A sidebar's entries from a file of the site's (`[[sidebars]] file`, a
/// book's contents a script writes): shown as `contents` would be. The
/// file is not a site input: a page added to it costs the sidebar's file
/// and that page (0 reads, 2 renders, 2 writes), as a page added to an
/// `auto` sidebar does. `contents` and `file` together are an error.
#[test]
fn a_sidebar_from_a_file() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture { tmp };
    let site = f.site();
    fs::create_dir_all(site.join("_book")).unwrap();
    let config = "[site]\ntheme = \"para\"\n\n[[sidebars]]\nfile = \"_book/contents.toml\"\n";
    fs::write(site.join("parasite.toml"), config).unwrap();
    for p in ["a", "b", "c"] {
        fs::write(site.join(format!("{p}.md")), format!("# {p}\n")).unwrap();
    }
    let contents = |pages: &[&str]| {
        let entries: Vec<String> = pages
            .iter()
            .map(|p| format!("[[contents]]\nhref = \"{p}.md\"\n"))
            .collect();
        fs::write(site.join("_book/contents.toml"), entries.join("\n")).unwrap();
    };
    contents(&["a", "b"]);
    let build = || f.open(Trust::Untrusted).unwrap().build().unwrap();
    build();
    let side = f.out("assets/sidebar-1.html");
    assert!(side.contains(r#"<a href="../b/">b</a>"#), "{side}");
    assert!(
        f.out("a/index.html")
            .contains(r#"data-src="../assets/sidebar-1.html""#)
    );
    assert!(!f.out("c/index.html").contains("data-src="));
    contents(&["a", "b", "c"]);
    assert_eq!(build(), stats(0, 2, 2));
    assert!(
        f.out("c/index.html")
            .contains(r#"data-src="../assets/sidebar-1.html""#)
    );
    let both = format!("{config}contents = [{{ href = \"a.md\" }}]\n");
    fs::write(site.join("parasite.toml"), both).unwrap();
    let e = f.open(Trust::Untrusted).err().unwrap().to_string();
    assert!(e.contains("not both"), "{e}");
}

/// A listing shown by the site's pandoc template (`[listing-templates]`,
/// read in the sandbox when untrusted), given its pages' front matter and
/// its YAML file's items, in Quarto's order (case and all); and a page's
/// own bibliography and style (`csl`). A listed page's new front matter text, or one more
/// listed page: 1 read, 2 renders, 2 writes (1 write when the page itself
/// does not show it); a change to the YAML file or
/// to the bibliography or the style reads the pages naming it again (1, 1, 1
/// a page); in a site
/// of 10 and of 1,000.
#[test]
fn a_template_listing_and_a_page_bibliography() {
    for n in [10, 1000] {
        let tmp = tempfile::tempdir().unwrap();
        let f = Fixture { tmp };
        let site = f.site();
        for d in ["t", "notes", "other"] {
            fs::create_dir_all(site.join(d)).unwrap();
        }
        let config = "[site]\ntheme = \"para\"\n\n[[collections]]\ndir = \"\"\nexclude = [\"t\"]\n\n[listing-templates]\n\"_t/map.ejs.md\" = \"t/map.html\"\n";
        fs::write(site.join("parasite.toml"), config).unwrap();
        let template = "<div class=\"map\">\n$for(items)$\n<p class=\"item\"><a href=\"$it.path$\">$it.title$</a> <span>$it.kind$</span>$if(it.provenance)$ <span>$it.provenance$</span>$endif$</p>\n$endfor$\n</div>\n";
        fs::write(site.join("t/map.html"), template).unwrap();
        fs::write(
            site.join("list.md"),
            "---\ntitle: Map\nlisting:\n  id: map\n  template: _t/map.ejs.md\n  contents: [\"notes/*.md\", \"!notes/skip.md\", web.yml]\n  sort: [kind, title]\n---\n\n::: {#map}\n:::\n",
        )
        .unwrap();
        let note = |name: &str, title: &str, kind: &str| {
            let text = format!(
                "---\ntitle: {title}\nkind: {kind}\nprovenance: \"*from* [x](https://x.org/)\"\n---\n\nText.\n"
            );
            fs::write(site.join(format!("notes/{name}.md")), text).unwrap();
        };
        note("a", "Alpha", "note");
        note("b", "Beta", "Book");
        note("skip", "Skipped", "note");
        fs::write(
            site.join("web.yml"),
            "- title: Web\n  path: https://w.org/\n  kind: web\n",
        )
        .unwrap();
        fs::write(
            site.join("other/book.md"),
            "---\ntitle: A book\nbibliography: ../refs.yaml\nnocite: \"@k\"\n---\n\nText.\n",
        )
        .unwrap();
        // its own citation style, from its directory
        fs::write(
            site.join("other/styled.md"),
            "---\ntitle: Styled\nbibliography: ../refs.yaml\ncsl: ../s.csl\nnocite: \"@k\"\n---\n\nText.\n",
        )
        .unwrap();
        let style = |mark: &str| {
            format!(
                r#"<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0"><info><title>S</title><id>s</id><updated>2000-01-01T00:00:00+00:00</updated></info><citation><layout><text variable="title"/></layout></citation><bibliography><layout><text value="{mark} "/><text variable="title"/></layout></bibliography></style>"#
            )
        };
        fs::write(site.join("s.csl"), style("Styled")).unwrap();
        let refs = |title: &str| {
            format!(
                "- id: k\n  type: book\n  title: {title}\n  author: [{{family: Knuth, given: Donald}}]\n  issued: {{date-parts: [[1968]]}}\n"
            )
        };
        fs::write(site.join("refs.yaml"), refs("The art")).unwrap();
        for i in 0..n {
            fs::write(site.join(format!("other/p{i}.md")), format!("# P{i}\n")).unwrap();
        }
        let build = || f.open(Trust::Untrusted).unwrap().build().unwrap();
        build();
        let map = f.out("list/index.html");
        let at = |s: &str| map.find(s).unwrap_or_else(|| panic!("{s}: {map}"));
        // the template's markup in the listing's div, "Book" before "note"
        assert!(at(r#"<div id="map" class="listing">"#) < at(r#"<div class="map">"#));
        assert!(at(">Beta</a> <span>Book</span>") < at(">Alpha</a> <span>note</span>"));
        assert!(at(">Alpha</a>") < at(r#"<a href="https://w.org/">Web</a> <span>web</span>"#));
        assert!(map.contains(r#"href="../notes/a/""#), "{map}");
        assert!(
            map.contains(r#"<em>from</em> <a href="https://x.org/">x</a>"#),
            "{map}"
        );
        assert!(!map.contains("Skipped"), "{map}");
        let book = f.out("other/book/index.html");
        assert!(book.contains("Knuth, Donald. 1968. <em>The Art</em>"), "{book}");
        let styled = f.out("other/styled/index.html");
        assert!(styled.contains("Styled The art"), "{styled}");
        // a listed page's front matter the template shows (not its own
        // page: its bytes are the same), one more listed page
        note("a", "Alpha", "Note");
        assert_eq!(build(), stats(1, 2, 1));
        note("c", "Gamma", "note");
        assert_eq!(build(), stats(1, 2, 2));
        // the YAML file, the bibliography: the page naming it
        fs::write(
            site.join("web.yml"),
            "- title: Web 2\n  path: https://w.org/\n  kind: web\n",
        )
        .unwrap();
        assert_eq!(build(), stats(1, 1, 1));
        assert!(f.out("list/index.html").contains(">Web 2</a>"));
        fs::write(site.join("refs.yaml"), refs("The art, again")).unwrap();
        assert_eq!(build(), stats(2, 2, 2));
        assert!(f.out("other/book/index.html").contains("<em>The Art, Again</em>"));
        // the style: the page naming it
        fs::write(site.join("s.csl"), style("Restyled")).unwrap();
        assert_eq!(build(), stats(1, 1, 1));
        assert!(
            f.out("other/styled/index.html")
                .contains("Restyled The art, again")
        );
    }
}

/// A book of pages resolved before (stubs a site's filter fills): the post graph's
/// nodes coloured by a front matter list (`keywords`) and called by another
/// field (`pagetitle`), and, with no bibliography of the site's, a page's
/// citations those of the works a page's bibliography lists (citeproc's
/// entries, `ref-KEY`), not a key nothing lists (`@mention`); a page's
/// `body-classes` on its body. One more chapter in a book of 10 and of
/// 1,000: 1 read, 2 renders, 2 writes (it and `graph.json`).
#[test]
fn a_book_resolved_before() {
    for n in [10, 1000] {
        let tmp = tempfile::tempdir().unwrap();
        let f = Fixture { tmp };
        let site = f.site();
        fs::create_dir_all(site.join("c")).unwrap();
        let config = "[site]\ntheme = \"para\"\n\n[graph]\npage = \"\"\ncategories = \"keywords\"\ntitle = \"pagetitle\"\nexclude = [\"references/index.html\"]\n";
        fs::write(site.join("parasite.toml"), config).unwrap();
        fs::write(
            site.join("references.md"),
            "---\ntitle: References\n---\n\n::: {#refs .references .csl-bib-body}\n::: {#ref-k .csl-entry}\nKnuth, *The art*.\n:::\n:::\n",
        )
        .unwrap();
        let chapter = |i: usize| {
            let text = format!(
                "---\ntitle: \"{i} On $SO(3)$\"\npagetitle: \"{i} On SO(3)\"\nkeywords: [Rotations, Groups]\nbody-classes: book-heading\n---\n\n# {i} On $SO(3)$\n\nAs [@k] shows, and @mention says.\n"
            );
            fs::write(site.join(format!("c/{i:04}.md")), text).unwrap();
        };
        for i in 0..n {
            chapter(i);
        }
        let build = || f.open(Trust::Untrusted).unwrap().build().unwrap();
        build();
        assert!(
            f.out("c/0001/index.html")
                .contains("<body class=\"book-heading\">")
        );
        let graph: serde_json::Value = serde_json::from_str(&f.out("graph.json")).unwrap();
        let node = &graph["nodes"][0];
        assert_eq!(node["title"], "0 On SO(3)");
        assert_eq!(node["categories"], serde_json::json!(["Rotations", "Groups"]));
        assert_eq!(node["citations"], serde_json::json!(["k"]));
        assert_eq!(graph["nodes"].as_array().unwrap().len(), n);
        chapter(n);
        assert_eq!(build(), stats(1, 2, 2));
    }
}

/// The include step (panclude's `include`, Quarto's `{{< include FILE >}}`
/// too): a page depends on what it includes, so a change to an included
/// file reads that page again and nothing else, 1 read, 1 render, 1 write,
/// found by the walk and through the editor's door. A root outside the
/// site (`..`) is read for a trusted site only.
#[test]
fn an_included_file_is_a_dependency() {
    let f = Fixture::new();
    let site = f.site();
    fs::write(
        site.join("parasite.toml"),
        "[[collections]]\ndir = \"\"\nexclude = [\"parts\"]\n\n[read]\ninclude-roots = [\"..\"]\n",
    )
    .unwrap();
    fs::create_dir(site.join("parts")).unwrap();
    fs::write(site.join("parts/p.md"), "Part *one*.\n").unwrap();
    fs::write(f.tmp.path().join("shared.md"), "Shared *one*.\n").unwrap();
    fs::write(
        site.join("sub/inc.md"),
        "# Inc\n\n{{< include ../../shared.md >}}\n\n::: {include=\"../parts/p.md\"}\n:::\n\n```{include=\"../parts/p.md\"}\n```\n",
    )
    .unwrap();
    let mut site = f.open(Trust::Trusted).unwrap();
    site.build().unwrap();
    let inc = f.out("sub/inc/index.html");
    assert!(
        inc.contains("Shared <em>one</em>.") && inc.contains("Part <em>one</em>."),
        "{inc}"
    );
    assert!(
        inc.contains("<code>Part *one*.</code>") && !inc.contains("include"),
        "{inc}"
    );
    fs::write(f.tmp.path().join("shared.md"), "Shared *two*.\n").unwrap();
    assert_eq!(f.open(Trust::Trusted).unwrap().build().unwrap(), stats(1, 1, 1));
    assert!(f.out("sub/inc/index.html").contains("Shared <em>two</em>."));
    fs::write(f.site().join("parts/p.md"), "Part *two*.\n").unwrap();
    let mut site = f.open(Trust::Trusted).unwrap();
    assert_eq!(site.update(&["parts/p.md".into()]).unwrap(), stats(1, 1, 1));
    assert!(f.out("sub/inc/index.html").contains("Part <em>two</em>."));
    assert_eq!(site.build().unwrap(), Stats::default());
    // untrusted: the site's own file only
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert!(
        site.warnings()[0].contains("outside the site directory: left out"),
        "{:?}",
        site.warnings()
    );
    let inc = f.out("sub/inc/index.html");
    assert!(
        !inc.contains("Shared") && inc.contains("Part <em>two</em>."),
        "{inc}"
    );
    assert!(inc.contains(r#"<div data-include="../../shared.md">"#), "{inc}");
    assert_eq!(site.check().unwrap().faults, vec![]);
}

/// A file included as raw content is a dependency of its page as every
/// included file is, in each form: the step's raw form (a code block with
/// `raw`), an include inside a raw block, and the page's
/// `include-after-body`. The step makes each a raw block, which carries no
/// mark: the paths are recorded before it. A change to one reads its page
/// again and nothing else: 1, 1, 1.
#[test]
fn a_file_included_raw_is_a_dependency() {
    let f = Fixture::new();
    let site = f.site();
    fs::write(
        site.join("parasite.toml"),
        "[[collections]]\ndir = \"\"\nexclude = [\"parts\"]\n\n[read]\ninclude-roots = []\n",
    )
    .unwrap();
    fs::create_dir(site.join("parts")).unwrap();
    let parts = ["code", "block", "after"];
    for p in parts {
        fs::write(site.join(format!("parts/{p}.html")), format!("<p>{p} one</p>\n")).unwrap();
    }
    fs::write(
        site.join("sub/raw.md"),
        "---\ninclude-after-body: ../parts/after.html\n---\n\n# Raw\n\n```{include=\"../parts/code.html\" raw=\"html\"}\n```\n\n```{=html}\n{{< include ../parts/block.html >}}\n```\n",
    )
    .unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    let raw = f.out("sub/raw/index.html");
    for p in parts {
        assert!(raw.contains(&format!("<p>{p} one</p>")), "{raw}");
    }
    for p in parts {
        fs::write(
            f.site().join(format!("parts/{p}.html")),
            format!("<p>{p} two</p>\n"),
        )
        .unwrap();
        assert_eq!(
            f.open(Trust::Untrusted).unwrap().build().unwrap(),
            stats(1, 1, 1),
            "{p}"
        );
        let raw = f.out("sub/raw/index.html");
        assert!(raw.contains(&format!("<p>{p} two</p>")), "{p}: {raw}");
    }
}

/// The include step's image form, a figure from a notebook
/// (`![caption](#label){include="nb.ipynb"}`): its path from the page's
/// directory, as a div's; the notebook a dependency of the page; its
/// outputs' images beside the including page, as beside a notebook's own.
#[test]
fn a_figure_from_an_included_notebook() {
    let f = Fixture::blog(0);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    fs::write(
        f.site().join("parasite.toml"),
        format!("{config}\n[read]\ninclude-roots = []\n"),
    )
    .unwrap();
    let png =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let nb = |text: &str| {
        serde_json::json!({
            "nbformat": 4, "nbformat_minor": 5, "metadata": {},
            "cells": [
                {"cell_type": "markdown", "metadata": {}, "source": text},
                {"cell_type": "code", "execution_count": 1, "metadata": {}, "source": "plot()", "outputs": [
                    {"output_type": "display_data", "metadata": {}, "data": {"image/png": png, "text/plain": "<Figure>"}}
                ]}
            ]
        })
        .to_string()
    };
    fs::create_dir_all(f.site().join("pages/data")).unwrap();
    fs::write(f.site().join("pages/data/nb.ipynb"), nb("One.")).unwrap();
    let page = "---\ntitle: Fig\n---\n\n![The plot](#fig-x){include=\"data/nb.ipynb\"}\n";
    fs::write(f.site().join("pages/fig.md"), page).unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    let html = f.out("fig/index.html");
    assert!(html.contains("One.") && !html.contains("include"), "{html}");
    let name = format!("{}.png", sha1(&base64_png(png)));
    assert!(html.contains(&format!(r#"src="{name}""#)), "{html}");
    assert!(f.site().join("output/fig").join(&name).is_file(), "{name}");
    // the notebook a dependency of the page: it, and its picture copied
    // from the new read
    fs::write(f.site().join("pages/data/nb.ipynb"), nb("Two.")).unwrap();
    let s = f.open(Trust::Untrusted).unwrap().build().unwrap();
    assert_eq!((s.read, s.render, s.write), (1, 1, 2));
    assert!(f.out("fig/index.html").contains("Two."));
}

fn base64_png(text: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(text).unwrap()
}

/// `include-in-header`, `include-before-body` and `include-after-body`
/// alike: each a file or a text (`text:`, alone or in a list), the page's
/// or a profile's (`format: {NAME: {...}}`), in the head, before and after
/// the content. A form not understood is the page's error.
#[test]
fn what_a_page_includes_by_text_and_by_file() {
    let f = Fixture::blog(0);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    fs::write(
        f.site().join("parasite.toml"),
        format!("{config}\n[read]\ninclude-roots = []\n"),
    )
    .unwrap();
    for (name, text) in [
        ("head", "<meta name=\"f-head\" content=\"x\" />"),
        ("before", "<p id=\"f-before\">b</p>"),
        ("after", "<p id=\"f-after\">a</p>"),
        ("html-after", "<p id=\"f-html-after\">h</p>"),
    ] {
        fs::write(f.site().join(format!("pages/{name}.html")), text).unwrap();
    }
    let page = r#"---
title: Includes
include-in-header:
  - text: '<meta name="t-head" content="x" />'
  - head.html
include-before-body:
  - before.html
  - text: '<script>var tBefore = 1;</script>'
include-after-body:
  text: |
    <script>var tAfter = 1;</script>
format:
  html:
    include-after-body:
      - after.html
      - text: '<script>var tHtmlAfter = 1;</script>'
      - html-after.html
  slides:
    include-after-body: after.html
---

The content.
"#;
    fs::write(f.site().join("pages/inc.md"), page).unwrap();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    let html = f.out("inc/index.html");
    let (head, body) = html.split_once("</head>").unwrap();
    assert!(head.contains("t-head") && head.contains("f-head"), "{html}");
    let at = |s: &str| body.find(s).unwrap_or_else(|| panic!("{s}: {html}"));
    let content = at("The content.");
    assert!(at("f-before") < content && at("tBefore") < content, "{html}");
    for after in ["tAfter", "f-after", "tHtmlAfter", "f-html-after"] {
        assert!(at(after) > content, "{after}: {html}");
    }
    let slides = f.out("inc/present.html");
    assert!(
        slides.contains("f-after") && slides.contains("tAfter"),
        "{slides}"
    );
    assert!(
        !slides.contains("html-after") && !slides.contains("tHtml"),
        "{slides}"
    );
    // a form not understood: the page's error, never silence
    let bad = "---\ntitle: Bad\ninclude-after-body:\n  - nottext: x\n---\n";
    fs::write(f.site().join("pages/bad.md"), bad).unwrap();
    let e = f.open(Trust::Untrusted).unwrap().build().unwrap_err().to_string();
    assert!(
        e.contains("bad/index.html") && e.contains("include-after-body"),
        "{e}"
    );
    fs::remove_file(f.site().join("pages/bad.md")).unwrap();
    // a file without the include step: the page's error
    fs::write(f.site().join("parasite.toml"), config).unwrap();
    let e = f.open(Trust::Untrusted).unwrap().build().unwrap_err().to_string();
    assert!(e.contains("inc/index.html") && e.contains("head.html"), "{e}");
}

/// A multilingual blog (kcic.github.io's): a post's version written by
/// hand (`x.en.md`), a page in English alone (`us.en.md`), and the
/// Simplified Chinese made by OpenCC from the Traditional pages, each
/// beside its page and linked from the others; the site's title and bar
/// in each page's language; listings, the feed and the graph show a page
/// once, the sitemap every version.
#[test]
fn translations() {
    let f = Fixture::blog(0);
    let config = fs::read_to_string(f.site().join("parasite.toml")).unwrap();
    let config = config.replace("title = \"A blog\"", "title = \"網誌\"\nlang = \"zh-Hant\"");
    let config = format!(
        "{config}\n[translations.en]\ntitle = \"A blog\"\nnav = [{{ text = \"Home\", href = \"\" }}]\n\n[translations.zh-Hans]\nconvert = \"hk2s\"\n"
    );
    fs::write(f.site().join("parasite.toml"), config).unwrap();
    let post = |name: &str, text: &str| fs::write(f.site().join(name), text).unwrap();
    post(
        "posts/c/x.md",
        "---\ntitle: 開放中文轉換\ndate: 2001-01-01\n---\n\n漢字。`漢字`\n",
    );
    post(
        "posts/c/x.EN.md",
        "---\ntitle: Chinese\ndate: 2001-01-01\n---\n\nHan.\n",
    );
    post(
        "posts/c/y.md",
        "---\ntitle: 後\ndate: 2001-01-02\nlang: en\n---\n\nAfter.\n",
    );
    post("pages/us.en.md", "---\ntitle: Us\n---\n\nUs.\n");
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    assert_eq!(site.check().unwrap().faults, vec![]);
    let x = f.out("c/x/index.html");
    assert!(
        x.contains(
            r#"<link rel="alternate" hreflang="en" href="https://example.org/blog/c/x/index.en.html" />"#
        ),
        "{x}"
    );
    let en = f.out("c/x/index.en.html");
    assert!(
        en.contains(r#"lang="en""#) && en.contains("<title>Chinese | A blog</title>"),
        "{en}"
    );
    assert!(
        en.contains(r#"<a href="./" hreflang="zh-Hant" lang="zh-Hant">繁體中文</a>"#),
        "{en}"
    );
    assert!(en.contains(r#"<a href="index.en.html" class="u-url">"#), "{en}");
    assert!(
        en.contains(r#"class="nav-link">Home</a>"#) && !en.contains(">More<"),
        "{en}"
    );
    // a page in English alone: at its name's place, in its language
    let us = f.out("us/index.html");
    assert!(
        us.contains(r#"lang="en""#) && us.contains("<title>Us | A blog</title>"),
        "{us}"
    );
    assert!(!us.contains("hreflang"), "{us}");
    // the post in English by its front matter: not converted
    assert!(!f.site().join("output/c/y/index.zh-hans.html").exists());
    let front = f.out("index.html");
    assert_eq!(front.matches("class=\"u-url\"").count(), 2, "{front}");
    let map = f.out("sitemap-2001.xml");
    assert!(map.contains("c/x/index.en.html") && map.contains("c/y/"), "{map}");
    if cfg!(feature = "opencc") {
        let hans = f.out("c/x/index.zh-hans.html");
        assert!(hans.contains(r#"lang="zh-Hans""#), "{hans}");
        assert!(
            hans.contains("开放中文转换") && hans.contains("汉字。<code>漢字</code>"),
            "{hans}"
        );
        assert!(hans.contains("<title>开放中文转换 | 网志</title>"), "{hans}");
        assert!(hans.contains(r#"<span lang="zh-Hans">简体中文</span>"#), "{hans}");
        assert!(
            x.contains(r#"<a href="index.zh-hans.html" hreflang="zh-Hans" lang="zh-Hans">简体中文</a>"#),
            "{x}"
        );
        assert!(map.contains("c/x/index.zh-hans.html"), "{map}");
        assert!(site.warnings().is_empty(), "{:?}", site.warnings());
    } else {
        assert!(!f.site().join("output/c/x/index.zh-hans.html").exists());
        let lite = "translations.zh-Hans: this build has no OpenCC: no page converted";
        assert!(site.warnings().contains(&lite.into()), "{:?}", site.warnings());
    }
    // a page converted costs its two renders: nothing else
    post(
        "posts/c/x.md",
        "---\ntitle: 開放中文轉換\ndate: 2001-01-01\n---\n\n漢字！\n",
    );
    let converted = if cfg!(feature = "opencc") { 2 } else { 1 };
    let s = f.open(Trust::Untrusted).unwrap().build().unwrap();
    assert_eq!(Stats { search: 0, ..s }, stats(1, converted, converted));
}

#[test]
fn preview_renders_unsaved_text() {
    let f = Fixture::new();
    let mut site = f.open(Trust::Untrusted).unwrap();
    site.build().unwrap();
    let html = site
        .preview(&f.site().join("a.md"), "Unsaved, [home](index.md).")
        .unwrap();
    let html = String::from_utf8(html).unwrap();
    assert!(html.contains(r#"Unsaved, <a href="../">home</a>."#), "{html}");
    assert_eq!(site.build().unwrap(), Stats::default());
}

#[test]
fn the_config_is_typed() {
    let f = Fixture::new();
    fs::write(f.site().join("parasite.toml"), "[site]\ntitel = \"x\"\n").unwrap();
    let e = f.open(Trust::Untrusted).err().unwrap();
    assert!(e.0.contains("unknown field `titel`"), "{e}");
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn an_output_that_is_a_link() {
        let f = Fixture::new();
        let served = f.tmp.path().join("served");
        fs::create_dir(&served).unwrap();
        symlink(&served, f.site().join("output")).unwrap();
        // untrusted: refused, unless the builder names the output
        let e = f.open(Trust::Untrusted).err().unwrap();
        assert!(e.0.contains("is a symbolic link in an untrusted site"), "{e}");
        let mut site = f
            .open_with(Trust::Untrusted, Some(f.site().join("output")))
            .unwrap();
        site.build().unwrap();
        assert!(served.join("index.html").is_file());
        // trusted: followed
        fs::remove_dir_all(&served).unwrap();
        fs::create_dir(&served).unwrap();
        f.open(Trust::Trusted).unwrap().build().unwrap();
        assert!(served.join("a/index.html").is_file());
        // a config's output outside the site: trusted only
        fs::write(f.site().join("parasite.toml"), "[site]\noutput = \"../served\"\n").unwrap();
        assert!(f.open(Trust::Untrusted).is_err());
        assert!(f.open(Trust::Trusted).is_ok());
    }

    #[test]
    fn a_link_inside_the_output() {
        let f = Fixture::new();
        let elsewhere = f.tmp.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::create_dir(f.site().join("output")).unwrap();
        symlink(&elsewhere, f.site().join("output/a")).unwrap();
        let e = f.open(Trust::Untrusted).unwrap().build().err().unwrap();
        assert!(
            e.0.contains("a symbolic link in an untrusted site's output"),
            "{e}"
        );
        assert!(!elsewhere.join("index.html").exists());
    }

    #[test]
    fn a_source_that_is_a_link() {
        let f = Fixture::new();
        let secret = f.tmp.path().join("secret.md");
        fs::write(&secret, "SECRET").unwrap();
        symlink(&secret, f.site().join("leak.md")).unwrap();
        symlink(f.site().join("a.md"), f.site().join("alias.md")).unwrap();
        // untrusted: a link inside the site is read, one leading out is not
        f.open(Trust::Untrusted).unwrap().build().unwrap();
        assert!(!f.site().join("output/leak").exists());
        assert!(f.out("alias/index.html").contains("Back"));
        f.open(Trust::Trusted).unwrap().build().unwrap();
        assert!(f.out("leak/index.html").contains("SECRET"));
    }

    /// The site's own theme: libpandoc's directory sandbox sees only the
    /// site and the theme, so a template's partials are confined with it,
    /// by `..` or by a link.
    #[test]
    fn a_theme_reads_only_inside_the_site() {
        let f = Fixture::new();
        let secret = f.tmp.path().join("secret.html");
        fs::write(&secret, "SECRET").unwrap();
        let theme = f.site().join("theme");
        fs::create_dir(&theme).unwrap();
        fs::write(theme.join("inside.html"), "INSIDE").unwrap();
        symlink(&secret, theme.join("link.html")).unwrap();
        fs::write(f.site().join("parasite.toml"), "[site]\ntheme = \"theme\"\n").unwrap();
        let page = |partial: &str| {
            let t = format!("<html><body>${{ {partial}() }}$body$</body></html>\n");
            fs::write(theme.join("page.html"), t).unwrap();
        };
        page("inside");
        f.open(Trust::Untrusted).unwrap().build().unwrap();
        assert!(f.out("index.html").contains("INSIDE"));
        for partial in ["link", "../../secret"] {
            page(partial);
            fs::remove_dir_all(f.site().join("output")).unwrap();
            let e = f.open(Trust::Untrusted).unwrap().build().err().unwrap();
            assert!(e.0.contains("permission denied"), "{e}");
            assert!(!f.site().join("output/index.html").exists());
            f.open(Trust::Trusted).unwrap().build().unwrap();
            assert!(f.out("index.html").contains("SECRET"));
        }
    }
}

/// Folder metadata (Quarto's `_metadata.yml`): its folder's pages take its
/// keys, those of a deeper one first, their own before either; it is an
/// input of those pages alone, so a change to it, a new one or one removed
/// reads, renders and writes its pages and nothing else. A filter a page
/// names (`filters:`, here from its folder) runs if `[filters]` has it,
/// for a trusted site only. A PDF profile (`format: pdf`) costs one more
/// render and write per page that asks for it, typeset by a steered
/// program (its engine typed): trusted only, if this build runs programs
/// and LaTeX is here.
#[test]
fn folder_metadata_and_page_filters() {
    let f = Fixture::new();
    let site = f.site();
    fs::write(
        site.join("parasite.toml"),
        "[[collections]]\ndir = \"\"\nexclude = [\"f\"]\n\n[filters]\n\"up.lua\" = { lua = \"f/up.lua\" }\n\n[profiles.html]\nfile = \"{stem}.html\"\n\n[profiles.pdf]\nwriter = \"pdf\"\nengine = \"pdflatex\"\nfile = \"{stem}.pdf\"\n",
    )
    .unwrap();
    fs::create_dir(site.join("f")).unwrap();
    fs::write(
        site.join("f/up.lua"),
        "function Str(s) if s.text == 'quiet' then return pandoc.Str('LOUD') end end\n",
    )
    .unwrap();
    let pages = fs::read_dir(site.join("sub")).unwrap().count();
    let all = |site: &Path| {
        let n = |d: &Path| {
            fs::read_dir(d)
                .unwrap()
                .filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "md"))
                .count()
        };
        n(site) + n(&site.join("sub"))
    };
    let all = all(&site);
    fs::write(site.join("sub/quiet.md"), "# Quiet\n\nquiet words\n").unwrap();
    let folder = |text: &str| fs::write(site.join("sub/_metadata.yml"), text).unwrap();
    folder("subtitle: From the folder\nfilters: [up.lua]\n");
    let build = |trust| f.open(trust).unwrap().build().unwrap();
    build(Trust::Trusted);
    let quiet = f.out("sub/quiet.html");
    assert!(
        quiet.contains("From the folder") && quiet.contains("LOUD words"),
        "{quiet}"
    );
    assert!(!f.out("a.html").contains("From the folder"));
    // its pages alone (those of its folder)
    folder("subtitle: Again\nfilters: [up.lua]\n");
    let sub = pages + 1;
    assert_eq!(build(Trust::Trusted), stats(sub, sub, sub));
    // a new one, at the root: every page read and rendered; the folder's
    // own subtitle wins in it, so its pages' bytes are the same, not written
    fs::write(site.join("_metadata.yml"), "subtitle: From the root\n").unwrap();
    assert_eq!(build(Trust::Trusted), stats(all + 1, all + 1, all + 1 - sub));
    assert!(f.out("a.html").contains("From the root"));
    assert!(f.out("sub/quiet.html").contains("Again"));
    // one removed: its pages
    fs::remove_file(site.join("sub/_metadata.yml")).unwrap();
    assert_eq!(build(Trust::Trusted), stats(sub, sub, sub));
    assert!(f.out("sub/quiet.html").contains("From the root"));
    // untrusted: the filter is not run, and said so
    folder("filters: [up.lua, nothing.lua]\nformat:\n  html: default\n  pdf: default\n");
    let mut untrusted = f.open(Trust::Untrusted).unwrap();
    untrusted.build().unwrap();
    let mut warnings = warned(&untrusted);
    warnings.sort();
    let programs = match cfg!(feature = "subprocess") {
        true => "an untrusted site cannot run programs",
        false => "this build cannot run programs",
    };
    assert_eq!(
        warnings,
        [
            format!("{sub} pages name the filter `nothing.lua`: not in [filters]: not run"),
            "filters.\"up.lua\": filter `f/up.lua`: an untrusted site's Lua filters are not run: skipped"
                .into(),
            format!("profile `pdf`: PDF: {programs}: skipped"),
        ]
    );
    assert!(f.out("sub/quiet.html").contains("quiet words"));
    // trusted, with LaTeX: each of the folder's pages a PDF too, one more
    // render and write each (pdflatex: pandoc's template under LuaTeX wants
    // selnolig, which not every TeX has)
    let latex = std::process::Command::new("pdflatex")
        .arg("--version")
        .output()
        .is_ok();
    if cfg!(all(unix, feature = "subprocess")) && latex {
        let mut site = f.open(Trust::Trusted).unwrap();
        site.build().unwrap();
        assert!(f.site().join("output/sub/quiet.pdf").is_file());
        assert!(f.out("sub/quiet.html").contains(r#"href="quiet.pdf""#));
        folder("filters: [up.lua]\nformat:\n  html: default\n  pdf: default\nnumber-sections: true\n");
        assert_eq!(build(Trust::Trusted), stats(sub, 2 * sub, 2 * sub));
    }
}

/// The para theme's navigation: eight levels of sections shown, each
/// level's entry partial naming the next (none naming itself, which pandoc
/// would expand fifty levels deep at every page); nine an error at open
/// that says how deep, never a navigation cut short.
#[test]
fn the_navigation_eight_levels_deep() {
    let nested = |n: usize| {
        let mut entry = String::from("{ text = \"L1\", href = \"index.md\" }");
        for level in (1..n).rev() {
            entry = format!("{{ text = \"S{level}\", menu = [{entry}] }}");
        }
        format!("[site]\ntheme = \"para\"\n\n[[nav]]\ntext = \"Top\"\nmenu = [{entry}]\n")
    };
    let f = Fixture::new();
    // the bar's entry is a level of its own: 8 in all
    fs::write(f.site().join("parasite.toml"), nested(7)).unwrap();
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    let page = f.out("index.html");
    assert!(page.contains(">L1</a>"), "{page}");
    for level in 1..7 {
        assert!(
            page.contains(&format!("<summary>S{level}</summary>")),
            "S{level}: {page}"
        );
    }
    fs::write(f.site().join("parasite.toml"), nested(8)).unwrap();
    let e = f
        .open(Trust::Untrusted)
        .err()
        .expect("nine levels: an error")
        .to_string();
    assert!(e.contains("9 levels deep") && e.contains("8 at most"), "{e}");
}
