//! para.site, a static site generator on pandoc: the library (DESIGN.md).
//!
//! ```no_run
//! use parasite::{Options, Site, Trust};
//!
//! let mut site = Site::open("my-site", Trust::Untrusted, Options::default())?;
//! site.build()?; // everything out of date
//! site.update(&["my-site/new.md".into()])?; // after a save
//! # Ok::<(), parasite::Error>(())
//! ```
//!
//! A site is a graph: each source is read once into a document and its
//! [`Record`] (source → read), each page rendered from its document, the
//! records of the pages it links to and the site inputs (render), and written
//! when its bytes differ from what is there (write). Every node has a key, a
//! hash of its inputs, kept in a cache outside the site: a node whose key did
//! not change does not run.

mod callout;
pub mod check;
pub mod config;
mod derive;
pub mod engine;
mod files;
mod gallery;
mod graph;
mod lang;
mod listing;
mod media;
mod nav;
mod notebook;
mod profile;
mod quarto;
mod record;
#[cfg(feature = "search")]
mod search;
#[cfg(feature = "webview")]
pub mod webview;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use panir::{Block, Inline, MetaValue};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use config::{Collection, Config};
use derive::{Derived, derive, segment, year, years};
#[cfg(feature = "libpandoc")]
pub use engine::Libpandoc;
pub use engine::{
    Cwd, Document, Engine, Filter, MakeEngine, Program, Programs, Reader, Trust, Writer, may_run, programs,
};
use files::{confined, copy_file, io, output_dir, walk, write_file};
pub use listing::Listing;
pub use record::Record;
use record::{collection, flag, href, is_dir, local_page, out_file, page_dir, place, record, relative};

/// What went wrong, said for a person.
#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

#[cfg(feature = "libpandoc")]
impl From<libpandoc::Error> for Error {
    fn from(e: libpandoc::Error) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A built-in theme: its templates (written to the cache, as pandoc reads
/// templates from files) and its assets (written to the output).
struct Theme {
    name: &'static str,
    templates: &'static [(&'static str, &'static str)],
    assets: &'static [(&'static str, &'static str)],
}
const SLIDY: (&str, &str) = ("slidy.html", include_str!("theme/bootblog4/slidy.html"));
/// Open Graph's tags, a partial of every page and deck of both themes.
const OG: (&str, &str) = ("og.html", include_str!("theme/para/og.html"));
/// How deep the `para` theme's navigation may go (a bar's, a menu's, a
/// sidebar's sections in sections): one partial a level, as pandoc's
/// templates expand a partial when the template is compiled, at every
/// call, and a partial naming itself would be expanded to their limit, 50
/// levels, each read and parsed again (most of a small page's time). A
/// deeper navigation is an error, not cut.
const NAV_DEPTH: usize = 8;

/// The `para` theme's entry partials, `item.html` (level 1), `item2.html`,
/// ... `item{NAV_DEPTH}.html`: the theme's `item.html` for the odd levels
/// (its sections under `menu`), its `item2.html` for the even ones (under
/// `items`), each naming the next level's, the last none (it has no
/// sections: `Nav::depth`).
fn nav_levels() -> Vec<(String, String)> {
    let name = |k: usize| match k {
        1 => "item".to_string(),
        k => format!("item{k}"),
    };
    (1..=NAV_DEPTH)
        .map(|k| {
            let (text, key, next) = match k % 2 {
                1 => (include_str!("theme/para/item.html"), "menu", "item2"),
                _ => (include_str!("theme/para/item2.html"), "items", "item"),
            };
            let call = format!("${{ it.{key}:{next}() }}");
            let to = match k {
                NAV_DEPTH => String::new(),
                k => format!("${{ it.{key}:{}() }}", name(k + 1)),
            };
            (format!("{}.html", name(k)), text.replace(&call, &to))
        })
        .collect()
}

/// bootblog4, the default: its style sheets in one file.
const BOOTBLOG4: Theme = Theme {
    name: "bootblog4",
    templates: &[
        ("page.html", include_str!("theme/bootblog4/page.html")),
        SLIDY,
        OG,
    ],
    assets: &[(
        "assets/css/all-nocdn.css",
        concat!(
            include_str!("theme/bootblog4/bootstrap.css"),
            include_str!("theme/bootblog4/rst_base.css"),
            include_str!("theme/bootblog4/nikola_rst.css"),
            include_str!("theme/bootblog4/code.css"),
            include_str!("theme/bootblog4/theme.css"),
            include_str!("theme/bootblog4/bootblog.css"),
            include_str!("theme/bootblog4/custom.css"),
        ),
    )],
};
/// para, the small theme (`theme/para/README.md`).
const PARA: Theme = Theme {
    name: "para",
    templates: &[
        ("page.html", include_str!("theme/para/page.html")),
        ("sidebar.html", include_str!("theme/para/sidebar.html")),
        ("revealjs.html", include_str!("theme/para/revealjs.html")),
        SLIDY,
        OG,
    ],
    assets: &[
        ("assets/para.css", include_str!("theme/para/para.css")),
        ("assets/para.js", include_str!("theme/para/para.js")),
    ],
};
/// What a deck needs (a profile whose writer is `revealjs`), written into
/// a site that has one: reveal.js itself, a copy pinned
/// (`theme/revealjs/README.md`), and the `para` theme's style of a deck.
const REVEALJS: [(&str, &str); 8] = [
    (
        "assets/para-reveal.css",
        include_str!("theme/para/para-reveal.css"),
    ),
    (
        "assets/revealjs/dist/reset.css",
        include_str!("theme/revealjs/dist/reset.css"),
    ),
    (
        "assets/revealjs/dist/reveal.css",
        include_str!("theme/revealjs/dist/reveal.css"),
    ),
    (
        "assets/revealjs/dist/reveal.js",
        include_str!("theme/revealjs/dist/reveal.js"),
    ),
    (
        "assets/revealjs/dist/plugin/notes.js",
        include_str!("theme/revealjs/dist/plugin/notes.js"),
    ),
    (
        "assets/revealjs/dist/plugin/search.js",
        include_str!("theme/revealjs/dist/plugin/search.js"),
    ),
    (
        "assets/revealjs/dist/plugin/zoom.js",
        include_str!("theme/revealjs/dist/plugin/zoom.js"),
    ),
    (
        "assets/revealjs/dist/plugin/math.js",
        include_str!("theme/revealjs/dist/plugin/math.js"),
    ),
];
/// A gallery's lightbox, written into a site with a gallery: PhotoSwipe, a
/// copy pinned (`theme/photoswipe/README.md`), and the script starting it.
const PHOTOSWIPE: [(&str, &str); 4] = [
    (
        "assets/photoswipe/photoswipe-lightbox.esm.min.js",
        include_str!("theme/photoswipe/dist/photoswipe-lightbox.esm.min.js"),
    ),
    (
        "assets/photoswipe/photoswipe.esm.min.js",
        include_str!("theme/photoswipe/dist/photoswipe.esm.min.js"),
    ),
    (
        "assets/photoswipe/photoswipe.css",
        include_str!("theme/photoswipe/dist/photoswipe.css"),
    ),
    (
        "assets/photoswipe/gallery.js",
        include_str!("theme/photoswipe/gallery.js"),
    ),
];
/// paragraphic's viewer, the post graph's (`theme/paragraphic/README.md`).
const VIEWER: [(&str, &str); 3] = [
    ("paragraphic.js", include_str!("theme/paragraphic/paragraphic.js")),
    (
        "paragraphic-local.js",
        include_str!("theme/paragraphic/paragraphic-local.js"),
    ),
    (
        "paragraphic.css",
        include_str!("theme/paragraphic/paragraphic.css"),
    ),
];
/// Where the site's MathJax config is written.
const MATHJAX: &str = "assets/js/mathjax-config.js";
/// Where the sitemap is named for crawlers, unless the site has its own.
const ROBOTS: &str = "robots.txt";
/// The cache's layout and what a read keeps: a new one reads everything
/// again.
const CACHE: &str = "m3j";
/// A folder's metadata, under each of its pages' (Quarto's).
const FOLDER: &str = "_metadata.yml";
/// The reader of every source but notebooks.
const FROM: &str = "markdown";
/// The reader of notebooks: pandoc's, its Markdown cells with the two
/// extensions pandoc's Markdown has on and its `ipynb` reader off (curly
/// quotes, footnotes within a cell).
const IPYNB: &str = "ipynb+smart+footnotes";
/// A profile's file that is the page itself (`a/b.md` at `a/b.html`).
const STEM_HTML: &str = "{stem}.html";
/// A profile's file beside it, named after it (`{stem}.pdf`: `a/b.pdf`;
/// `{stem}-slides.html`: `a/b-slides.html`).
const STEM: &str = "{stem}";
/// The profile of the derived pages, and of a page at a file's URL
/// (`404.html`).
const HTML: &str = "html";
/// Where in the cache a preview keeps the images it puts beside its page,
/// by their hash (several previews at once share it).
const PREVIEW: &str = "preview";

/// What a URL of a site is without a build ([`Site::resource`]): what a
/// previewed page asks for, resolved in memory and from the site's
/// sources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resource {
    /// Bytes the library holds or makes (a built-in theme's asset, the
    /// MathJax config).
    Bytes { bytes: Cow<'static, [u8]> },
    /// A file to serve as it is (a static file, a file of a `[media]`
    /// directory, an image a preview put beside its page): resolved, and
    /// confined to the site by the build's own rules.
    File(PathBuf),
    /// Another page of the site: its source (absolute), which an editor
    /// may open.
    Page(PathBuf),
}

/// What the builder decides, outside the site.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Where to write, instead of the config's `output`: the builder's
    /// choice, so taken as it is, links followed, trusted or not.
    pub output: Option<PathBuf>,
    /// The cache directory (default `para/<hash of the site's path>` in the
    /// system's cache directory).
    pub cache: Option<PathBuf>,
    /// The config, instead of the site's `parasite.toml`: the builder's
    /// choice, read wherever it is.
    pub config: Option<PathBuf>,
    /// Where the programs this site's build starts are found first, and
    /// the environment they are given (an editor's: a site's own
    /// environment, found by it): the builder's choice, never the site's.
    /// The default: the process's `PATH` and environment.
    pub programs: Programs,
    /// What runs pandoc (DESIGN, "Engine"): by default libpandoc in this
    /// process (the `libpandoc` feature; a build without it must give one).
    pub engine: Option<MakeEngine>,
}

/// The nodes that ran.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub read: usize,
    pub render: usize,
    /// Outputs written: rendered, and different from what was there.
    pub write: usize,
    /// Files the search step wrote (it runs when a page it indexes
    /// changed): Pagefind's, whole-site, apart from the nodes.
    pub search: usize,
}

/// What a check found: how many HTML files it read, and each that does
/// not parse as XML, with its first fault.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub files: usize,
    pub faults: Vec<(String, String)>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Source {
    size: u64,
    mtime: u128,
    /// The read node's key: its document's name in the cache.
    read: String,
    record: Record,
    /// The files it includes (the include step), each with its size and
    /// time: a change to one reads it again.
    #[serde(default)]
    includes: Vec<(String, u64, u128)>,
}

/// The cache's index: each source's last read, each output's last render.
#[derive(Default, Serialize, Deserialize)]
struct Index {
    /// The reads' settings they were made with: others, all are read again.
    settings: String,
    sources: BTreeMap<String, Source>,
    /// Each output's render key, and the file para.site left there.
    outputs: BTreeMap<String, (String, Stamp)>,
    /// The search step's key, and the files it wrote in `pagefind/`.
    #[serde(default)]
    search: (String, Vec<(String, Stamp)>),
}

/// A file's size and modification time: the file para.site left in the
/// output, which a build into another directory, or a file put in its
/// place, does not match (DESIGN, "Keys").
type Stamp = (u64, u128);

/// The stamp of the file at `path`, if there is one.
fn stamp(path: &Path) -> Option<Stamp> {
    fs::metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| (m.len(), mtime(&m)))
}

/// A profile as this build makes it: its template a file, its filters
/// those it may run.
struct Profile {
    writer: String,
    /// A PDF's typesetter (its writer `pdf`).
    engine: Option<config::PdfEngine>,
    /// The theme's template; pandoc's own for a PDF.
    template: Option<PathBuf>,
    file: String,
    label: String,
    css: Vec<String>,
    filters: Vec<Filter>,
    include_after: String,
    email_obfuscation: config::EmailObfuscation,
    show_image: bool,
    /// A PDF engine's own arguments.
    engine_opts: Vec<String>,
    /// Its metadata file's (`metadata-file`), under each page's own.
    meta: panir::Meta,
}

pub struct Site {
    root: PathBuf,
    trust: Trust,
    output: PathBuf,
    cache: PathBuf,
    config: Config,
    /// The built-in theme (its assets are written), or none: the site's.
    builtin: Option<&'static Theme>,
    /// The navigation bar and the sidebar, resolved; and the bar in each
    /// language that has its own (`translations`), by its tag.
    nav: nav::Nav,
    navs: BTreeMap<String, nav::Nav>,
    /// The conversions into the site's other languages, by tag.
    converters: BTreeMap<String, lang::Converter>,
    /// Each page's versions (it, and in other languages), by source:
    /// (language, URL), the page first. Set each build.
    versions: BTreeMap<String, Vec<(String, String)>>,
    reader: Reader,
    /// The include step's roots, if it runs.
    includes: Option<Vec<PathBuf>>,
    /// citeproc's bibliography and style: it runs at the render, after the
    /// profile's filters.
    citeproc: [Option<PathBuf>; 2],
    /// The bibliography's entries and the URLs each names, for the post
    /// graph: read once, at open.
    references: BTreeMap<String, Vec<String>>,
    profiles: BTreeMap<String, Profile>,
    /// The filters pages may name (`filters`), those this build runs.
    named: BTreeMap<String, Filter>,
    /// The pandoc templates that show listings, by the `template` they
    /// name (`[listing-templates]`), those this build reads.
    listing_templates: BTreeMap<String, PathBuf>,
    /// The theme's template of a sidebar's file (`sidebar.html`), if any.
    sidebar_template: Option<PathBuf>,
    /// What opening left out, and why: the first warnings of each build.
    left_out: Vec<String>,
    /// Directories in the site that hold no sources (the output, the theme).
    skip: Vec<PathBuf>,
    /// The reader's settings and the site inputs, hashed.
    settings: String,
    inputs: String,
    /// The site's years, from the first to the last of its pages' dates:
    /// a derived value, so what shows it renders again only when it
    /// changes.
    years: String,
    /// Whether the feed is written (the site has a post): a derived value
    /// too, so the pages link to it only then.
    fed: bool,
    engine: Box<dyn Engine>,
    /// Where the programs the build starts are found (the builder's).
    programs: Programs,
    index: Index,
    warnings: Vec<String>,
}

