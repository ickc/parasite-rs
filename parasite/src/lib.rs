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

pub mod check;
pub mod config;
mod derive;
pub mod engine;
mod files;
mod profile;
mod record;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use panir::{Inline, MetaValue};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use config::{Collection, Config};
use derive::{Derived, derive, segment, years};
pub use engine::{Document, Engine, Filter, Libpandoc, Reader, Trust, Writer, may_run, programs};
use files::{confined, copy_file, io, output_dir, walk, write_file};
pub use record::Record;
use record::{collection, is_dir, local_page, out_file, place, record, relative};

/// What went wrong, said for a person.
#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<libpandoc::Error> for Error {
    fn from(e: libpandoc::Error) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The built-in theme, bootblog4: its templates, and its style sheets in
/// one file.
const THEME: [(&str, &str); 2] = [
    ("page.html", include_str!("theme/bootblog4/page.html")),
    ("slidy.html", include_str!("theme/bootblog4/slidy.html")),
];
const THEME_CSS: (&str, &str) = (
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
);
/// Where the site's MathJax config is written.
const MATHJAX: &str = "assets/js/mathjax-config.js";
/// The reader of every source, for now.
const FROM: &str = "markdown";
/// The profile of the derived pages, and of a page at a file's URL
/// (`404.html`).
const HTML: &str = "html";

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
}

/// The nodes that ran.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub read: usize,
    pub render: usize,
    /// Outputs written: rendered, and different from what was there.
    pub write: usize,
}

#[derive(Clone, Serialize, Deserialize)]
struct Source {
    size: u64,
    mtime: u128,
    /// The read node's key: its document's name in the cache.
    read: String,
    record: Record,
}

/// The cache's index: each source's last read, each output's last render.
#[derive(Default, Serialize, Deserialize)]
struct Index {
    /// The reads' settings they were made with: others, all are read again.
    settings: String,
    sources: BTreeMap<String, Source>,
    outputs: BTreeMap<String, String>,
}

/// A profile as this build makes it: its template a file, its filters
/// those it may run.
struct Profile {
    writer: String,
    template: PathBuf,
    file: String,
    label: String,
    css: Vec<String>,
    filters: Vec<Filter>,
}

