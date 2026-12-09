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

    /// A site of `n` pages, each linking to the one before.
    fn pages(n: usize) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("site")).unwrap();
        let f = Fixture { tmp };
        for i in 0..n {
            f.page(i);
        }
        f
    }

    fn page(&self, i: usize) {
        let text = format!(
            "---\ntitle: Page {i}\n---\n\nAfter [the one before](p{}.md).\n",
            i.saturating_sub(1)
        );
        fs::write(self.site().join(format!("p{i}.md")), text).unwrap();
    }

    fn site(&self) -> PathBuf {
        self.tmp.path().join("site")
    }

    fn open(&self, trust: Trust) -> parasite::Result<Site> {
        self.open_with(trust, None)
    }

    fn open_with(&self, trust: Trust, output: Option<PathBuf>) -> parasite::Result<Site> {
        let cache = Some(self.tmp.path().join("cache"));
        Site::open(self.site(), trust, Options { output, cache })
    }

    fn out(&self, page: &str) -> String {
        fs::read_to_string(self.site().join("output").join(page)).unwrap()
    }
}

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

fn stats(read: usize, render: usize, write: usize) -> Stats {
    Stats { read, render, write }
}

#[test]
fn the_fixture_builds_valid_xhtml() {
    for trust in [Trust::Untrusted, Trust::Trusted] {
        let f = Fixture::new();
        let mut site = f.open(trust).unwrap();
        // three pages and the index of pages
        assert_eq!(site.build().unwrap(), stats(3, 4, 4));
        assert_eq!(site.check().unwrap(), vec![]);
        let index = f.out("index.html");
        assert!(index.contains(r#"href="a/""#), "{index}");
        assert!(index.contains(r#"href="sub/b/#sec""#), "{index}");
        assert!(index.contains(r#"href="https://pandoc.org""#), "{index}");
        assert!(index.contains("Fixture &amp; friends"), "{index}");
        assert!(
            index.contains("<title>1 &lt; 2 &amp; 3 – Fixture &amp; friends</title>"),
            "{index}"
        );
        let b = f.out("sub/b/index.html");
        assert!(b.contains(r#"href="../../a/""#), "{b}");
        assert!(b.contains(r#"href="missing.md""#), "{b}");
        assert!(
            b.contains("<title>sub/b.md – Fixture &amp; friends</title>"),
            "{b}"
        );
        let all = f.out("all/index.html");
        assert!(all.contains(r#"<a href="../sub/b/">sub/b/</a>"#), "{all}");
    }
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

/// DESIGN's test: one more page in a site of 10 and of 1,000 runs the same
/// nodes. The new page is read, rendered and written, and so is the index
/// of pages (one node; M1's listings are buckets).
#[test]
fn one_more_page_costs_the_same() {
    let mut counts = Vec::new();
    for n in [10, 1000] {
        let f = Fixture::pages(n);
        let mut site = f.open(Trust::Untrusted).unwrap();
        assert_eq!(site.build().unwrap(), stats(n, n + 1, n + 1));
        f.page(n);
        counts.push(f.open(Trust::Untrusted).unwrap().build().unwrap());
        // and through the editor's door: no walk
        f.page(n + 1);
        counts.push(site.update(&[f.site().join(format!("p{}.md", n + 1))]).unwrap());
    }
    eprintln!("one more page: {counts:?}");
    assert!(counts.iter().all(|c| *c == stats(1, 2, 2)), "{counts:?}");
}

#[test]
fn a_change_stops_where_its_value_does() {
    let f = Fixture::new();
    f.open(Trust::Untrusted).unwrap().build().unwrap();
    // the text: that page alone (its record is the same)
    fs::write(f.site().join("a.md"), "---\ntitle: First\n---\n\nOther words.\n").unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(1, 1, 1));
    // the title: also the index of pages, not the pages linking to it
    fs::write(f.site().join("a.md"), "---\ntitle: Second\n---\n\nOther words.\n").unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(1, 2, 2));
    // a site input: every page, nothing read
    fs::write(f.site().join("parasite.toml"), "[site]\ntitle = \"New\"\n").unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 4, 4));
    // a page removed: its output too; its linkers render again (the link
    // is left as written)
    fs::remove_file(f.site().join("a.md")).unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 3, 3));
    assert!(!f.site().join("output/a/index.html").exists());
    // the output removed: written again, nothing read
    fs::remove_dir_all(f.site().join("output")).unwrap();
    assert_eq!(f.open(Trust::Untrusted).unwrap().build().unwrap(), stats(0, 3, 3));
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