impl Site {
    /// Open the site in `dir`: its config and theme are read now (a change to
    /// either: open it again).
    pub fn open(dir: impl AsRef<Path>, trust: Trust, options: Options) -> Result<Site> {
        let dir = dir.as_ref();
        let root = dir.canonicalize().map_err(io(dir))?;
        let config_path = options
            .config
            .clone()
            .unwrap_or_else(|| root.join("parasite.toml"));
        let config_text = match (&options.config, config_path.exists()) {
            (Some(given), _) => fs::read_to_string(given).map_err(io(given))?,
            (None, true) => {
                let real = confined(&root, &config_path, trust)?;
                fs::read_to_string(&real).map_err(io(&real))?
            }
            (None, false) => String::new(),
        };
        let mut config: Config =
            toml::from_str(&config_text).map_err(|e| Error(format!("{}: {e}", config_path.display())))?;
        if config.collections.is_empty() {
            config.collections.push(Collection {
                dir: String::new(),
                out: String::new(),
                listed: false,
                profiles: vec![HTML.into()],
                ext: vec![".md".into()],
                exclude: vec![],
            });
        }
        for c in &mut config.collections {
            c.dir = c.dir.trim_matches('/').into();
        }
        // a sidebar's entries from a file of the site's: not a site input
        // (as the config is), since a sidebar is a file of its own, keyed
        // by its entries, and a page by which sidebar it shows
        for (i, s) in config.sidebars.iter_mut().enumerate() {
            let Some(file) = s.file.take() else { continue };
            let whose = format!("sidebars[{i}].file: {}", file.display());
            if !s.contents.is_empty() {
                return Err(Error(format!(
                    "{whose}: a sidebar has `contents` or `file`, not both"
                )));
            }
            let real = confined(&root, &root.join(&file), trust)?;
            let text = fs::read_to_string(&real).map_err(io(&real))?;
            let entries: config::SidebarFile =
                toml::from_str(&text).map_err(|e| Error(format!("{whose}: {e}")))?;
            s.contents = entries.contents;
        }

        let cache = match options.cache {
            Some(c) => c,
            None => {
                let id = blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex();
                let dir = dirs::cache_dir()
                    .ok_or_else(|| Error("no cache directory on this system: give one".into()))?;
                dir.join("para").join(&id[..16])
            }
        };
        fs::create_dir_all(cache.join("docs")).map_err(io(&cache))?;
        // where a tool runs (DESIGN, "Trust": programs)
        fs::create_dir_all(cache.join("empty")).map_err(io(&cache))?;
        let output = output_dir(&root, &config.site.output, options.output, trust)?;

        let builtin = match config.site.theme.as_ref().map(|t| t.to_str()) {
            None | Some(Some("bootblog4")) => Some(&BOOTBLOG4),
            Some(Some("para")) => Some(&PARA),
            _ => None,
        };
        let theme = match (builtin, &config.site.theme) {
            (Some(t), _) => {
                let theme = cache.join("theme");
                let _ = fs::remove_dir_all(&theme);
                fs::create_dir_all(&theme).map_err(io(&theme))?;
                for (name, text) in t.templates {
                    write_file(&theme.join(name), text.as_bytes())?;
                }
                if t.name == PARA.name {
                    for (name, text) in nav_levels() {
                        write_file(&theme.join(name), text.as_bytes())?;
                    }
                }
                theme
            }
            (None, t) => confined(&root, &root.join(t.as_ref().expect("a theme")), trust)?,
        };
        if root.starts_with(&theme) {
            return Err(Error(format!(
                "theme: {} holds the site; a theme is a directory of its own",
                theme.display()
            )));
        }

        // the filters this build runs, and the profiles it makes
        let mut left_out = Vec::new();
        let mut code = Vec::new();
        config.profiles.entry(HTML.into()).or_default();
        let read = &config.read;
        // a Quarto filter (and a Lua one a page names, `quarto`) behind
        // the shim of Quarto's API (`quarto.doc`)
        let mut filters = |fs: &[Filter], whose: &str, quarto: bool| -> Result<Vec<Filter>> {
            let run = runnable(fs, whose, &root, trust, &mut left_out, &mut code)?;
            let shim = |f| match f {
                Filter::Quarto(p) => Ok(Filter::Lua(lua_shim(&cache, &root, &p)?)),
                Filter::Lua(p) if quarto => Ok(Filter::Lua(lua_shim(&cache, &root, &p)?)),
                f => Ok(f),
            };
            run.into_iter().map(shim).collect()
        };
        let reader = Reader {
            format: read.from.clone().unwrap_or(FROM.into()),
            filters: filters(&read.filters, "read", false)?,
            default_image_extension: read.default_image_extension.clone(),
            ipynb_output: read.ipynb.output.clone(),
            include: None,
            dir: None,
            input: None,
            metadata_file: None,
        };
        let (mut profiles, mut skipped) = (BTreeMap::new(), vec![]);
        for (name, p) in &config.profiles {
            // a PDF: typeset by an engine its input steers (LaTeX, Typst)
            let pdf = p.writer == "pdf";
            if let Some(why) = pdf.then(|| programs(Program::Steered, trust).err()).flatten() {
                skipped.push(format!("profile `{name}`: PDF: {why}: skipped"));
                continue;
            }
            if !segment(&p.file) || (p.file.contains('{') && !p.file.starts_with(STEM)) {
                return Err(Error(format!(
                    "profiles.{name}.file: {}: not a file name",
                    p.file
                )));
            }
            let profile = Profile {
                writer: p.writer.clone(),
                engine: pdf.then_some(p.engine),
                // (a PDF's: pandoc's own)
                template: (!pdf).then(|| theme.join(&p.template)),
                file: p.file.clone(),
                label: p.label.clone().unwrap_or_else(|| name.clone()),
                css: p.css.clone(),
                filters: filters(&p.filters, &format!("profile `{name}`"), false)?,
                include_after: p.include_after.clone(),
                email_obfuscation: p.email_obfuscation,
                show_image: p.show_image,
                engine_opts: p.pdf_engine_opts.clone(),
                meta: Default::default(),
            };
            profiles.insert(name.clone(), profile);
        }
        // the filters a page may name, by that name; a Lua one with
        // Quarto's `quarto.doc` (the shim, in the cache)
        let mut named = BTreeMap::new();
        for (n, f) in &config.filters {
            for f in filters(std::slice::from_ref(f), &format!("filters.\"{n}\""), true)? {
                named.insert(n.clone(), f);
            }
        }
        left_out.append(&mut skipped);
        // the include step's roots: the site, and those the config names
        // (outside the site, trusted only: DESIGN, "Trust")
        let includes = config.read.include_roots.as_ref().map(|roots| {
            let mut all = vec![root.clone()];
            for r in roots {
                match confined(&root, &root.join(r), trust) {
                    Ok(real) if real.is_dir() => all.push(real),
                    Ok(_) => left_out.push(format!("read.include-roots: {r}: not a directory: left out")),
                    Err(e) => left_out.push(format!("read.include-roots: {e}: left out")),
                }
            }
            all
        });
        code.push(format!("{includes:?}").into_bytes());
        if config.search.is_some() && !cfg!(feature = "search") {
            left_out.push("search: this build has none: skipped".into());
            config.search = None;
        }
        let mut converters = BTreeMap::new();
        for (l, t) in &config.translations {
            let Some(name) = &t.convert else { continue };
            match lang::Converter::new(name) {
                Ok(c) => drop(converters.insert(l.clone(), c)),
                Err(why) if cfg!(feature = "opencc") => {
                    return Err(Error(format!("translations.{l}.convert: {why}")));
                }
                Err(why) => left_out.push(format!("translations.{l}: {why}: no page converted")),
            }
        }
        if profiles.get(HTML).is_none_or(|p| p.engine.is_some()) {
            return Err(Error("profiles.html: the pages' profile, not a PDF".into()));
        }
        // pandoc's metadata file, read inside the site when untrusted
        let mut reader = reader;
        if let Some(p) = &read.metadata_file {
            let real = confined(&root, &root.join(p), trust)?;
            code.push(fs::read(&real).map_err(io(&real))?);
            reader.metadata_file = Some(real);
        }
        // citeproc's files, read inside the site when untrusted
        let mut citeproc = [None, None];
        for (field, path) in citeproc.iter_mut().zip([&read.bibliography, &read.csl]) {
            if let Some(p) = path {
                let real = confined(&root, &root.join(p), trust)?;
                code.push(fs::read(&real).map_err(io(&real))?);
                *field = Some(real);
            }
        }
        let all = (reader.filters.iter())
            .chain(profiles.values().flat_map(|p| &p.filters))
            .chain(named.values());
        let engine: Box<dyn Engine> = match &options.engine {
            Some(make) => (make.0)(vec![root.clone(), theme.clone()], &all.collect::<Vec<_>>())?,
            #[cfg(feature = "libpandoc")]
            None => Box::new(Libpandoc::new(
                vec![root.clone(), theme.clone()],
                all,
                options.programs.clone(),
            )?),
            #[cfg(not(feature = "libpandoc"))]
            None => {
                drop(all);
                return Err(Error(
                    "this build has no pandoc of its own: give it an engine".into(),
                ));
            }
        };
        // the reads' settings: the versions, the mode, the files the
        // settings name (filters, citeproc's, the metadata file), and every
        // setting the read consults: `[read]` whole, and `[media]` and
        // `[files]` (where it finds the files a page names). A source whose
        // bytes did not change is not hashed again, so a setting missing
        // here is a change no warm build sees.
        let mut settings = vec![
            env!("CARGO_PKG_VERSION").as_bytes().to_vec(),
            CACHE.as_bytes().to_vec(),
            engine.version().into_bytes(),
            format!("{trust:?}").into_bytes(),
        ];
        settings.extend(code);
        let consulted = (&config.read, &config.media, &config.files);
        settings.push(format!("{consulted:?}").into_bytes());
        let settings = key(&settings);
        // the site inputs: the config, the MathJax macros, and every file
        // of the theme
        let mut inputs = vec![settings.clone().into_bytes(), config_text.into_bytes()];
        if let Some(file) = config.mathjax.remove("macros-file") {
            let file = file
                .as_str()
                .ok_or_else(|| Error("mathjax.macros-file: not a path".into()))?;
            let real = confined(&root, &root.join(file), trust)?;
            let text = fs::read(&real).map_err(io(&real))?;
            let macros: toml::Table =
                serde_json::from_slice(&text).map_err(|e| Error(format!("{}: {e}", real.display())))?;
            let tex = config.mathjax.entry("tex").or_insert(toml::Table::new().into());
            if let Some(tex) = tex.as_table_mut() {
                let all = tex.entry("macros").or_insert(toml::Table::new().into());
                all.as_table_mut()
                    .into_iter()
                    .for_each(|t| t.extend(macros.clone()));
            }
            inputs.push(text);
        }
        // each profile's metadata file, read once (a site input)
        for (name, p) in &config.profiles {
            let (Some(file), Some(profile)) = (&p.metadata_file, profiles.get_mut(name)) else {
                continue;
            };
            let real = confined(&root, &root.join(file), trust)?;
            let text = fs::read(&real).map_err(io(&real))?;
            let yaml = [&b"---\n"[..], &text, b"\n---\n"].concat();
            profile.meta = engine.read(&yaml, &Reader::plain(FROM), trust)?.meta;
            inputs.push(text);
        }
        for f in walk(&root, &theme, &[], trust)? {
            let path = theme.join(&f);
            inputs.push(f.into_bytes());
            inputs.push(fs::read(&path).map_err(io(&path))?);
        }
        // the listings' templates, the site's code: read inside the site
        // when untrusted (pandoc then reads them, and the partials they
        // name, in its sandbox, as the site's theme); site inputs, as the
        // theme's files are
        let mut listing_templates = BTreeMap::new();
        for (name, t) in &config.listing_templates {
            match confined(&root, &root.join(t), trust) {
                Ok(real) => {
                    inputs.push(name.clone().into_bytes());
                    inputs.push(fs::read(&real).map_err(io(&real))?);
                    listing_templates.insert(name.clone(), real);
                }
                Err(e) => left_out.push(format!("listing-templates.\"{name}\": {e}: left out")),
            }
        }
        let inputs = key(&inputs);

        let index = fs::read(cache.join("index.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut skip = vec![output.clone(), theme.clone()];
        skip.extend(config.files.keys().map(|d| root.join(d)));
        // the theme's template of a sidebar's file, if it has one (`para`)
        let sidebar_template = Some(theme.join("sidebar.html")).filter(|t| t.is_file());
        let mut site = Site {
            includes,
            sidebar_template,
            nav: nav::Nav::default(),
            navs: BTreeMap::new(),
            converters,
            versions: BTreeMap::new(),
            skip,
            reader,
            citeproc,
            references: BTreeMap::new(),
            profiles,
            named,
            listing_templates,
            left_out,
            builtin,
            config,
            root,
            trust,
            output,
            cache,
            settings,
            inputs,
            years: String::new(),
            fed: false,
            engine,
            programs: options.programs,
            index,
            warnings: Vec::new(),
        };
        if site.config.graph.is_some()
            && let Some(b) = site.citeproc[0].clone()
        {
            site.references = site.references(vec![b])?;
        }
        // the last build's records as this config places them, and what a
        // page shows of the whole site (its years, the feed), for a
        // preview: a build sets them again
        site.place_all();
        (site.nav, site.navs) = site.resolve_nav()?;
        let records = site.index.sources.values().map(|s| &s.record);
        let records = records.filter(|r| !r.draft);
        site.years = years(records.clone().map(|r| r.date.as_str()));
        site.fed = site.config.site.feed
            && records
                .clone()
                .any(|r| derive::post(r) && year(&r.date).is_some());
        Ok(site)
    }

    /// Every entry of the bibliography `files`, by key, with the URLs it
    /// names: citeproc's own list, all cited (`nocite: '@*'`), in one call.
    fn references(&self, files: Vec<PathBuf>) -> Result<BTreeMap<String, Vec<String>>> {
        let doc = (self.engine).read(b"---\nnocite: '@*'\n---\n", &Reader::plain(FROM), self.trust)?;
        let writer = Writer {
            format: "json".into(),
            template: self.profiles[HTML].template.clone(),
            variables: BTreeMap::new(),
            page_filters: vec![],
            filters: vec![],
            toc: None,
            bibliography: files,
            csl: self.citeproc[1].clone(),
            email_obfuscation: Default::default(),
            number_sections: false,
            top_level_division: None,
            slide_level: None,
            dir: None,
            post: None,
        };
        let json = self.engine.write(&doc, &writer, self.trust)?;
        let doc: Document = panir::from_slice(&json).map_err(|e| Error(e.to_string()))?;
        struct Entries(BTreeMap<String, Vec<String>>, Option<String>);
        impl panir::Visit for Entries {
            fn visit_block(&mut self, x: &panir::Block) {
                if let panir::Block::Div(d) = x
                    && let Some(k) = d.attr.identifier.strip_prefix("ref-")
                {
                    self.0.entry(k.into()).or_default();
                    self.1 = Some(k.into());
                }
                panir::walk_block_ref(self, x);
            }
            fn visit_inline(&mut self, x: &Inline) {
                if let (Inline::Link(l), Some(k)) = (x, &self.1) {
                    let urls = self.0.entry(k.clone()).or_default();
                    urls.push(l.target.url.to_string());
                }
                panir::walk_inline_ref(self, x);
            }
        }
        let mut entries = Entries(BTreeMap::new(), None);
        panir::Visit::visit_pandoc(&mut entries, &doc);
        Ok(entries.0)
    }

    /// What the last build left out, and why: one line each.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Where the pages are written.
    pub fn output(&self) -> &Path {
        &self.output
    }

    /// Build what is out of date, finding what changed by walking the site.
    pub fn build(&mut self) -> Result<Stats> {
        let sources = walk(&self.root, &self.root, &self.skip, self.trust)?
            .into_iter()
            .filter(|s| collection(&self.config.collections, s).is_some())
            .collect();
        self.run(sources, None)
    }

    /// Build after `changed` (files, absolute or from the site) changed,
    /// were added or were removed: no walk, and no other source looked at.
    pub fn update(&mut self, changed: &[PathBuf]) -> Result<Stats> {
        let mut sources: BTreeSet<String> = self.index.sources.keys().cloned().collect();
        let mut stat = BTreeSet::new();
        for c in changed {
            // a file a page includes (or a folder's metadata): that page
            let file = fs::canonicalize(self.root.join(c)).unwrap_or(self.root.join(c));
            // (a folder a page shows, a gallery's: a file in it)
            let into = |i: &str| Path::new(i) == file || file.parent() == Some(Path::new(i));
            let includes = |s: &&Source| s.includes.iter().any(|i| into(&i.0));
            let by = self.index.sources.iter().filter(|s| includes(&s.1));
            stat.extend(by.map(|s| s.0.clone()));
            let Some(rel) = self.source_of(c) else {
                continue;
            };
            match self.root.join(&rel).is_file() {
                true => sources.insert(rel.clone()),
                false => sources.remove(&rel),
            };
            stat.insert(rel);
        }
        self.run(sources.into_iter().collect(), Some(&stat))
    }

    /// The HTML page of the source `path` (absolute, or from the site's
    /// root) read from `text` (its unsaved text), as a build would make it
    /// in the profile `html`, with the site inputs in memory and the other
    /// pages' records of the last build (DESIGN, "The library and the
    /// editor"). Nothing is written into the site or its output; the
    /// images it puts beside its page are kept in the cache (`preview/`,
    /// by their hash), where [`Site::resource`] finds them. A notebook is
    /// read from its JSON (`.ipynb`) text.
    pub fn preview(&self, path: &Path, text: &str) -> Result<Vec<u8>> {
        let rel = self
            .source_of(path)
            .ok_or_else(|| Error(format!("{}: not a source of the site", path.display())))?;
        if rel.ends_with(".ipynb") && !text.trim_start().starts_with('{') {
            let why = "a notebook is previewed from its JSON (the .ipynb file's text), not from another form";
            return Err(Error(format!("{rel}: {why}")));
        }
        let own_dir = |_: &[_]| self.cache.join(PREVIEW);
        let (doc, mut record, _) = self.read(&rel, text.as_bytes(), own_dir)?;
        // its URL and language as the build places it
        let has = |p: &str| self.index.sources.contains_key(p) || self.root.join(p).is_file();
        let langs = &self.config.translations;
        let stem_html = |p: &str| self.stem_html(p);
        place_source(&mut record, &rel, self.collection(&rel), langs, stem_html, has);
        // the pages it links to that no build has placed, there now
        let new = (record.links.iter()).filter(|l| !self.index.sources.contains_key(*l));
        let there =
            |l: &&String| confined(&self.root, &self.root.join(l), self.trust).is_ok_and(|f| f.is_file());
        let placed = new
            .filter(there)
            .filter_map(|l| Some((l.clone(), self.page_url(Path::new(l))?)));
        self.page(&rel, &record, doc, HTML, None, &placed.collect())
    }

    /// What `url` of the site is without a build, for a preview's frame:
    /// `url` is a path from the output's root, as the previewed page's
    /// links resolve (no scheme, query or fragment; percent-decoded);
    /// `a/` and `a/index.html` are one. A page of the site is its source
    /// ([`Resource::Page`]); a built-in theme's asset and the MathJax config
    /// are bytes; a static file (`[files]`) and a file of a `[media]`
    /// directory are the site's file, found by the build's rules; an image
    /// a preview put beside its page is the cache's. What only a whole
    /// build makes (listings, tags, feeds, the sitemap, search, the post
    /// graph's data, a sidebar's or a menu's file, other profiles'
    /// outputs, aliases) is none.
    pub fn resource(&self, url: &str) -> Option<Resource> {
        let url = url.trim_start_matches('/');
        // a path below the output's root (as the write node's rule)
        let names = url.strip_suffix('/').unwrap_or(url);
        if !names.is_empty() && names.split('/').any(|n| matches!(n, "" | "." | "..")) {
            return None;
        }
        if let Some(source) = self.page_at(url) {
            return Some(Resource::Page(self.root.join(source)));
        }
        let held = |bytes: Cow<'static, [u8]>| Some(Resource::Bytes { bytes });
        // (any page may show a gallery, and the post graph's viewer when
        // the site has one)
        if let Some((_, text)) = self.assets(true).find(|a| a.0 == url) {
            return held(Cow::Borrowed(text.as_bytes()));
        }
        if let Some((_, text)) = VIEWER.iter().find(|v| v.0 == url && self.config.graph.is_some()) {
            return held(Cow::Borrowed(text.as_bytes()));
        }
        if url == MATHJAX {
            return held(Cow::Owned(self.mathjax_config().ok()??));
        }
        let under = |dir: &str| match dir.trim_matches('/') {
            "" => Some(url),
            d => url.strip_prefix(d)?.strip_prefix('/'),
        };
        // a static file, as the build copies it ([`Site::static_files`])
        for (dir, to) in &self.config.files {
            let Ok(from) = confined(&self.root, &self.root.join(dir), self.trust) else {
                continue;
            };
            match from.is_file() {
                true if url == to.trim_matches('/') => return Some(Resource::File(from)),
                true => {}
                false => {
                    let found = under(to)
                        .and_then(|r| files::walked_file(&self.root, &from, r, &self.skip, self.trust));
                    if let Some(f) = found {
                        return Some(Resource::File(f));
                    }
                }
            }
        }
        // a file of a `[media]` directory, as a page names it ([`media::find`])
        for (dir, to) in &self.config.media {
            let at = under(to).and_then(|r| media::normal(dir, r));
            let file = at.and_then(|p| confined(&self.root, &self.root.join(p), self.trust).ok());
            if let Some(f) = file.filter(|f| f.is_file()) {
                return Some(Resource::File(f));
            }
        }
        // an image a preview put beside its page, by its hash
        let name = url.rsplit('/').next().unwrap_or_default();
        let hash = name.split('.').next().unwrap_or_default();
        if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            let file = self.cache.join(PREVIEW).join(name);
            return file.is_file().then_some(Resource::File(file));
        }
        None
    }

    /// The URL of the source `source`'s HTML page, from the output's root
    /// (`a/b/`, `a/b.html`, `""` for the front page), at which a preview's
    /// frame shows it so that its relative links resolve; none if `source`
    /// is not a page of the site. As the last build placed it, else by its
    /// path (its unsaved `output-file` aside, which names a file in the
    /// same directory).
    pub fn page_url(&self, source: &Path) -> Option<String> {
        let rel = self.source_of(source)?;
        if let Some(s) = self.index.sources.get(&rel) {
            return Some(s.record.url.clone());
        }
        let has = |p: &str| self.index.sources.contains_key(p) || self.root.join(p).is_file();
        let mut record = Record::default();
        let (langs, stem_html) = (&self.config.translations, |p: &str| self.stem_html(p));
        place_source(&mut record, &rel, self.collection(&rel), langs, stem_html, has);
        Some(record.url)
    }

    /// The source whose page is at `url` (`a/index.html` is `a/`), one
    /// that is there (inside the site, untrusted): as the last build
    /// placed it, else the source that [`Site::page_url`] places there,
    /// among those its path could be (`a/b/`: `a/b.md`, `a/b/index.md`, in
    /// each collection's directory and extensions).
    fn page_at(&self, url: &str) -> Option<String> {
        let url = match url.strip_suffix("index.html") {
            Some(dir) if dir.is_empty() || dir.ends_with('/') => dir,
            _ => url,
        };
        let there =
            |p: &String| confined(&self.root, &self.root.join(p), self.trust).is_ok_and(|f| f.is_file());
        let built = self.index.sources.iter().find(|s| s.1.record.url == url);
        if let Some((p, _)) = built.filter(|s| there(s.0)) {
            return Some(p.clone());
        }
        let stem = match url {
            "" => "",
            u => u.strip_suffix('/').or_else(|| u.strip_suffix(".html"))?,
        };
        let mut candidates = Vec::new();
        for c in &self.config.collections {
            let out = c.out.trim_matches('/');
            let rest = match (out, stem.strip_prefix(out)) {
                ("", _) => stem,
                (_, Some(r)) if r.is_empty() || r.starts_with('/') => &r[r.len().min(1)..],
                _ => continue,
            };
            for e in &c.ext {
                let index = format!("{rest}/index{e}");
                let names = [format!("{rest}{e}"), index.trim_start_matches('/').to_string()];
                let dir = |n: &String| match c.dir.as_str() {
                    "" => n.clone(),
                    d => format!("{d}/{n}"),
                };
                candidates.extend(names.iter().filter(|n| !n.starts_with(e.as_str())).map(dir));
            }
        }
        candidates
            .into_iter()
            .find(|p| there(p) && self.page_url(Path::new(p)).is_some_and(|u| u == url))
    }

    /// Every HTML file the last build wrote (its record in the cache), and
    /// each that does not parse as XML, with its first fault; not the static files,
    /// which are the site's as they are, nor a file another step put in
    /// the output. With no build recorded (a new cache), an error: build
    /// first, or check every file ([`Site::check_all`]).
    pub fn check(&self) -> Result<Checked> {
        if self.index.outputs.is_empty() {
            let why = "no build recorded in the cache: build first, or check every file";
            return Err(Error(format!("{}: {why}", self.output.display())));
        }
        self.check_files(false)
    }

    /// Every HTML file in the output, whoever wrote it, but the site's
    /// static files, and each that does not parse as XML, with its first
    /// fault.
    pub fn check_all(&self) -> Result<Checked> {
        self.check_files(true)
    }

    fn check_files(&self, all: bool) -> Result<Checked> {
        let mut copied = BTreeSet::new();
        for (dir, to) in &self.config.files {
            copied.extend(self.static_files(dir, to)?.into_iter().map(|j| j.0));
        }
        for s in self.index.sources.values() {
            copied.extend(s.record.files.values().map(|f| f.0.clone()));
        }
        let files = match all {
            // (none built: no output)
            true if !self.output.is_dir() => vec![],
            true => walk(&self.output, &self.output, &[], self.trust)?,
            false => (self.index.outputs.keys())
                .filter(|f| self.below_output(f).is_ok() && self.output.join(f).is_file())
                .cloned()
                .collect(),
        };
        let mut checked = Checked::default();
        for f in files {
            if f.ends_with(".html") && !copied.contains(&f) {
                let path = self.output.join(&f);
                let text = fs::read_to_string(&path).map_err(io(&path))?;
                checked.files += 1;
                if let Err(e) = check::xhtml(&text) {
                    checked.faults.push((f, e));
                }
            }
        }
        Ok(checked)
    }

    /// `path`'s name in the site, if it names a source.
    fn source_of(&self, path: &Path) -> Option<String> {
        // (an absolute path as its folder resolves: the site's root is)
        let real = match path.is_absolute() && !path.starts_with(&self.root) {
            true => path.parent()?.canonicalize().ok()?.join(path.file_name()?),
            false => path.to_path_buf(),
        };
        let rel = match real.is_absolute() {
            true => real.strip_prefix(&self.root).ok()?,
            false => &real,
        };
        let abs = self.root.join(rel);
        let names: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
        let names = names?;
        let hidden = names.iter().any(|n| n.starts_with('.'));
        let skipped = self.skip.iter().any(|s| abs.starts_with(s));
        let rel = names.join("/");
        let ours = collection(&self.config.collections, &rel).is_some();
        (!hidden && !skipped && ours).then_some(rel)
    }

    /// Whether notebooks are read with pandoc's `best` (the default).
    fn ipynb_best(&self) -> bool {
        matches!(self.config.read.ipynb.output.as_deref(), None | Some("best"))
    }

    /// The reader of the source `path`: a notebook's, or Markdown.
    fn reader_of(&self, path: &str) -> Reader {
        let mut reader = self.reader.clone();
        if path.ends_with(".ipynb") {
            reader.format = self.config.read.ipynb.from.clone().unwrap_or(IPYNB.into());
            // `best` chosen for HTML after the read ([`notebook::best`])
            if self.ipynb_best() {
                reader.ipynb_output = Some("all".into());
            }
        }
        let dir = self.root.join(path).parent().map(Path::to_path_buf);
        if let Some(roots) = &self.includes {
            reader.include = Some((roots.clone(), dir.clone().unwrap_or(self.root.clone())));
        }
        reader.dir = dir;
        reader.input = Some(self.root.join(path));
        reader
    }

    /// The navigation bar and the sidebar, from the config and the pages'
    /// records as they are placed now; and the bars of the languages with
    /// their own (their keys in the first's: a site input).
    /// With the `para` theme, deeper than [`NAV_DEPTH`] is an error.
    fn resolve_nav(&self) -> Result<(nav::Nav, BTreeMap<String, nav::Nav>)> {
        let pages: nav::Pages = (self.index.sources.iter())
            .filter(|s| !s.1.record.draft)
            .map(|(p, s)| (p.as_str(), (s.record.url.as_str(), title(&s.record))))
            .collect();
        let (side, sides) = (&self.config.sidebar, &self.config.sidebars);
        let near = self.config.site.page_navigation;
        // a theme that fetches a file (`para`): the bar's menus that a
        // directory fills are files too, a language's named by its tag
        let fetch = |l: &str| {
            self.sidebar_template
                .is_some()
                .then(|| format!("assets/menu-{l}"))
        };
        let main = fetch("");
        let mut nav = nav::Nav::new(&self.config.nav, side, sides, near, main.as_deref(), &pages);
        let mut navs = BTreeMap::new();
        for (l, t) in self.config.translations.iter().filter(|t| !t.1.nav.is_empty()) {
            let prefix = fetch(&format!("{l}-"));
            let n = nav::Nav::new(&t.nav, side, sides, near, prefix.as_deref(), &pages);
            nav.key = key(&[&nav.key, &n.key]);
            navs.insert(l.clone(), n);
        }
        let depth = navs
            .values()
            .chain([&nav])
            .map(nav::Nav::depth)
            .max()
            .unwrap_or(0);
        if self.para() && depth > NAV_DEPTH {
            return Err(Error(format!(
                "the navigation is {depth} levels deep: the para theme shows {NAV_DEPTH} at most \
                 (sections in sections in the bar, a menu or a sidebar)"
            )));
        }
        Ok((nav, navs))
    }

    /// The site's language of `lang` (`translations`) that `lang` is, or
    /// is more specific than, if any: its tag.
    fn translation(&self, lang: &str) -> Option<&String> {
        let keys = self.config.translations.keys();
        keys.filter(|k| lang::matches(lang, k)).max_by_key(|k| k.len())
    }

    /// The language of a page's version: `version`, or the page's own
    /// (its file name's, its front matter's, else the site's).
    fn lang_of<'a>(&'a self, record: &'a Record, version: Option<&'a str>) -> &'a str {
        match version {
            Some(l) => l,
            None if !record.translation.is_empty() => &record.translation,
            None if !record.lang.is_empty() => &record.lang,
            None => &self.config.site.lang,
        }
    }

    /// Where each page goes, its language and its versions: from its path
    /// and collection, every build (the config may have changed; no read
    /// needed).
    fn place_all(&mut self) {
        let collections = &self.config.collections;
        let langs = &self.config.translations;
        let site_lang = &self.config.site.lang;
        let stems: Vec<&String> = self
            .profiles
            .iter()
            .filter(|p| p.1.file == STEM_HTML)
            .map(|p| p.0)
            .collect();
        let paths: BTreeSet<String> = self.index.sources.keys().cloned().collect();
        // a page's group: the source its versions are of (`x.md` of
        // `x.en.md`), with each one's language and URL, the page first
        let mut groups: BTreeMap<String, Vec<(bool, String, String)>> = BTreeMap::new();
        let mut members = Vec::new();
        for (p, s) in &mut self.index.sources {
            // (a source of an older config's, in the index a site opens)
            let Some(c) = collection(collections, p) else {
                continue;
            };
            let r = &mut s.record;
            let stem_html = |n: &str| stems.iter().any(|s| *s == n);
            let at = place_source(r, p, c, langs, stem_html, |x| paths.contains(x));
            if !r.draft {
                let (group, l) = match r.translation.is_empty() {
                    true => (p.clone(), if r.lang.is_empty() { site_lang } else { &r.lang }),
                    false => (at, &r.translation),
                };
                let v = (!r.translation.is_empty(), l.clone(), r.url.clone());
                groups.entry(group.clone()).or_default().push(v);
                members.push((p.clone(), group));
            }
        }
        // the versions made by conversion, where none is written
        for (l, t) in langs.iter().filter(|l| self.converters.contains_key(l.0)) {
            let from = t.from.as_ref().unwrap_or(site_lang);
            for (p, s) in &mut self.index.sources {
                let r = &mut s.record;
                let own = if r.lang.is_empty() { site_lang } else { &r.lang };
                let Some(group) = groups.get_mut(p).filter(|_| r.translation.is_empty()) else {
                    continue;
                };
                if lang::matches(own, from) && !group.iter().any(|v| v.1.eq_ignore_ascii_case(l)) {
                    let url = lang::versioned(&out_file(&r.url, "index.html"), l);
                    group.push((true, l.clone(), url));
                    r.converted.push(l.clone());
                }
            }
        }
        groups.values_mut().for_each(|g| g.sort());
        self.versions = (members.into_iter())
            .filter(|m| groups[&m.1].len() > 1)
            .map(|(p, g)| (p, groups[&g].iter().map(|v| (v.1.clone(), v.2.clone())).collect()))
            .collect();
    }

    /// The built-in theme's assets the site's pages load: the theme's own,
    /// reveal.js in a site with a deck (`para`), and the lightbox in a site
    /// with a gallery (`galleries`).
    fn assets(&self, galleries: bool) -> impl Iterator<Item = &(&'static str, &'static str)> {
        let decks = self.profiles.values().any(|p| p.writer == "revealjs");
        let reveal = (decks && self.para()).then_some(&REVEALJS[..]);
        // the lightbox, in a site with a gallery and a built-in theme
        let lightbox = (galleries && self.builtin.is_some()).then_some(&PHOTOSWIPE[..]);
        let own = self.builtin.map_or(&[][..], |t| t.assets).iter();
        own.chain(reveal.into_iter().flatten())
            .chain(lightbox.into_iter().flatten())
    }

    /// The site's MathJax config as the script `MATHJAX` (none: no
    /// `[mathjax]`).
    fn mathjax_config(&self) -> Result<Option<Vec<u8>>> {
        if self.config.mathjax.is_empty() {
            return Ok(None);
        }
        let json = serde_json::to_string_pretty(&self.config.mathjax).map_err(|e| Error(e.to_string()))?;
        Ok(Some(format!("window.MathJax = {json};\n").into_bytes()))
    }

    /// Whether the theme is `para`.
    fn para(&self) -> bool {
        self.builtin.is_some_and(|t| t.name == PARA.name)
    }

    /// Whether the profile `name` makes a page the file `{stem}.html`.
    fn stem_html(&self, name: &str) -> bool {
        self.profiles.get(name).is_some_and(|p| p.file == STEM_HTML)
    }

    /// The post graph's page if it is a source of the site's (`graph.md`:
    /// its extension one a collection reads), rather than para.site's own.
    fn graph_source(&self) -> Option<&str> {
        let page = &self.config.graph.as_ref()?.page;
        let mut ext = self.config.collections.iter().flat_map(|c| &c.ext);
        ext.any(|e| page.ends_with(e.as_str())).then_some(page)
    }

    /// The post graph's page's URL (none: empty): its source's page, or
    /// para.site's own.
    fn graph_url(&self) -> String {
        let Some(g) = &self.config.graph else {
            return String::new();
        };
        match self.graph_source() {
            Some(p) => (self.index.sources.get(p))
                .filter(|s| !s.record.draft)
                .map_or(String::new(), |s| s.record.url.clone()),
            None => g.page.clone(),
        }
    }

    /// The collection of a source (there is one: sources are found in one).
    fn collection(&self, path: &str) -> &Collection {
        collection(&self.config.collections, path).expect("a source is in a collection")
    }

    /// Run the graph on `sources`, looking only at those in `stat` if given
    /// (else at all).
    fn run(&mut self, sources: Vec<String>, stat: Option<&BTreeSet<String>>) -> Result<Stats> {
        let mut stats = Stats::default();
        let mut errors = Vec::new();
        // (opening a site makes no output: a build does)
        fs::create_dir_all(&self.output).map_err(io(&self.output))?;
        let old = std::mem::take(&mut self.index.sources);
        let outputs = std::mem::take(&mut self.index.outputs);

        // source and read nodes
        let read: Vec<_> = sources
            .into_par_iter()
            .map(|p| {
                let look = stat.is_none_or(|s| s.contains(&p));
                let old = old.get(&p).filter(|_| self.index.settings == self.settings);
                let r = self.source(&p, old, look);
                (p, r)
            })
            .collect();
        let mut docs = HashMap::new();
        for (p, r) in read {
            match r {
                Ok((source, doc)) => {
                    if let Some(doc) = doc {
                        stats.read += 1;
                        docs.insert(p.clone(), doc);
                    }
                    self.index.sources.insert(p, source);
                }
                Err(e) => errors.push(format!("{p}: {e}")),
            }
        }
        for (p, s) in &old {
            if self.index.sources.get(p).is_none_or(|n| n.read != s.read) {
                let _ = fs::remove_file(self.doc_path(&s.read));
                let _ = fs::remove_dir_all(self.own_dir(&s.read));
            }
        }

        self.place_all();
        (self.nav, self.navs) = self.resolve_nav()?;
        self.warnings = self.left_out.clone();
        let records = || {
            self.index
                .sources
                .values()
                .map(|s| &s.record)
                .filter(|r| !r.draft)
        };
        self.years = years(records().map(|r| r.date.as_str()));
        let drafts = self.index.sources.len() - records().count();
        if drafts > 0 {
            self.warnings.push(format!("{drafts} drafts: not built"));
        }
        let pdfs = records()
            .filter(|r| r.own.iter().any(|o| o.ends_with(".pdf")))
            .count();
        if let Err(why) = programs(Program::Tool, self.trust)
            && pdfs > 0
        {
            self.warnings.push(format!(
                "{pdfs} pages show their PDF images as PDF (pdf2svg: {why})"
            ));
        }
        let mut unknown: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for s in self.index.sources.values() {
            let profiles = s
                .record
                .profiles
                .iter()
                .filter(|f| !self.config.profiles.contains_key(*f));
            let filters = s
                .record
                .filters
                .iter()
                .filter(|f| !self.config.filters.contains_key(*f));
            for f in profiles
                .map(|f| ("ask for", f))
                .chain(filters.map(|f| ("name the filter", f)))
            {
                *unknown.entry((f.0, f.1)).or_default() += 1;
            }
        }
        for ((what, f), n) in unknown {
            let why = if what == "ask for" {
                "no such profile"
            } else {
                "not in [filters]: not run"
            };
            self.warnings.push(format!("{n} pages {what} `{f}`: {why}"));
        }
        // listings naming a template the site does not give
        let mut lists: BTreeMap<String, usize> = BTreeMap::new();
        for s in self.index.sources.values() {
            let named = s.record.listings.iter().map(|l| &l.template);
            for t in named.filter(|t| !t.is_empty() && !self.listing_templates.contains_key(*t)) {
                *lists.entry(t.clone()).or_default() += 1;
            }
        }
        for (t, n) in lists {
            let why = "which this build has not: shown as lists";
            self.warnings
                .push(format!("{n} listings name the template `{t}`, {why}"));
        }

        // render, copy and write nodes: each page and the files it names,
        // the derived ones, the static files
        let sources = &self.index.sources;
        let records = sources.values().map(|s| &s.record).filter(|r| !r.draft);
        let mut warnings = Vec::new();
        let mut derived = derive(records, &self.config.site, &self.years, &mut warnings);
        self.warnings.extend(warnings);
        let feed = &self.config.site.feed_file;
        self.fed = self.config.site.feed && derived.iter().any(|d| &d.0 == feed);
        let sources = &self.index.sources;
        if let Some(g) = &self.config.graph {
            let primary = |s: &(&String, &Source)| {
                let r = &s.1.record;
                !r.draft && !r.unlisted && r.translation.is_empty()
            };
            // the entries of the pages' own bibliographies: one citeproc
            // call for each a page names, each build
            let mut own = BTreeMap::new();
            for (path, s) in sources.iter().filter(primary) {
                let field = s.record.meta.get("bibliography");
                let Ok(files) = self.bibliographies(path, field) else {
                    continue;
                };
                if !files.is_empty() && !own.contains_key(&files) {
                    match self.references(files.clone()) {
                        Ok(r) => drop(own.insert(files, r)),
                        Err(e) => errors.push(format!("{path}: bibliography: {e}")),
                    }
                }
            }
            // with no bibliography of the site's, the works its pages'
            // bibliographies list (citeproc's entries, resolved before)
            let listed_works: BTreeMap<String, Vec<String>> = match self.references.is_empty() {
                true => (sources.iter().filter(primary))
                    .flat_map(|s| &s.1.record.entries)
                    .map(|k| (k.clone(), vec![]))
                    .collect(),
                false => BTreeMap::new(),
            };
            let site_works = match self.references.is_empty() {
                true => &listed_works,
                false => &self.references,
            };
            let mut pages = Vec::new();
            // (its own page, a source of the site's, is not a node)
            let node = |s: &(&String, &Source)| Some(s.0.as_str()) != self.graph_source();
            for (path, s) in sources.iter().filter(primary).filter(node) {
                let outputs = self.outputs(&s.record);
                let outs: Vec<_> = outputs.iter().map(|o| s.record.output(o.0, &o.1.file)).collect();
                let field = s.record.meta.get("bibliography");
                let files = self.bibliographies(path, field).unwrap_or_default();
                let references = own.get(&files).unwrap_or(site_works);
                // what its listings link to: the pages they show (by their
                // sources) and their YAML items' `path`s
                let pages_listed = self.listed_sources(path, &s.record).into_iter().flatten();
                let mut listed: Vec<String> = pages_listed.map(|i| i.0.to_string()).collect();
                let items = s.record.listings.iter().flat_map(|l| &l.items);
                listed.extend(items.filter_map(|i| match i {
                    MetaValue::MetaMap(m) => m.get("path").map(panir::stringify),
                    _ => None,
                }));
                if !outs.is_empty() {
                    let record = &s.record;
                    pages.push(graph::Page {
                        path,
                        record,
                        outs,
                        references,
                        listed,
                    });
                }
            }
            let json = graph::graph(&pages, g, &self.config.site.url);
            derived.push(("graph.json".into(), Derived::Bytes(json)));
            for (name, text) in VIEWER {
                derived.push((name.into(), Derived::Bytes(text.into())));
            }
            match self.graph_source() {
                Some(p) if !sources.get(p).is_some_and(|s| !s.record.draft) => {
                    let why = "no such page: the graph has none";
                    self.warnings.push(format!("[graph] page `{p}`: {why}"));
                }
                Some(_) => {}
                None if g.page.is_empty() => {}
                None => derived.push(raw_page(&g.page, "Graph", viewer(&relative(&g.page, "")), None)),
            }
        }
        // no front page: the root sends the reader to the sidebar's first
        // page (Quarto's)
        let front = |u: &str| u.is_empty() || u == "index.html";
        let pages = sources.values().map(|s| &s.record).filter(|r| !r.draft);
        if !derived.iter().any(|d| front(&d.0))
            && !pages.clone().any(|r| front(&r.url))
            && let Some(first) = self.nav.first()
        {
            let html = derive::redirect(first, &self.config.site.lang);
            derived.push(("index.html".into(), Derived::Bytes(html)));
        }
        #[cfg(feature = "search")]
        if let Some(s) = &self.config.search {
            let root = relative(&s.page, "");
            let css = format!("{root}pagefind/pagefind-ui.css");
            derived.push(raw_page(&s.page, "Search", search::page(&root), Some(css)));
        }
        // where every page's local graph links to the whole graph
        let graph_url = self.graph_url();
        let fed = [u8::from(self.fed)];
        let mut jobs: Vec<(String, String, Job)> = Vec::new();
        for (p, s) in sources.iter().filter(|s| !s.1.record.draft) {
            for (out, src) in s.record.files.values().filter(|f| !f.1.is_empty()) {
                jobs.extend(copy(self.root.join(src), out.clone()));
            }
            for name in &s.record.own {
                let out = format!("{}{name}", page_dir(&s.record.url));
                jobs.extend(copy(self.own_dir(&s.read).join(name), out));
            }
            // a render a profile: its output links to the others
            let outputs = self.outputs(&s.record);
            let years = self.years_of(&s.record);
            // the bar, and its sidebar and neighbours (not the sidebar's
            // entries: it is a file of its own)
            let near = self.nav.key_of(&self.links_from(&s.record.url));
            let mut k = vec![
                self.inputs.as_bytes(),
                graph_url.as_bytes(),
                self.nav.key.as_bytes(),
                near.as_bytes(),
                s.read.as_bytes(),
                s.record.url.as_bytes(),
                years.as_bytes(),
                &fed,
            ];
            k.extend(outputs.iter().map(|o| o.0.as_bytes()));
            for (l, url) in self.versions.get(p).into_iter().flatten() {
                k.extend([l.as_bytes(), url.as_bytes()]);
            }
            for l in &s.record.links {
                k.push(l.as_bytes());
                k.push(sources.get(l).map_or(&b""[..], |t| t.record.url.as_bytes()));
            }
            // the pages its listings show, by what they show of each
            let listed = self.listed(p, &s.record);
            let listed: Vec<String> = listed.iter().flatten().map(|r| listing::shown(r)).collect();
            k.extend(listed.iter().map(String::as_bytes));
            for (name, profile) in &outputs {
                let out = s.record.output(name, &profile.file);
                let k = key(&[key(&k).as_bytes(), name.as_bytes()]);
                // and its versions made by conversion, beside it
                for l in &s.record.converted {
                    let k = key(&[k.as_bytes(), l.as_bytes()]);
                    jobs.push((lang::versioned(&out, l), k, Job::Page(p, name, Some(l))));
                }
                jobs.push((out, k, Job::Page(p, name, None)));
            }
        }
        for (url, d) in derived {
            let k = match &d {
                Derived::Page(doc) => {
                    let doc = panir::to_string(doc);
                    key(&[
                        self.inputs.as_bytes(),
                        graph_url.as_bytes(),
                        self.nav.key.as_bytes(),
                        self.nav.key_of(&url).as_bytes(),
                        url.as_bytes(),
                        doc.as_bytes(),
                        self.years.as_bytes(),
                        &fed,
                    ])
                }
                Derived::Bytes(b) => key(&[url.as_bytes(), b]),
            };
            jobs.push((out_file(&url, "index.html"), k, Job::Derived(url, d)));
        }
        // each sidebar and each menu of a bar that a directory fills, a
        // file its pages fetch: keyed by its entries, so a page added to
        // one writes it and not every page showing it
        if let Some(template) = &self.sidebar_template {
            let menus = self.navs.values().flat_map(|n| n.menus());
            for (out, title, items) in self
                .nav
                .sidebars()
                .into_iter()
                .chain(self.nav.menus())
                .chain(menus)
            {
                let k = key(&[
                    self.inputs.as_bytes(),
                    out.as_bytes(),
                    title.as_bytes(),
                    format!("{items:?}").as_bytes(),
                ]);
                jobs.push((out, k, Job::Sidebar(template, title, items)));
            }
        }
        if let Some(js) = self.mathjax_config()? {
            jobs.push((
                MATHJAX.into(),
                key(&[MATHJAX.as_bytes(), &js]),
                Job::Derived(MATHJAX.into(), Derived::Bytes(js)),
            ));
        }
        if self.config.site.nojekyll {
            let out = ".nojekyll";
            let k = key(&[out]);
            jobs.push((out.into(), k, Job::Derived(out.into(), Derived::Bytes(vec![]))));
        }
        let galleries = sources.values().any(|s| s.record.gallery && !s.record.draft);
        for (out, text) in self.assets(galleries) {
            let k = key(&[out, text]);
            let job = Job::Derived(out.to_string(), Derived::Bytes(text.as_bytes().into()));
            jobs.push((out.to_string(), k, job));
        }
        for (dir, to) in &self.config.files {
            match self.static_files(dir, to) {
                Ok(files) => jobs.extend(files),
                Err(e) => errors.push(format!("{dir}: {e}")),
            }
        }
        // the site's own robots.txt, if it has one, in place of ours (the
        // Python build's rule: kcic.github.io's `Disallow` lines)
        if jobs.iter().any(|j| j.0 == ROBOTS && matches!(j.2, Job::Copy(_))) {
            jobs.retain(|j| !(j.0 == ROBOTS && matches!(j.2, Job::Derived(..))));
        }
        // a file named by two pages, or also in a directory copied whole,
        // is copied once
        jobs.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        jobs.dedup_by(|a, b| (&a.0, &a.1) == (&b.0, &b.1));
        for w in jobs.windows(2) {
            if w[0].0 == w[1].0 {
                errors.push(format!(
                    "{}: written twice (two pages, or a page and a file)",
                    w[0].0
                ));
            }
        }
        jobs.dedup_by(|a, b| a.0 == b.0);

        let done: Vec<_> = jobs
            .par_iter()
            .map(|(out, k, job)| {
                // unchanged, and the file there the one it left (an
                // editor's update trusts the output, as it walks nothing)
                if let Some((old, at)) = outputs.get(out)
                    && old == k
                    && (stat.is_some() || stamp(&self.output.join(out)) == Some(*at))
                {
                    return (out, k, Ok((None, *at)));
                }
                let bytes = match job {
                    Job::Page(p, name, l) => self.source_page(p, name, *l, docs.get(*p)),
                    Job::Derived(url, Derived::Page(doc)) => {
                        let lang = &self.config.site.lang;
                        let html = &self.profiles[HTML];
                        self.render(doc.clone(), url, url, &self.years, html, None, lang, None)
                    }
                    Job::Derived(_, Derived::Bytes(b)) => Ok(b.clone()),
                    Job::Sidebar(template, title, items) => self.sidebar(template, title, items),
                    Job::Copy(src) => {
                        let copied = self
                            .below_output(out)
                            .and_then(|()| copy_file(src, &self.output.join(out)));
                        return (out, k, copied.map(|()| (Some((false, true)), self.stamp(out))));
                    }
                };
                let wrote = bytes.and_then(|b| self.write(out, &b));
                (out, k, wrote.map(|w| (Some((true, w)), self.stamp(out))))
            })
            .collect();
        let mut written = BTreeMap::new();
        for (out, k, r) in done {
            match r {
                Ok((ran, at)) => {
                    if let Some((rendered, wrote)) = ran {
                        stats.render += usize::from(rendered);
                        stats.write += usize::from(wrote);
                    }
                    written.insert(out.clone(), (k.clone(), at));
                }
                Err(e) => errors.push(format!("{out}: {e}")),
            }
        }
        let gone = |o: &(&String, _)| jobs.binary_search_by(|j| j.0.as_str().cmp(o.0)).is_err();
        for (out, (_, at)) in outputs.iter().filter(gone) {
            self.remove_own(out, *at);
        }
        self.index.outputs = written;
        self.index.settings = self.settings.clone();
        #[cfg(feature = "search")]
        if self.config.search.is_some() {
            match self.search(&docs) {
                Ok(n) => stats.search = n,
                Err(e) => errors.push(e.to_string()),
            }
        }

        let index = serde_json::to_vec(&self.index).map_err(|e| Error(e.to_string()))?;
        write_file(&self.cache.join("index.json"), &index)?;
        match errors.is_empty() {
            true => Ok(stats),
            false => Err(Error(errors.join("\n"))),
        }
    }

    /// The source node of `path` (and its read node if its bytes changed):
    /// its entry, and its document if it was read.
    fn source(&self, path: &str, old: Option<&Source>, look: bool) -> Result<(Source, Option<Document>)> {
        if let Some(o) = old
            && !look
        {
            return Ok((o.clone(), None));
        }
        let real = confined(&self.root, &self.root.join(path), self.trust)?;
        let meta = fs::metadata(&real).map_err(io(&real))?;
        let size = meta.len();
        let mtime = mtime(&meta);
        if let Some(o) = old
            && (o.size, o.mtime) == (size, mtime)
            && o.includes.iter().all(|i| stat(&i.0) == *i)
        {
            return Ok((o.clone(), None));
        }
        let bytes = fs::read(&real).map_err(io(&real))?;
        // its key: the settings, the reader, its path and bytes, and the
        // bytes of the files it includes (read as every read)
        let read_key = |format: &str, includes: &[(String, u64, u128)]| {
            let mut k = vec![self.settings.as_bytes(), format.as_bytes(), path.as_bytes()];
            let hash = blake3::hash(&bytes);
            k.push(hash.as_bytes());
            // (a folder, a gallery's: its listing)
            let files = includes.iter().map(|i| {
                let real = confined(&self.root, Path::new(&i.0), self.trust);
                let bytes = |r: PathBuf| match r.is_dir() {
                    true => gallery::listing(&r).map_err(io(&r)),
                    false => fs::read(&r).map_err(io(&r)),
                };
                real.and_then(bytes).unwrap_or_default()
            });
            let files: Vec<Vec<u8>> = files.collect();
            k.extend(files.iter().map(|f| &f[..]));
            key(&k)
        };
        let includes = old.map_or(&[][..], |o| &o.includes[..]);
        let format = self.reader_of(path).format;
        let read = read_key(&format, includes);
        if let Some(o) = old
            && o.read == read
        {
            let record = o.record.clone();
            let includes = includes.iter().map(|i| stat(&i.0)).collect();
            return Ok((
                Source {
                    size,
                    mtime,
                    read,
                    record,
                    includes,
                },
                None,
            ));
        }
        let mut read = String::new();
        // the files it puts beside its page: kept with its document
        let own_dir = |includes: &[(String, u64, u128)]| {
            read = read_key(&format, includes);
            let dir = self.own_dir(&read);
            let _ = fs::remove_dir_all(&dir);
            dir
        };
        let (doc, record, includes) = self.read(path, &bytes, own_dir)?;
        write_file(&self.doc_path(&read), panir::to_string(&doc).as_bytes())?;
        Ok((
            Source {
                size,
                mtime,
                read,
                record,
                includes,
            },
            Some(doc),
        ))
    }

    /// The read of the source `path` from its `bytes`: its document, its
    /// record (placed), and the files it depends on (included files, its
    /// folders' metadata, its galleries' folders), each stat'd. The files
    /// it puts beside its page are kept in the directory `own_dir` gives,
    /// from those files, as content-hashed names.
    #[allow(clippy::type_complexity)]
    fn read(
        &self,
        path: &str,
        bytes: &[u8],
        own_dir: impl FnOnce(&[(String, u64, u128)]) -> PathBuf,
    ) -> Result<(Document, Record, Vec<(String, u64, u128)>)> {
        let mut reader = self.reader_of(path);
        let ipynb = path.ends_with(".ipynb");
        let text = if ipynb {
            bytes.into()
        } else {
            quarto::controls(quarto::fences(bytes))
        };
        let mut doc = self.engine.read(&text, &reader, self.trust)?;
        // a page naming its own Markdown reader (`from`, Quarto's): read
        // with it
        let from = doc.meta.get("from").map(panir::stringify);
        if let Some(from) = from.filter(|f| !ipynb && f.starts_with("markdown") && *f != reader.format) {
            reader.format = from;
            doc = self.engine.read(&text, &reader, self.trust)?;
        }
        let included: Vec<PathBuf> = match (&reader.include, &self.includes) {
            (Some((_, dir)), Some(roots)) => (quarto::included(&mut doc, dir, &roots[0]).iter())
                .filter_map(|p| fs::canonicalize(p).ok())
                .filter(|p| roots.iter().any(|r| p.starts_with(r)))
                .collect(),
            _ => vec![],
        };
        let mut includes: Vec<_> = included.iter().map(|p| stat(&p.to_string_lossy())).collect();
        // its folders' metadata, there or not (one made later is a change)
        let folders = self.folders(path);
        includes.extend(folders.iter().map(|f| stat(&f.to_string_lossy())));
        // its own bibliography (citeproc's, at the render), as an
        // included file
        for b in self.bibliographies(path, doc.meta.get("bibliography"))? {
            includes.push(stat(&b.to_string_lossy()));
        }
        // and its own style, its profiles' too (`format: {NAME: {csl}}`)
        let profiles = match doc.meta.get("format") {
            Some(MetaValue::MetaMap(m)) => m.values().collect(),
            _ => vec![],
        };
        let styles = profiles.into_iter().filter_map(|v| match v {
            MetaValue::MetaMap(m) => m.get("csl"),
            _ => None,
        });
        for c in styles.chain(doc.meta.get("csl")) {
            includes.extend(
                self.bibliographies(path, Some(c))?
                    .iter()
                    .map(|c| stat(&c.to_string_lossy())),
            );
        }
        // the items of the YAML files its listings name, read with it (as
        // every read), the files as included files
        let mut listings = listing::listings(doc.meta.get("listing"));
        for l in &mut listings {
            let files: Vec<String> = l.yaml().map(String::from).collect();
            for f in files {
                let at = match f.strip_prefix('/') {
                    Some(f) => self.root.join(f),
                    None => self.root.join(path).with_file_name(&f),
                };
                let real = confined(&self.root, &at, self.trust)?;
                let text = fs::read_to_string(&real).map_err(io(&real))?;
                includes.push(stat(&real.to_string_lossy()));
                l.items.extend(self.yaml_items(&text)?);
            }
        }
        // its galleries, filled from their folders, the folders its inputs
        let galleries = gallery::galleries(&mut doc, path, &self.root, self.trust)?;
        includes.extend(galleries.iter().map(|f| stat(&f.to_string_lossy())));
        let dir = own_dir(&includes);
        let mut own = BTreeSet::new();
        // (each written whole under a name of its own first, and not again:
        // a preview's directory is shared by previews at once)
        let mut keep = |bytes: Vec<u8>, ext: &str| -> Result<String> {
            fs::create_dir_all(&dir).map_err(io(&dir))?;
            let dot = if ext.is_empty() { "" } else { "." };
            let name = format!("{}{dot}{ext}", sha1_smol::Sha1::from(&bytes).digest());
            files::write_once(&dir.join(&name), &bytes)?;
            own.insert(name.clone());
            // a PDF is shown as SVG, where a program may make it
            let tool = programs(Program::Tool, self.trust).is_ok();
            let Some(stem) = name.strip_suffix(".pdf").filter(|_| tool) else {
                return Ok(name);
            };
            let svg = dir.join(format!("{stem}.svg"));
            if !svg.is_file() {
                let tmp = files::beside(&svg);
                engine::pdf2svg(&dir.join(&name), &tmp, &self.cache.join("empty"), &self.programs)?;
                fs::rename(&tmp, &svg).map_err(io(&svg))?;
            }
            own.insert(format!("{stem}.svg"));
            Ok(format!("{stem}.svg"))
        };
        if path.ends_with(".ipynb") {
            if self.ipynb_best() {
                notebook::best(&mut doc);
            }
            let read = |text: &str, from: &str| {
                self.engine
                    .read(text.as_bytes(), &Reader::plain(from), self.trust)
            };
            notebook::pannb(&mut doc, &self.config.read.ipynb, read)?;
        }
        // the images of its notebook's outputs, and of the notebooks it
        // includes, beside its page, under the names pandoc's reader gave
        let mut notebooks = Vec::new();
        for p in included
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "ipynb"))
        {
            notebooks.push(fs::read(p).map_err(io(p))?);
        }
        if ipynb || !notebooks.is_empty() {
            let shown: BTreeSet<String> = media::named(&doc).into_iter().map(|n| n.0).collect();
            let mut names = BTreeMap::new();
            let own = ipynb.then_some(bytes);
            for source in own.into_iter().chain(notebooks.iter().map(Vec::as_slice)) {
                for (name, bytes) in notebook::images(source) {
                    if shown.contains(&name)
                        && !names.contains_key(&name)
                        && let Some((_, ext)) = name.rsplit_once('.')
                    {
                        let ext = ext.to_string();
                        names.insert(name, keep(bytes, &ext)?);
                    }
                }
            }
            media::rename(&mut doc, &names);
        }
        if ipynb {
            notebook::ansi(&mut doc);
        }
        // under its own metadata, its folders' (the deepest first), read
        // as every read is
        for f in folders.iter().rev() {
            let Ok(text) = confined(&self.root, f, self.trust).and_then(|r| fs::read(&r).map_err(io(&r)))
            else {
                continue;
            };
            let text = [&b"---\n"[..], &text, b"\n---\n"].concat();
            let folder = self.engine.read(&text, &Reader::plain(FROM), self.trust)?;
            for (k, v) in folder.meta {
                doc.meta.entry(k).or_insert(v);
            }
        }
        // pandoc's option, from its metadata, after the include step (as
        // Quarto's textual include)
        let by = doc.meta.get("shift-heading-level-by").map(panir::stringify);
        if let Some(by) = by.and_then(|b| b.parse().ok()) {
            quarto::shift(&mut doc, by);
        }
        let dirs: Vec<media::Dir> = (self
            .config
            .media
            .iter()
            .map(|d| (d.0.as_str(), d.1.as_str(), true)))
        .chain(
            self.config
                .files
                .iter()
                .map(|d| (d.0.as_str(), d.1.as_str(), false)),
        )
        .collect();
        // (where the page is: its URL is set again each build, from the
        // records; a file named from there is found from where it is now)
        let mut record = record(path, &doc);
        record.listings = listings;
        let stems = |p: &str| self.stem_html(p);
        place(&mut record, path, self.collection(path), stems);
        let page = page_dir(&record.url).to_string();
        let files = media::find(&mut doc, path, &page, &self.root, self.trust, &dirs, &mut keep)?;
        record.files = files;
        record.own = own.into_iter().collect();
        record.gallery = !galleries.is_empty();
        Ok((doc, record, includes))
    }

    /// The items of a listing's YAML file (Quarto's: a list of maps, or a
    /// map), read by pandoc as front matter is.
    fn yaml_items(&self, text: &str) -> Result<Vec<MetaValue>> {
        let lines: Vec<String> = text.lines().map(|l| format!("  {l}")).collect();
        let text = format!("---\nitems:\n{}\n---\n", lines.join("\n"));
        let doc = (self.engine).read(text.as_bytes(), &Reader::plain(FROM), self.trust)?;
        Ok(match doc.meta.get("items") {
            Some(MetaValue::MetaList(l)) => l
                .iter()
                .filter(|i| matches!(i, MetaValue::MetaMap(_)))
                .cloned()
                .collect(),
            Some(m @ MetaValue::MetaMap(_)) => vec![m.clone()],
            _ => vec![],
        })
    }

    /// A listing shown by its template (HTML), given its `items`: its
    /// pages' front matter (as text, `path` their URL from `from`, the
    /// title and description a list shows when they have none) and its
    /// YAML files' items, in its order. Raw HTML in its div.
    fn template_listing(&self, l: &Listing, template: &Path, from: &str, pages: &[&Record]) -> Result<Block> {
        let page = |r: &&Record| {
            let mut m = r.meta.clone();
            m.insert("path".into(), meta(&relative(from, &r.url)));
            for f in ["title", "description"] {
                if !m.contains_key(f) {
                    m.insert(f.into(), meta(&listing::value(r, f)));
                }
            }
            MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        let mut items: Vec<MetaValue> = pages.iter().map(page).chain(l.items.iter().cloned()).collect();
        l.sort_items(&mut items);
        let mut doc = Document::default();
        doc.meta.insert("items".into(), MetaValue::MetaList(items));
        let writer = Writer {
            format: "html5".into(),
            template: Some(template.into()),
            variables: BTreeMap::from([("pagetitle".into(), "listing".into())]),
            page_filters: vec![],
            filters: vec![],
            toc: None,
            bibliography: vec![],
            csl: None,
            email_obfuscation: Default::default(),
            number_sections: false,
            top_level_division: None,
            slide_level: None,
            dir: None,
            post: None,
        };
        let html = self.engine.write(&doc, &writer, self.trust)?;
        let html = String::from_utf8(html).map_err(|e| Error(e.to_string()))?;
        Ok(Block::Div(Box::new(panir::Div {
            attr: panir::Attr {
                identifier: l.id.as_str().into(),
                classes: vec!["listing".into()],
                ..Default::default()
            },
            content: vec![Block::RawBlock(Box::new(panir::RawBlock {
                format: "html".into(),
                text: html.into(),
            }))],
        })))
    }

    /// A sidebar's file (`assets/sidebar.html`), or a fetched menu's
    /// (`assets/menu-N.html`), called `title`: its entries by the theme's
    /// `sidebar.html`, a small page of its own that the pages showing it
    /// fetch, and link to for a reader without script.
    fn sidebar(&self, template: &Path, title: &str, items: &MetaValue) -> Result<Vec<u8>> {
        let site = &self.config.site;
        let mut doc = Document::default();
        doc.meta.insert("sidebar".into(), items.clone());
        doc.meta.insert("pagetitle".into(), meta(title));
        doc.meta.insert("site-title".into(), meta(&site.title));
        doc.meta.insert("lang".into(), meta(&site.lang));
        let writer = Writer {
            format: "html5".into(),
            template: Some(template.into()),
            variables: BTreeMap::new(),
            page_filters: vec![],
            filters: vec![],
            toc: None,
            bibliography: vec![],
            csl: None,
            email_obfuscation: Default::default(),
            number_sections: false,
            top_level_division: None,
            slide_level: None,
            dir: None,
            post: None,
        };
        self.engine.write(&doc, &writer, self.trust)
    }

    /// The source `path`'s own `bibliography` (Quarto's: a file or a list,
    /// from its directory), read inside the site when untrusted.
    fn bibliographies(&self, path: &str, field: Option<&MetaValue>) -> Result<Vec<PathBuf>> {
        let names = match field {
            Some(MetaValue::MetaList(l)) => l.iter().map(panir::stringify).collect(),
            Some(v) => vec![panir::stringify(v)],
            None => vec![],
        };
        let source = self.root.join(path);
        let dir = source.parent().unwrap_or(&self.root);
        names
            .iter()
            .map(|n| confined(&self.root, &dir.join(n), self.trust))
            .collect()
    }

    /// The metadata files of the folders holding the source `path`, from
    /// the site's root to its own.
    fn folders(&self, path: &str) -> Vec<PathBuf> {
        let dirs: Vec<&str> = path.split('/').collect();
        (0..dirs.len())
            .map(|i| self.root.join(dirs[..i].join("/")).join(FOLDER))
            .collect()
    }

    fn doc_path(&self, read: &str) -> PathBuf {
        self.cache.join("docs").join(format!("{read}.json"))
    }

    /// Where a read keeps the files it puts beside its page (`own`).
    fn own_dir(&self, read: &str) -> PathBuf {
        self.cache.join("docs").join(read)
    }

    /// The profiles a page is made in: those it names that this build
    /// makes; at a file's URL (`404.html`, `a/b.html`), its `index.html`
    /// or `{stem}.html` only, and at a directory's not the latter.
    fn outputs(&self, record: &Record) -> Vec<(&str, &Profile)> {
        let made = |n: &String| self.profiles.get_key_value(n).map(|(n, p)| (n.as_str(), p));
        let mut outputs: Vec<_> = record.profiles.iter().filter_map(made).collect();
        let beside = |p: &Profile| p.file.starts_with(STEM);
        outputs.retain(|o| is_dir(&record.base) != beside(o.1) || o.1.file == "index.html");
        outputs.dedup_by_key(|o| o.0);
        outputs
    }

    /// A source's output in the profile `name`, from its document if just
    /// read, else the cache's.
    fn source_page(
        &self,
        path: &str,
        name: &str,
        version: Option<&str>,
        doc: Option<&Document>,
    ) -> Result<Vec<u8>> {
        let record = &self.index.sources[path].record;
        self.page(
            path,
            record,
            self.document(path, doc)?,
            name,
            version,
            &BTreeMap::new(),
        )
    }

    /// A source's document: `doc` if just read, else the cache's.
    fn document(&self, path: &str, doc: Option<&Document>) -> Result<Document> {
        if let Some(d) = doc {
            return Ok(d.clone());
        }
        let p = self.doc_path(&self.index.sources[path].read);
        let json = fs::read(&p).map_err(io(&p))?;
        panir::from_slice(&json).map_err(|e| Error(format!("{}: {e}", p.display())))
    }

    #[cfg(feature = "search")]
    /// The search step, after the build: Pagefind's index of every page
    /// that is built, made again when its key (each page's URL, read and
    /// the record's fields it uses) changed; its files written where they
    /// differ, and those it no longer makes removed. The number written.
    fn search(&mut self, docs: &HashMap<String, Document>) -> Result<usize> {
        // each page at its first output's URL (`a/b/present.html` for a
        // page in slides alone)
        let mut pages = Vec::new();
        let primary = |s: &(&String, &Source)| {
            let r = &s.1.record;
            !r.draft && !r.unlisted && r.translation.is_empty()
        };
        for (p, s) in self.index.sources.iter().filter(primary) {
            if let Some((name, o)) = self.outputs(&s.record).first() {
                let url = match o.file == "index.html" {
                    true => s.record.url.clone(),
                    false => s.record.output(name, &o.file),
                };
                pages.push((p, s, url));
            }
        }
        let mut k = vec![self.settings.clone(), self.config.site.lang.clone()];
        for (_, s, url) in &pages {
            let r = &s.record;
            k.extend([url, &s.read, &r.title, &r.tags.join("\n"), &r.category].map(String::from));
        }
        let k = key(&k);
        let (old, names) = &self.index.search;
        let there = |(f, at): &(String, Stamp)| stamp(&self.output.join("pagefind").join(f)) == Some(*at);
        if *old == k && names.iter().all(there) {
            return Ok(0);
        }
        let entry = |(p, s, url): &(&String, &Source, String)| {
            let doc = self.document(p, docs.get(*p))?;
            let text: Vec<String> = doc.blocks.iter().map(panir::stringify).collect();
            Ok(search::Entry {
                url: url.clone(),
                title: s.record.title.clone(),
                text: text.join("\n"),
                tags: s.record.tags.clone(),
                category: s.record.category.clone(),
            })
        };
        let entries = pages.par_iter().map(entry).collect::<Result<Vec<_>>>()?;
        let files = search::index(entries, &self.config.site.lang)?;
        let written = (files.par_iter())
            .map(|(f, bytes)| self.write(&format!("pagefind/{f}"), bytes))
            .collect::<Result<Vec<bool>>>()?;
        let made: BTreeMap<String, Stamp> = (files.into_iter())
            .map(|f| (f.0.clone(), self.stamp(&format!("pagefind/{}", f.0))))
            .collect();
        for (f, at) in names.iter().filter(|f| !made.contains_key(&f.0)) {
            self.remove_own(&format!("pagefind/{f}"), *at);
        }
        self.index.search = (k, made.into_iter().collect());
        Ok(written.into_iter().filter(|w| *w).count())
    }

    /// A source's output in the profile `name`: the content meant for it,
    /// its links to other sources made links to their pages and its images
    /// and links to files to where they are in the output, links to its
    /// other outputs and its versions; its version in `version` if given
    /// (made by conversion). The pages it links to are found in the
    /// records, else in `placed` (a preview's: those no build has placed).
    #[allow(clippy::too_many_arguments)]
    fn page(
        &self,
        path: &str,
        record: &Record,
        mut doc: Document,
        name: &str,
        version: Option<&str>,
        placed: &BTreeMap<String, String>,
    ) -> Result<Vec<u8>> {
        profile::for_profile(&mut doc, name);
        // its profile's metadata file, under its own
        for (k, v) in &self.profiles[name].meta {
            doc.meta.entry(k.clone()).or_insert_with(|| v.clone());
        }
        // a PDF's writer is Typst's or LaTeX's: header texts raw in it
        let raw = self.profiles[name].engine.map(|e| match e {
            config::PdfEngine::Typst => "typst",
            _ => "latex",
        });
        profile::includes(&mut doc, raw).map_err(Error)?;
        // where its links are made from: itself, or the site's root
        let from = self.links_from(&record.url);
        let lang = self.lang_of(record, version);
        let convert = version.and_then(|l| self.converters.get(l));
        if let Some(c) = convert {
            c.doc(&mut doc);
        }
        // (its file name's over its front matter's)
        if version.is_some() || !record.translation.is_empty() || !doc.meta.contains_key("lang") {
            doc.meta.insert("lang".into(), meta(lang));
        }
        // its versions, each in its language, linked (all beside it)
        let here = match version {
            Some(l) => lang::versioned(&out_file(&record.url, "index.html"), l),
            None => record.url.clone(),
        };
        let file = |url: &str| match url.rsplit('/').next() {
            Some("" | "index.html") | None => "./".to_string(),
            Some(f) => href(f),
        };
        if let Some(versions) = self.versions.get(path) {
            let base = self.config.site.url.trim_end_matches('/');
            let link = |(l, url): &(String, String)| {
                let mut m = BTreeMap::from([("lang", meta(l)), ("name", meta(&lang::name(l)))]);
                m.insert("href", meta(&file(url)));
                m.insert("url", meta(&format!("{base}/{}", record::encode(url))));
                m.insert("current", MetaValue::MetaBool(*url == here));
                MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), v)).collect())
            };
            let links = MetaValue::MetaList(versions.iter().map(link).collect());
            doc.meta.insert("translations".into(), links);
        }
        if here != record.url || !record.translation.is_empty() {
            doc.meta.insert("self-href".into(), meta(&file(&here)));
        }
        // its preview at the top of its content, where it is in the output
        if self.profiles[name].show_image {
            let image = match record.files.get(&record.image) {
                Some((out, _)) => relative(&from, out),
                None if record.image.contains("://") => record.image.clone(),
                None => String::new(),
            };
            if !image.is_empty() {
                doc.meta.insert("show-image".into(), meta(&image));
            }
        }
        // Open Graph's image: its `image` (the one its listings show), or
        // else the first, at its URL in the output
        let base = self.config.site.url.trim_end_matches('/');
        struct Images(Vec<(String, String)>);
        impl panir::Visit for Images {
            fn visit_inline(&mut self, x: &Inline) {
                if let Inline::Image(i) = x {
                    let alt = i.attr.get("fig-alt").map(String::from);
                    let alt = alt.unwrap_or_else(|| panir::stringify(&i.content));
                    self.0.push((i.target.url.to_string(), alt));
                }
                panir::walk_inline_ref(self, x);
            }
        }
        let mut images = Images(Vec::new());
        if self.config.site.open_graph && !base.is_empty() {
            match record.image.is_empty() {
                true => panir::Visit::visit_pandoc(&mut images, &doc),
                false => images.0.push((record.image.clone(), record.title.clone())),
            }
        }
        // the first that is a file of the site's or a URL (not a figure
        // a filter fills, an image from an embedded page)
        let image = images.0.into_iter().find_map(|(url, alt)| {
            let image = match record.files.get(&url) {
                Some((out, _)) => format!("{base}/{out}"),
                None if url.contains("://") => url,
                None if record.own.contains(&url) => format!("{base}/{}{url}", page_dir(&record.url)),
                None => return None,
            };
            Some((image, alt))
        });
        if let Some((image, alt)) = image {
            doc.meta.insert("og-image".into(), meta(&image));
            // raw: a text's `"` would end the attribute
            let alt = Inline::RawInline(Box::new(panir::RawInline {
                format: "html".into(),
                text: callout::escape(&alt).into(),
            }));
            doc.meta
                .insert("og-image-alt".into(), MetaValue::MetaInlines(vec![alt]));
        }
        // a PDF's pictures: named by their place in the output, and copied
        // there in the engine's scratch directory (`pictures`)
        let pdf = self.profiles.get(name).is_some_and(|p| p.engine.is_some());
        struct Links<'a>(
            &'a Site,
            &'a str,
            &'a Record,
            &'a str,
            Option<Vec<(PathBuf, String)>>,
            &'a BTreeMap<String, String>,
        );
        impl panir::VisitMut for Links<'_> {
            fn visit_inline(&mut self, x: &mut Inline) {
                let (url, image) = match x {
                    Inline::Link(l) => (&mut l.target.url, false),
                    Inline::Image(i) => (&mut i.target.url, true),
                    _ => return panir::walk_inline(self, x),
                };
                let here = self.3;
                if let Some((target, fragment)) = local_page(self.1, url)
                    && let Some(to) = (self.0.index.sources.get(&target).map(|t| &t.record.url))
                        .or_else(|| self.5.get(&target))
                {
                    *url = format!("{}{fragment}", relative(here, to)).into();
                } else if let (true, Some(pictures)) = (image, &mut self.4)
                    && let Some((out, src)) = self.2.files.get(url.as_str())
                    && !src.is_empty()
                {
                    pictures.push((self.0.root.join(src), out.clone()));
                    *url = out.clone().into();
                } else if let Some(path) = media::local(url)
                    && let Some((out, _)) = self.2.files.get(url.as_str())
                    && media::decode(path) != relative(here, out)
                {
                    let rest = &url[path.len()..];
                    *url = format!("{}{rest}", relative(here, out)).into();
                }
                panir::walk_inline(self, x);
            }
        }
        let mut links = Links(self, path, record, &from, pdf.then(Vec::new), placed);
        panir::VisitMut::visit_pandoc(&mut links, &mut doc);
        let pictures = links.4.unwrap_or_default();
        // its listings, in their divs or after its content (its `listing`
        // is not the template's, which says a derived page is a listing)
        doc.meta.remove("listing");
        for (l, items) in record.listings.iter().zip(self.listed(path, record)) {
            let block = match self.listing_templates.get(&l.template) {
                Some(t) if !l.template.is_empty() => self.template_listing(l, t, &from, &items)?,
                _ => l.block(&from, &items, self.config.site.date_format.as_deref()),
            };
            listing::place(&mut doc.blocks, &l.id, block);
        }
        // the post graph's page: the viewer after its content
        if self.graph_source() == Some(path) {
            let text = viewer(&relative(&from, ""));
            let raw = panir::RawBlock {
                format: "html".into(),
                text: text.into(),
            };
            doc.blocks.push(panir::Block::RawBlock(Box::new(raw)));
        }
        // a post's tags, linking to their pages
        if record.listed {
            let tag = |t: &String| {
                let m = [
                    ("name", t.clone()),
                    ("href", relative(&from, &format!("tags/{t}/"))),
                ];
                MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), meta(&v))).collect())
            };
            let tags = record.tags.iter().filter(|t| segment(t)).map(tag).collect();
            doc.meta.insert("tag-links".into(), MetaValue::MetaList(tags));
        }
        let outputs = self.outputs(record);
        let link = |(n, p): &(&str, &Profile)| {
            let out = record.output(n, &p.file);
            let href = if p.file == "index.html" && !record.output_files.contains_key(*n) {
                "./".into()
            } else {
                href(out.rsplit('/').next().unwrap_or_default())
            };
            let m = [("href", meta(&href)), ("label", meta(&p.label))];
            MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        let others: Vec<_> = outputs.iter().filter(|o| o.0 != name).map(link).collect();
        if !others.is_empty() {
            doc.meta
                .insert("output-links".into(), MetaValue::MetaList(others));
        }
        // links to its source in the site's repository
        if let Some(r) = &self.config.site.repo {
            let base = r.url.trim_end_matches('/');
            let file = [r.subdir.trim_matches('/'), path].join("/");
            let file = file.trim_start_matches('/');
            let link = |a: &config::RepoAction| {
                let (href, text) = match a {
                    config::RepoAction::Source => (format!("{base}/blob/{}/{file}", r.branch), "View source"),
                    config::RepoAction::Edit => {
                        (format!("{base}/edit/{}/{file}", r.branch), "Edit this page")
                    }
                    config::RepoAction::Issue => (format!("{base}/issues/new"), "Report an issue"),
                };
                let m = [("href", meta(&href)), ("text", meta(text))];
                MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), v)).collect())
            };
            let links = r.actions.iter().map(link).collect();
            doc.meta.insert("repo-links".into(), MetaValue::MetaList(links));
        }
        let years = self.years_of(record);
        let profile = self
            .profiles
            .get(name)
            .ok_or_else(|| Error(format!("{name}: no such profile")))?;
        // `toc: true` in its front matter (in `para`, unless `toc: false`
        // or the site's `toc`; not in a PDF): a table of contents,
        // `toc-depth` deep (pandoc's default, 3)
        let on = match doc.meta.contains_key("toc") {
            true => flag(&doc.meta, "toc"),
            false => self.para() && self.config.site.toc && profile.engine.is_none(),
        };
        let toc = on.then(|| {
            let depth = doc.meta.get("toc-depth").map(panir::stringify);
            depth.and_then(|d| d.parse().ok()).unwrap_or(3)
        });
        // the filters it names, those this build runs; a Lua one finds
        // the source in `para-input-file` (the shim's `quarto.doc`)
        let filters = record
            .filters
            .iter()
            .filter_map(|n| self.named.get(n).cloned())
            .collect();
        let source = self.root.join(path);
        doc.meta
            .insert("para-input-file".into(), meta(&source.to_string_lossy()));
        let dir = source.parent().map(Path::to_path_buf);
        let bibliography = self.bibliographies(path, doc.meta.get("bibliography"))?;
        // its own citation style (pandoc's `csl`, from its directory), in
        // place of the site's
        let csl = self.bibliographies(path, doc.meta.get("csl"))?.pop();
        let page = Page {
            toc,
            filters,
            dir,
            bibliography,
            csl,
            pictures,
            gallery: record.gallery,
        };
        self.render(doc, &from, path, &years, profile, Some(page), lang, convert)
    }

    /// Where the page at `url` makes its links from: itself, but
    /// `404.html`, which a server shows for a missing URL at any depth,
    /// from the site's path (its `url`'s, else `/`), as the Python build
    /// wrote it.
    fn links_from(&self, url: &str) -> String {
        if url != "404.html" {
            return url.into();
        }
        let site = self.config.site.url.split_once("://").map_or("", |u| u.1);
        let path = site.split_once('/').map_or("", |p| p.1).trim_matches('/');
        match path {
            "" => "/404.html".into(),
            p => format!("/{p}/404.html"),
        }
    }

    /// The pages each of a page's listings shows, in its order: those its
    /// `contents` name, from the source `path`'s directory, but itself,
    /// drafts and written versions. From the records (no read): O(N) a
    /// listing, in memory.
    fn listed(&self, path: &str, record: &Record) -> Vec<Vec<&Record>> {
        let listed = self.listed_sources(path, record).into_iter();
        listed
            .map(|items| items.into_iter().map(|i| i.1).collect())
            .collect()
    }

    /// [`Site::listed`], each page with its source.
    fn listed_sources(&self, path: &str, record: &Record) -> Vec<Vec<(&str, &Record)>> {
        let dir = path.rsplit_once('/').map_or("", |d| d.0);
        let each = |l: &Listing| {
            let mut items: Vec<(&str, &Record)> = (self.index.sources.iter())
                .filter(|(p, s)| *p != path && !s.record.draft && !s.record.unlisted)
                .filter(|(_, s)| s.record.translation.is_empty())
                .filter(|(p, _)| l.names(dir, p))
                .map(|(p, s)| (p.as_str(), &s.record))
                .collect();
            l.sort(dir, &mut items);
            items
        };
        record.listings.iter().map(each).collect()
    }

    /// The years a page shows: its date's, else the site's.
    fn years_of(&self, record: &Record) -> String {
        year(&record.date).map_or_else(|| self.years.clone(), String::from)
    }

    /// Render a page at `url` in `profile` with the site's template;
    /// `{years}` in the footer is `years`; a source's page is `page`, and
    /// says how deep a table of contents it has, if any; the site's values
    /// are those in `lang`, converted by `convert` if given.
    #[allow(clippy::too_many_arguments)]
    fn render(
        &self,
        mut doc: Document,
        url: &str,
        fallback_title: &str,
        years: &str,
        profile: &Profile,
        page: Option<Page>,
        lang: &str,
        convert: Option<&lang::Converter>,
    ) -> Result<Vec<u8>> {
        let site = &self.config.site;
        let root = relative(url, "");
        let translation = self.translation(lang);
        let own = translation.map(|l| &self.config.translations[l]);
        let mut site_title = meta(own.and_then(|t| t.title.as_ref()).unwrap_or(&site.title));
        let nav = translation.and_then(|l| self.navs.get(l)).unwrap_or(&self.nav);
        let mut nav = nav.meta(url);
        if let Some(c) = convert {
            c.meta(&mut site_title);
            nav.values_mut().for_each(|v| c.meta(v));
        }
        let site_title_text = panir::stringify(&site_title);
        doc.meta.insert("site-title".into(), site_title);
        // its dates as the site writes them
        for k in ["date", "date-modified"] {
            let date = doc.meta.get(k).map(panir::stringify);
            let format = site.date_format.as_deref();
            if let Some(d) = date.zip(format).and_then(|(d, f)| derive::format_date(&d, f)) {
                doc.meta.insert(k.into(), meta(&d));
            }
        }
        if !doc.meta.contains_key("lang") {
            doc.meta.insert("lang".into(), meta(&site.lang));
        }
        if !doc.meta.contains_key("title") && !doc.meta.contains_key("pagetitle") {
            // in `para`, Quarto's: the file's name, lower case, without a
            // number or date in front (`02-pandoc.md` is `pandoc`)
            let stem = fallback_title.rsplit('/').next().unwrap_or_default();
            let stem = stem.rsplit_once('.').map_or(stem, |s| s.0).to_lowercase();
            let short = stem.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-');
            let title = if self.para() && !short.is_empty() {
                short
            } else {
                fallback_title
            };
            doc.meta.insert("pagetitle".into(), meta(title));
        }
        let title = doc.meta.get("title").map(panir::stringify);
        // its description: its `description` (pandoc's `description-meta`),
        // else its abstract's opening sentences (`listing::opening`: its
        // first paragraph, cut within 200 characters), else on the front
        // page the site's; else none (the site's line does not describe
        // another page)
        if !doc.meta.contains_key("description") {
            let opening = |text: String| {
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                listing::opening(&text, 200)
            };
            let text = match doc.meta.get("abstract") {
                Some(MetaValue::MetaBlocks(b)) => {
                    opening(b.first().map(panir::stringify).unwrap_or_default())
                }
                Some(a) => opening(panir::stringify(a)),
                None if url.is_empty() || url == "index.html" => {
                    let mut d = meta(&site.description);
                    if let Some(c) = convert {
                        c.meta(&mut d);
                    }
                    panir::stringify(&d)
                }
                None => String::new(),
            };
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                // raw: a text's `"` would end the attribute
                let text = Inline::RawInline(Box::new(panir::RawInline {
                    format: "html".into(),
                    text: callout::escape(&text).into(),
                }));
                doc.meta
                    .insert("page-description".into(), MetaValue::MetaInlines(vec![text]));
            }
        }
        // the page's style sheets (the search page's), then the profile's
        let mut css = match doc.meta.remove("css") {
            Some(MetaValue::MetaList(l)) => l,
            Some(v) => vec![v],
            None => vec![],
        };
        css.extend(
            profile
                .css
                .iter()
                .map(|c| match record::scheme(c) || c.starts_with('/') {
                    true => meta(c),
                    false => meta(&format!("{root}{c}")),
                }),
        );
        if !css.is_empty() {
            doc.meta.insert("css".into(), MetaValue::MetaList(css));
        }
        // the built-in theme has its style: none of pandoc's own (the
        // Python build gave every page a style sheet, which turns it off)
        if self.builtin.is_some() {
            doc.meta.insert("document-css".into(), MetaValue::MetaBool(false));
        }
        doc.meta.extend(nav.into_iter().map(|(k, v)| (k.into(), v)));
        let mut variables = BTreeMap::from([
            ("root".to_string(), root),
            ("footer".to_string(), site.footer.replace("{years}", years)),
            ("announcement".to_string(), site.announcement.clone()),
            ("header-includes".to_string(), site.header_includes.clone()),
            ("include-after".to_string(), profile.include_after.clone()),
            ("logo".to_string(), site.logo.clone()),
        ]);
        if !self.config.mathjax.is_empty() {
            variables.insert("mathjax-config".into(), MATHJAX.into());
        }
        if self.fed {
            variables.insert("feed".into(), site.feed_file.clone());
        }
        if site.open_graph {
            variables.insert("open-graph".into(), "true".into());
        }
        if self.config.graph.is_some() {
            variables.insert("graph".into(), "true".into());
            variables.insert("graph-page".into(), self.graph_url());
        }
        if let Some(s) = &self.config.search {
            variables.insert("search".into(), s.page.clone());
        }
        // a page titled as the site is not "X – X"
        if title.as_deref() == Some(&site_title_text) {
            variables.insert("site-titled".into(), "true".into());
        }
        variables.retain(|_, v| !v.is_empty());
        // a PDF: by its page's `pdf-engine` if one of the profile's kind,
        // from pandoc's LaTeX or Typst; none of the theme's variables
        let pdf = profile.engine.map(|e| {
            let named = doc.meta.get("pdf-engine").map(panir::stringify);
            let named = named.and_then(|n| toml::Value::String(n).try_into().ok());
            named.unwrap_or(e)
        });
        let format = match pdf {
            Some(config::PdfEngine::Typst) => "typst".into(),
            Some(_) => "latex".into(),
            None => profile.writer.clone(),
        };
        if pdf.is_some() {
            variables.clear();
        }
        let (toc, page_filters, dir, own, own_csl, pictures, gallery) =
            page.map_or_else(Default::default, |p| {
                (
                    p.toc,
                    p.filters,
                    p.dir,
                    p.bibliography,
                    p.csl,
                    p.pictures,
                    p.gallery,
                )
            });
        // a gallery's lightbox (not in a PDF, whose variables are gone)
        if gallery && pdf.is_none() {
            variables.insert("gallery".into(), "true".into());
        }
        // a source's page: citeproc, with its own bibliography or the
        // site's (a derived page cites nothing)
        let bibliography = match own.is_empty() {
            true => dir.as_ref().and(self.citeproc[0].clone()).into_iter().collect(),
            false => own,
        };
        let division = doc.meta.get("top-level-division").map(panir::stringify);
        let writer = Writer {
            format,
            template: profile.template.clone(),
            variables,
            page_filters,
            filters: profile.filters.clone(),
            toc,
            bibliography,
            csl: own_csl.or_else(|| dir.as_ref().and(self.citeproc[1].clone())),
            email_obfuscation: profile.email_obfuscation,
            number_sections: flag(&doc.meta, "number-sections"),
            top_level_division: division,
            slide_level: doc
                .meta
                .get("slide-level")
                .and_then(|l| panir::stringify(l).parse().ok()),
            dir,
            // the theme's transforms, after the page's filters
            post: self.para().then_some(theme_transforms as fn(&mut Document)),
        };
        let bytes = self.engine.write(&doc, &writer, self.trust)?;
        match pdf {
            Some(e) => {
                let scratch = self.cache.join("pdf").join(key(&[url]));
                engine::typeset(
                    &bytes,
                    e,
                    &profile.engine_opts,
                    &pictures,
                    &scratch,
                    &self.programs,
                )
            }
            None => Ok(bytes),
        }
    }

    /// The static files of the site's directory `dir`, copied to `to` in
    /// the output: a copy node each, keyed by the file's size and time.
    fn static_files(&self, dir: &str, to: &str) -> Result<Vec<(String, String, Job<'static>)>> {
        let from = confined(&self.root, &self.root.join(dir), self.trust)?;
        let to = to.trim_matches('/');
        // a file, copied to `to`
        if from.is_file() {
            return Ok(copy(from, to.into()).into_iter().collect());
        }
        let mut jobs = Vec::new();
        for f in walk(&self.root, &from, &self.skip, self.trust)? {
            let out = match to {
                "" => f.clone(),
                _ => format!("{to}/{f}"),
            };
            jobs.extend(copy(from.join(&f), out));
        }
        Ok(jobs)
    }

    /// The write node: `bytes` to `out` in the output, if they differ from
    /// what is there.
    fn write(&self, out: &str, bytes: &[u8]) -> Result<bool> {
        self.below_output(out)?;
        let path = self.output.join(out);
        if fs::read(&path).is_ok_and(|b| b == bytes) {
            return Ok(false);
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io(dir))?;
        }
        write_file(&path, bytes)?;
        Ok(true)
    }

    /// The stamp of `out` in the output, just written (none: zero, which
    /// no file matches).
    fn stamp(&self, out: &str) -> Stamp {
        stamp(&self.output.join(out)).unwrap_or_default()
    }

    /// Remove `out`, which para.site no longer makes, if the file there is
    /// still the one it left (`at`): a file put in its place, or another
    /// output's, is not para.site's to remove.
    fn remove_own(&self, out: &str, at: Stamp) {
        let path = self.output.join(out);
        if self.below_output(out).is_ok() && stamp(&path) == Some(at) {
            let _ = fs::remove_file(path);
        }
    }

    /// `out` is below the output's root: no `..` (a tag can name one);
    /// untrusted, no symbolic link on the way, as the site could have put
    /// one there, leading anywhere.
    fn below_output(&self, out: &str) -> Result<()> {
        if out.split('/').any(|n| matches!(n, "" | "." | "..")) {
            return Err(Error(format!("{out}: not a path below the output")));
        }
        if self.trust == Trust::Trusted {
            return Ok(());
        }
        let mut p = self.output.clone();
        for name in out.split('/') {
            p.push(name);
            if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(Error(format!(
                    "{}: a symbolic link in an untrusted site's output",
                    p.display()
                )));
            }
        }
        Ok(())
    }
}