pub struct Site {
    root: PathBuf,
    trust: Trust,
    output: PathBuf,
    cache: PathBuf,
    config: Config,
    /// The built-in theme (its style sheets are written), or the site's.
    builtin: bool,
    reader: Reader,
    profiles: BTreeMap<String, Profile>,
    /// What opening left out, and why: the first warnings of each build.
    left_out: Vec<String>,
    /// Directories in the site that hold no sources (the output, the theme).
    skip: Vec<PathBuf>,
    /// The reader's settings and the site inputs, hashed.
    settings: String,
    inputs: String,
    engine: Box<dyn Engine>,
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
            });
        }
        for c in &mut config.collections {
            c.dir = c.dir.trim_matches('/').into();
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
        let output = output_dir(&root, &config.site.output, options.output, trust)?;

        let theme = match &config.site.theme {
            Some(t) => confined(&root, &root.join(t), trust)?,
            None => {
                let theme = cache.join("theme");
                fs::create_dir_all(&theme).map_err(io(&theme))?;
                for (name, text) in THEME {
                    write_file(&theme.join(name), text.as_bytes())?;
                }
                theme
            }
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
        let mut filters =
            |fs: &[Filter], whose: &str| runnable(fs, whose, &root, trust, &mut left_out, &mut code);
        let mut reader = Reader {
            format: FROM.into(),
            filters: filters(&read.filters, "read")?,
            bibliography: None,
            csl: None,
        };
        let mut profiles = BTreeMap::new();
        let mut pdf = Vec::new();
        for (name, p) in &config.profiles {
            if p.writer == "pdf" {
                pdf.push(name);
                continue;
            }
            if !segment(&p.file) {
                return Err(Error(format!(
                    "profiles.{name}.file: {}: not a file name",
                    p.file
                )));
            }
            let profile = Profile {
                writer: p.writer.clone(),
                template: theme.join(&p.template),
                file: p.file.clone(),
                label: p.label.clone().unwrap_or_else(|| name.clone()),
                css: p.css.clone(),
                filters: filters(&p.filters, &format!("profile `{name}`"))?,
            };
            profiles.insert(name.clone(), profile);
        }
        if !profiles.contains_key(HTML) {
            return Err(Error("profiles.html: the pages' profile, not a PDF".into()));
        }
        for name in pdf {
            let why = programs(trust).err().unwrap_or("not built by this version");
            left_out.push(format!("profile `{name}`: PDF: {why}: skipped"));
        }
        // citeproc's files, read inside the site when untrusted
        for (field, path) in [
            (&mut reader.bibliography, &read.bibliography),
            (&mut reader.csl, &read.csl),
        ] {
            if let Some(p) = path {
                let real = confined(&root, &root.join(p), trust)?;
                code.push(fs::read(&real).map_err(io(&real))?);
                *field = Some(real);
            }
        }
        let all = reader
            .filters
            .iter()
            .chain(profiles.values().flat_map(|p| &p.filters));
        let engine = Libpandoc::new(vec![root.clone(), theme.clone()], all)?;
        // the reads' settings: the versions, the mode, the filters and
        // citeproc's files
        let mut settings = vec![
            env!("CARGO_PKG_VERSION").as_bytes().to_vec(),
            engine.version().into_bytes(),
            format!("{trust:?}").into_bytes(),
        ];
        settings.extend(code);
        let settings = key(&settings);
        // the site inputs: the config, and every file of the theme
        let mut inputs = vec![settings.clone().into_bytes(), config_text.into_bytes()];
        for f in walk(&root, &theme, &[], trust)? {
            let path = theme.join(&f);
            inputs.push(f.into_bytes());
            inputs.push(fs::read(&path).map_err(io(&path))?);
        }
        let inputs = key(&inputs);

        let index = fs::read(cache.join("index.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut skip = vec![output.clone(), theme.clone()];
        skip.extend(config.files.keys().map(|d| root.join(d)));
        Ok(Site {
            skip,
            reader,
            profiles,
            left_out,
            builtin: config.site.theme.is_none(),
            config,
            root,
            trust,
            output,
            cache,
            settings,
            inputs,
            engine: Box::new(engine),
            index,
            warnings: Vec::new(),
        })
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
            .filter(|s| s.ends_with(".md") && collection(&self.config.collections, s).is_some())
            .collect();
        self.run(sources, None)
    }

    /// Build after `changed` (files, absolute or from the site) changed,
    /// were added or were removed: no walk, and no other source looked at.
    pub fn update(&mut self, changed: &[PathBuf]) -> Result<Stats> {
        let mut sources: BTreeSet<String> = self.index.sources.keys().cloned().collect();
        let mut stat = BTreeSet::new();
        for c in changed {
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

    /// One page's HTML from unsaved text, with the site inputs in memory:
    /// no derived page refreshed, nothing written.
    pub fn preview(&self, path: &Path, text: &str) -> Result<Vec<u8>> {
        let rel = self
            .source_of(path)
            .ok_or_else(|| Error(format!("{}: not a source of the site", path.display())))?;
        let doc = self.engine.read(text.as_bytes(), &self.reader, self.trust)?;
        let mut record = record(&rel, &doc);
        place(&mut record, &rel, self.collection(&rel));
        self.page(&rel, &record, doc, HTML)
    }

    /// Every HTML file in the output that does not parse as XML, with its
    /// first fault; not the static files, which are the site's as they are.
    pub fn check(&self) -> Result<Vec<(String, String)>> {
        let mut copied = BTreeSet::new();
        for (dir, to) in &self.config.files {
            copied.extend(self.static_files(dir, to)?.into_iter().map(|j| j.0));
        }
        let mut faults = Vec::new();
        for f in walk(&self.output, &self.output, &[], self.trust)? {
            if f.ends_with(".html") && !copied.contains(&f) {
                let path = self.output.join(&f);
                let text = fs::read_to_string(&path).map_err(io(&path))?;
                if let Err(e) = check::xhtml(&text) {
                    faults.push((f, e));
                }
            }
        }
        Ok(faults)
    }

    /// `path`'s name in the site, if it names a source.
    fn source_of(&self, path: &Path) -> Option<String> {
        let rel = match path.is_absolute() {
            true => path.strip_prefix(&self.root).ok()?,
            false => path,
        };
        let abs = self.root.join(rel);
        let names: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
        let names = names?;
        let hidden = names.iter().any(|n| n.starts_with('.'));
        let skipped = self.skip.iter().any(|s| abs.starts_with(s));
        let rel = names.join("/");
        let ours = collection(&self.config.collections, &rel).is_some();
        (rel.ends_with(".md") && !hidden && !skipped && ours).then_some(rel)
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
            }
        }

        // where each page goes: from its path and collection, every build
        // (the config may have changed; no read needed)
        let collections = &self.config.collections;
        for (p, s) in &mut self.index.sources {
            place(
                &mut s.record,
                p,
                collection(collections, p).expect("a source is in a collection"),
            );
        }
        self.warnings = self.left_out.clone();
        let mut unknown: BTreeMap<&str, usize> = BTreeMap::new();
        for s in self.index.sources.values() {
            for f in &s.record.profiles {
                if !self.config.profiles.contains_key(f) {
                    *unknown.entry(f).or_default() += 1;
                }
            }
        }
        for (f, n) in unknown {
            self.warnings
                .push(format!("{n} pages ask for `{f}`: no such profile"));
        }

        // render, copy and write nodes: each page, the derived ones, the
        // static files
        let sources = &self.index.sources;
        let records = sources.values().map(|s| &s.record);
        let mut warnings = Vec::new();
        let derived = derive(records, &self.config.site, &mut warnings);
        self.warnings.extend(warnings);
        let sources = &self.index.sources;
        let mut jobs: Vec<(String, String, Job)> = Vec::new();
        for (p, s) in sources {
            // a render a profile: its output links to the others
            let outputs = self.outputs(&s.record);
            let mut k = vec![self.inputs.as_bytes(), s.read.as_bytes(), s.record.url.as_bytes()];
            k.extend(outputs.iter().map(|o| o.0.as_bytes()));
            for l in &s.record.links {
                k.push(l.as_bytes());
                k.push(sources.get(l).map_or(&b""[..], |t| t.record.url.as_bytes()));
            }
            for (name, profile) in &outputs {
                let out = out_file(&s.record.url, &profile.file);
                let k = key(&[key(&k).as_bytes(), name.as_bytes()]);
                jobs.push((out, k, Job::Page(p, name)));
            }
        }
        for (url, d) in derived {
            let k = match &d {
                Derived::Page(doc, years) => {
                    let doc = panir::to_string(doc);
                    key(&[
                        self.inputs.as_bytes(),
                        url.as_bytes(),
                        doc.as_bytes(),
                        years.as_bytes(),
                    ])
                }
                Derived::Bytes(b) => key(&[url.as_bytes(), b]),
            };
            jobs.push((out_file(&url, "index.html"), k, Job::Derived(url, d)));
        }
        if !self.config.mathjax.is_empty() {
            let json =
                serde_json::to_string_pretty(&self.config.mathjax).map_err(|e| Error(e.to_string()))?;
            let js = format!("window.MathJax = {json};\n").into_bytes();
            jobs.push((
                MATHJAX.into(),
                key(&[MATHJAX.as_bytes(), &js]),
                Job::Derived(MATHJAX.into(), Derived::Bytes(js)),
            ));
        }
        if self.builtin {
            let (out, css) = THEME_CSS;
            let k = key(&[out, css]);
            jobs.push((
                out.into(),
                k,
                Job::Derived(out.into(), Derived::Bytes(css.into())),
            ));
        }
        for (dir, to) in &self.config.files {
            match self.static_files(dir, to) {
                Ok(files) => jobs.extend(files),
                Err(e) => errors.push(format!("{dir}: {e}")),
            }
        }
        jobs.sort_by(|a, b| a.0.cmp(&b.0));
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
                let same = outputs.get(out) == Some(k) && (stat.is_some() || self.output.join(out).is_file());
                if same {
                    return (out, k, Ok(None));
                }
                let bytes = match job {
                    Job::Page(p, name) => self.source_page(p, name, docs.get(*p)),
                    Job::Derived(url, Derived::Page(doc, years)) => {
                        self.render(doc.clone(), url, url, years, &self.profiles[HTML])
                    }
                    Job::Derived(_, Derived::Bytes(b)) => Ok(b.clone()),
                    Job::Copy(src) => {
                        let copied = self
                            .below_output(out)
                            .and_then(|()| copy_file(src, &self.output.join(out)));
                        return (out, k, copied.map(|()| Some((false, true))));
                    }
                };
                (
                    out,
                    k,
                    bytes.and_then(|b| self.write(out, &b)).map(|w| Some((true, w))),
                )
            })
            .collect();
        let mut written = BTreeMap::new();
        for (out, k, r) in done {
            match r {
                Ok(ran) => {
                    if let Some((rendered, wrote)) = ran {
                        stats.render += usize::from(rendered);
                        stats.write += usize::from(wrote);
                    }
                    written.insert(out.clone(), k.clone());
                }
                Err(e) => errors.push(format!("{out}: {e}")),
            }
        }
        let gone = |o: &&String| jobs.binary_search_by(|j| j.0.as_str().cmp(o)).is_err();
        for out in outputs.keys().filter(gone) {
            if self.below_output(out).is_ok() {
                let _ = fs::remove_file(self.output.join(out));
            }
        }
        self.index.outputs = written;
        self.index.settings = self.settings.clone();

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
        {
            return Ok((o.clone(), None));
        }
        let bytes = fs::read(&real).map_err(io(&real))?;
        let read = key(&[
            self.settings.as_bytes(),
            FROM.as_bytes(),
            path.as_bytes(),
            blake3::hash(&bytes).as_bytes(),
        ]);
        if let Some(o) = old
            && o.read == read
        {
            let record = o.record.clone();
            return Ok((
                Source {
                    size,
                    mtime,
                    read,
                    record,
                },
                None,
            ));
        }
        let doc = self.engine.read(&bytes, &self.reader, self.trust)?;
        write_file(&self.doc_path(&read), panir::to_string(&doc).as_bytes())?;
        let record = record(path, &doc);
        Ok((
            Source {
                size,
                mtime,
                read,
                record,
            },
            Some(doc),
        ))
    }

    fn doc_path(&self, read: &str) -> PathBuf {
        self.cache.join("docs").join(format!("{read}.json"))
    }

    /// The profiles a page is made in: those it names that this build
    /// makes; at a file's URL (`404.html`), its `index.html` only.
    fn outputs(&self, record: &Record) -> Vec<(&str, &Profile)> {
        let made = |n: &String| self.profiles.get_key_value(n).map(|(n, p)| (n.as_str(), p));
        let mut outputs: Vec<_> = record.profiles.iter().filter_map(made).collect();
        outputs.retain(|o| is_dir(&record.url) || o.1.file == "index.html");
        outputs.dedup_by_key(|o| o.0);
        outputs
    }

    /// A source's output in the profile `name`, from its document if just
    /// read, else the cache's.
    fn source_page(&self, path: &str, name: &str, doc: Option<&Document>) -> Result<Vec<u8>> {
        let s = &self.index.sources[path];
        let doc = match doc {
            Some(d) => d.clone(),
            None => {
                let p = self.doc_path(&s.read);
                let json = fs::read(&p).map_err(io(&p))?;
                panir::from_slice(&json).map_err(|e| Error(format!("{}: {e}", p.display())))?
            }
        };
        self.page(path, &s.record, doc, name)
    }

    /// A source's output in the profile `name`: the content meant for it,
    /// its links to other sources made links to their pages, links to its
    /// other outputs.
    fn page(&self, path: &str, record: &Record, mut doc: Document, name: &str) -> Result<Vec<u8>> {
        profile::for_profile(&mut doc, name);
        struct Links<'a>(&'a Site, &'a str, &'a str);
        impl panir::VisitMut for Links<'_> {
            fn visit_inline(&mut self, x: &mut Inline) {
                if let Inline::Link(l) = x
                    && let Some((target, fragment)) = local_page(self.1, &l.target.url)
                    && let Some(t) = self.0.index.sources.get(&target)
                {
                    l.target.url = format!("{}{fragment}", relative(self.2, &t.record.url)).into();
                }
                panir::walk_inline(self, x);
            }
        }
        panir::VisitMut::visit_pandoc(&mut Links(self, path, &record.url), &mut doc);
        // a post's tags, linking to their pages
        if record.listed {
            let tag = |t: &String| {
                let m = [
                    ("name", t.clone()),
                    ("href", relative(&record.url, &format!("tags/{t}/"))),
                ];
                MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), meta(&v))).collect())
            };
            let tags = record.tags.iter().filter(|t| segment(t)).map(tag).collect();
            doc.meta.insert("tag-links".into(), MetaValue::MetaList(tags));
        }
        let outputs = self.outputs(record);
        let link = |(_, p): &(&str, &Profile)| {
            let href = if p.file == "index.html" { "./" } else { &p.file };
            let m = [("href", meta(href)), ("label", meta(&p.label))];
            MetaValue::MetaMap(m.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        let others: Vec<_> = outputs.iter().filter(|o| o.0 != name).map(link).collect();
        if !others.is_empty() {
            doc.meta
                .insert("output-links".into(), MetaValue::MetaList(others));
        }
        let years = years(std::iter::once(record.date.as_str()));
        let profile = self
            .profiles
            .get(name)
            .ok_or_else(|| Error(format!("{name}: no such profile")))?;
        self.render(doc, &record.url, path, &years, profile)
    }

    /// Render a page at `url` in `profile` with the site's template;
    /// `{years}` in the footer is `years`.
    fn render(
        &self,
        mut doc: Document,
        url: &str,
        fallback_title: &str,
        years: &str,
        profile: &Profile,
    ) -> Result<Vec<u8>> {
        let site = &self.config.site;
        let root = relative(url, "");
        doc.meta.insert("site-title".into(), meta(&site.title));
        if !doc.meta.contains_key("lang") {
            doc.meta.insert("lang".into(), meta(&site.lang));
        }
        if !doc.meta.contains_key("title") && !doc.meta.contains_key("pagetitle") {
            doc.meta.insert("pagetitle".into(), meta(fallback_title));
        }
        if !profile.css.is_empty() {
            let css = profile.css.iter().map(|c| meta(c)).collect();
            doc.meta.insert("css".into(), MetaValue::MetaList(css));
        }
        let nav: Vec<_> = self.config.nav.iter().map(|n| nav(n, &root)).collect();
        if !nav.is_empty() {
            doc.meta.insert("nav".into(), MetaValue::MetaList(nav));
        }
        let mut variables = BTreeMap::from([
            ("root".to_string(), root),
            ("footer".to_string(), site.footer.replace("{years}", years)),
            ("header-includes".to_string(), site.header_includes.clone()),
        ]);
        if !self.config.mathjax.is_empty() {
            variables.insert("mathjax-config".into(), MATHJAX.into());
        }
        if site.feed {
            variables.insert("feed".into(), "true".into());
        }
        variables.retain(|_, v| !v.is_empty());
        let writer = Writer {
            format: profile.writer.clone(),
            template: profile.template.clone(),
            variables,
            filters: profile.filters.clone(),
        };
        self.engine.write(&doc, &writer, self.trust)
    }

    /// The static files of the site's directory `dir`, copied to `to` in
    /// the output: a copy node each, keyed by the file's size and time.
    fn static_files(&self, dir: &str, to: &str) -> Result<Vec<(String, String, Job<'static>)>> {
        let from = confined(&self.root, &self.root.join(dir), self.trust)?;
        let to = to.trim_matches('/');
        let mut jobs = Vec::new();
        for f in walk(&self.root, &from, &self.skip, self.trust)? {
            let src = from.join(&f);
            let meta = fs::metadata(&src).map_err(io(&src))?;
            let k = key(&[
                src.as_os_str().as_encoded_bytes(),
                &meta.len().to_le_bytes(),
                &mtime(&meta).to_le_bytes(),
            ]);
            let out = match to {
                "" => f,
                _ => format!("{to}/{f}"),
            };
            jobs.push((out, k, Job::Copy(src)));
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
        let (Filter::Wasm(p) | Filter::Lua(p) | Filter::External(p)) = f;
        if let Err(why) = may_run(f, trust) {
            left_out.push(format!("{whose}: filter `{}`: {why}: skipped", p.display()));
            continue;
        }
        let f = match f {
            Filter::Wasm(_) | Filter::Lua(_) => {
                let real = confined(root, &root.join(p), trust)?;
                code.push(fs::read(&real).map_err(io(&real))?);
                match f {
                    Filter::Wasm(_) => Filter::Wasm(real),
                    _ => Filter::Lua(real),
                }
            }
            // a program by its name, on `PATH`, or by its path in the site
            Filter::External(_) if p.components().count() == 1 => f.clone(),
            Filter::External(_) => Filter::External(root.join(p)),
        };
        code.push(format!("{f:?}").into_bytes());
        run.push(f);
    }
    Ok(run)
}

/// What a render, copy and write node does.
enum Job<'a> {
    /// A source's output, in a profile.
    Page(&'a str, &'a str),
    /// A derived output, at its URL.
    Derived(String, Derived),
    /// A static file, from there.
    Copy(PathBuf),
}

fn meta(s: &str) -> MetaValue {
    MetaValue::MetaString(s.into())
}

/// A link of the navigation bar for a page at `root` from the site's.
fn nav(item: &config::NavItem, root: &str) -> MetaValue {
    let href = match item.href.contains(':') || item.href.starts_with(['/', '#']) {
        true => item.href.clone(),
        false => format!("{root}{}", item.href),
    };
    let mut m = BTreeMap::from([("text".into(), meta(&item.text)), ("href".into(), meta(&href))]);
    if !item.menu.is_empty() {
        let menu = item.menu.iter().map(|i| nav(i, root)).collect();
        m.insert("menu".into(), MetaValue::MetaList(menu));
    }
    MetaValue::MetaMap(m)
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