/// The filters of `fs` this build runs (DESIGN, "Trust"), their files
/// resolved; a warning for each left out, in `left_out`, and what they
/// are, for the reads' key, in `code`.
fn runnable(
    fs: &[Filter],
    whose: &str,
    root: &Path,
    trust: Trust,
    left_out: &mut Vec<String>,
    code: &mut Vec<Vec<u8>>,
) -> Result<Vec<Filter>> {
    let mut run = Vec::new();
    for f in fs {
        let (Filter::Wasm(p) | Filter::Lua(p) | Filter::Quarto(p) | Filter::External(p, _)) = f;
        if let Err(why) = may_run(f, trust) {
            left_out.push(format!("{whose}: filter `{}`: {why}: skipped", p.display()));
            continue;
        }
        let f = match f {
            Filter::Wasm(_) | Filter::Lua(_) | Filter::Quarto(_) => {
                let real = confined(root, &root.join(p), trust)?;
                code.push(fs::read(&real).map_err(io(&real))?);
                match f {
                    Filter::Wasm(_) => Filter::Wasm(real),
                    Filter::Quarto(_) => Filter::Quarto(real),
                    _ => Filter::Lua(real),
                }
            }
            // a program by its name, on `PATH`, or by its path in the site
            Filter::External(_, _) if p.components().count() == 1 => f.clone(),
            Filter::External(_, cwd) => Filter::External(root.join(p), *cwd),
        };
        code.push(format!("{f:?}").into_bytes());
        run.push(f);
    }
    Ok(run)
}

/// Place the source `p` of the collection `c` (its URL, [`place`]), as the
/// version in a language of another source if its name says so and that
/// source is one (`has`: `x.en.md` of `x.md`, beside it); the path it is
/// placed at (`x.md`'s).
fn place_source(
    r: &mut Record,
    p: &str,
    c: &Collection,
    langs: &BTreeMap<String, config::Translation>,
    stem_html: impl Fn(&str) -> bool,
    has: impl Fn(&str) -> bool,
) -> String {
    let split = lang::split(p, langs.keys());
    let at = split.as_ref().map_or(p.to_string(), |s| s.0.clone());
    place(r, &at, c, stem_html);
    r.translation.clear();
    r.converted.clear();
    match split {
        Some((primary, l)) if has(&primary) => {
            r.translation = l.into();
            r.url = lang::versioned(&out_file(&r.url, "index.html"), l);
            r.base = r.url.clone();
        }
        Some((_, l)) => r.lang = l.into(),
        None => {}
    }
    at
}

/// The copy node of the file `src` to `out` in the output, keyed by its
/// path, size and time; none if it is gone.
fn copy(src: PathBuf, out: String) -> Option<(String, String, Job<'static>)> {
    let meta = fs::metadata(&src).ok()?;
    let k = key(&[
        src.as_os_str().as_encoded_bytes(),
        &meta.len().to_le_bytes(),
        &mtime(&meta).to_le_bytes(),
    ]);
    Some((out, k, Job::Copy(src)))
}

/// What a source's page renders with: its table of contents' depth if it
/// has one, the filters it names, and its directory (where its external
/// filters run).
struct Page {
    toc: Option<u8>,
    filters: Vec<Filter>,
    dir: Option<PathBuf>,
    /// Its own `bibliography` (Quarto's, from its directory), in place of
    /// the site's.
    bibliography: Vec<PathBuf>,
    /// Its own `csl`, from its directory, in place of the site's.
    csl: Option<PathBuf>,
    /// A PDF's pictures: the site's file, and where the document names it
    /// (its place in the output), in the engine's scratch directory.
    pictures: Vec<(PathBuf, String)>,
    /// It shows a gallery: the template loads the lightbox.
    gallery: bool,
}

/// The `para` theme's transforms of a page, after its filters (as
/// Quarto's processing follows the user's): callouts, Quarto's spellings,
/// tabsets.
fn theme_transforms(doc: &mut Document) {
    callout::callouts(doc);
    quarto::render(doc);
}

/// A Lua filter of the site's, with Quarto's API its filters use
/// (`quarto.doc.input_file`, the page's source; `is_format`;
/// `quarto.project.directory`, the site; `quarto.log`), as the Python
/// build gave them: a file in the cache running it.
fn lua_shim(cache: &Path, root: &Path, filter: &Path) -> Result<PathBuf> {
    let q = |p: &Path| format!("{:?}", p.to_string_lossy());
    let lua = format!(
        r#"-- para.site: Quarto's quarto.doc for {path}, then it
PANDOC_SCRIPT_FILE = {path}
local function is_format(name)
  if FORMAT == "latex" then return name == "latex" or name == "pdf" end
  if FORMAT == "typst" then return name == "typst" end
  return name == "html" or name == "html:js"
end
local function log(...)
  local words = {{}}
  for i = 1, select('#', ...) do words[i] = tostring((select(i, ...))) end
  io.stderr:write(table.concat(words, " "), "\n")
end
quarto = {{
  doc = {{ input_file = "", is_format = is_format }},
  project = {{ directory = {root} }},
  log = {{ output = log, warning = log, error = log }},
}}
-- a program it runs, in the page's folder (Quarto ran the filter there)
local pipe = pandoc.pipe
pandoc.pipe = function(command, args, input)
  local dir = quarto.doc.input_file:match("^(.*)/") or "."
  return pipe("sh", {{ "-c", 'cd "$0" && exec "$@"', dir, command, table.unpack(args) }}, input)
end
local filters = dofile({path})
if filters == nil then
  local own = {{}}
  for name, f in pairs(_G) do
    if type(f) == "function" and name:match("^%u") then own[name] = f end
  end
  filters = {{ own }}
elseif filters[1] == nil then
  filters = {{ filters }}
end
table.insert(filters, 1, {{ Meta = function(m)
  quarto.doc.input_file = pandoc.utils.stringify(m["para-input-file"] or "")
end }})
return filters
"#,
        path = q(filter),
        root = q(root)
    );
    let file = cache.join("lua").join(format!("{}.lua", key(&[&lua])));
    fs::create_dir_all(cache.join("lua")).map_err(io(cache))?;
    write_file(&file, lua.as_bytes())?;
    Ok(file)
}

/// What a render, copy and write node does.
enum Job<'a> {
    /// A source's output, in a profile, and in a language it is converted
    /// to.
    Page(&'a str, &'a str, Option<&'a str>),
    /// A derived output, at its URL.
    Derived(String, Derived),
    /// A sidebar's file, by the theme's template, from its entries.
    Sidebar(&'a Path, String, MetaValue),
    /// A static file, from there.
    Copy(PathBuf),
}

/// paragraphic's viewer drawing the whole graph, on a page whose way to
/// the site's root is `root` (d3 from cdnjs).
fn viewer(root: &str) -> String {
    let d3 = "https://cdnjs.cloudflare.com/ajax/libs/d3/7.9.0/d3.min.js";
    format!(
        "<div class=\"paragraphic\" data-src=\"{root}graph.json\"></div>\n<script src=\"{d3}\"></script>\n<script src=\"{root}paragraphic.js\"></script>"
    )
}

/// A derived page of raw HTML (the graph's, the search's), with a style
/// sheet.
fn raw_page(url: &str, title: &str, html: String, css: Option<String>) -> (String, Derived) {
    let text = panir::RawBlock {
        format: "html".into(),
        text: html.into(),
    };
    let (url, mut page) = derive::article(url, title, vec![panir::Block::RawBlock(Box::new(text))]);
    if let (Derived::Page(doc), Some(c)) = (&mut page, css) {
        doc.meta.insert("css".into(), MetaValue::MetaList(vec![meta(&c)]));
    }
    (url, page)
}

fn meta(s: &str) -> MetaValue {
    MetaValue::MetaString(s.into())
}

/// What the navigation calls a page: its title, else its first heading.
fn title(r: &Record) -> &str {
    if r.title.is_empty() { &r.heading } else { &r.title }
}

/// A file's path, size and modification time (0, 0 if it is gone).
fn stat(path: &str) -> (String, u64, u128) {
    let (size, time) = fs::metadata(path).map_or((0, 0), |m| (m.len(), mtime(&m)));
    (path.into(), size, time)
}

/// A file's modification time, in nanoseconds (0 if unknown).
fn mtime(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos())
}

/// A hash of `parts`, each length-prefixed: a node's key.
fn key<T: AsRef<[u8]>>(parts: &[T]) -> String {
    let mut h = blake3::Hasher::new();
    for p in parts {
        let p = p.as_ref();
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().to_hex().to_string()
}
