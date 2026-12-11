//! The engine: what reads a source into a document and writes a document
//! into an output. A trait, so that the core does not name pandoc's binding;
//! [`Libpandoc`] (pandoc in this process) and, with the `webview` feature,
//! [`crate::webview::WebView`] (pandoc in a page, libpandoc.wasm).

use std::collections::BTreeMap;
#[cfg(feature = "libpandoc")]
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(feature = "libpandoc")]
use libpandoc::wasm::WasmFilter;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::{EmailObfuscation, PdfEngine};
use crate::{Error, Result};

/// A document: pandoc's AST.
pub type Document = panir::Pandoc;

/// Whether the site directory is trusted (DESIGN, "Trust"). Given by the
/// caller: nothing in a site can grant it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Untrusted,
    Trusted,
}

/// A program para.site may start, of one of two classes (DESIGN, "Trust").
/// Both are declared dependencies (`pixi.toml`), trusted as programs; they
/// differ in what the site can make them do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// A tool para.site itself chooses and feeds one file it has already
    /// confined, by its resolved path, in an empty working directory
    /// (pdf2svg): run for untrusted sites too.
    Tool,
    /// A program the site names (an external filter), or one whose input
    /// can make it read other files or run commands (LaTeX; Typst until
    /// shown otherwise): trusted sites only.
    Steered,
}

/// Where the programs a build starts are found, and what they are given
/// (DESIGN, "Trust": programs): the builder's choice
/// ([`Options::programs`](crate::Options), as `--config` and `-o` are),
/// never read from the site. Used for every program a build starts: the
/// external filters, pdf2svg and the PDF engines. The default is the
/// process's own `PATH` and environment, as `para` runs inside `pixi run`.
/// Per site: two sites opened in one process may each have their own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Programs {
    /// Directories searched first, in order, for a program named without
    /// a `/` (`pandoc-crossref`, `pdf2svg`), then the process's `PATH`; and
    /// put first on the `PATH` each program is given, so that what it
    /// starts in turn (a script's `#!/usr/bin/env python3`, a filter
    /// running `pandoc`) is found there too.
    pub path: Vec<PathBuf>,
    /// Variables set for every program the build starts (an environment's
    /// `CONDA_PREFIX`), over the process's own.
    pub env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
}

impl Programs {
    /// The command that starts `program` (a name without `/` found in
    /// [`Programs::path`] first, else as given), with this environment.
    pub fn command(&self, program: &Path) -> std::process::Command {
        let found = (program.components().count() == 1)
            .then(|| self.path.iter().find_map(|d| executable(&d.join(program))))
            .flatten();
        let mut c = std::process::Command::new(found.as_deref().unwrap_or(program));
        c.envs(self.env.iter().map(|(k, v)| (k, v)));
        if !self.path.is_empty() {
            let base = (self.env.iter().rev().find(|(k, _)| k == "PATH"))
                .map(|(_, v)| v.clone())
                .or_else(|| std::env::var_os("PATH"))
                .unwrap_or_default();
            let dirs = self.path.iter().cloned().chain(std::env::split_paths(&base));
            if let Ok(joined) = std::env::join_paths(dirs) {
                c.env("PATH", joined);
            }
        }
        c
    }
}

/// `p` if it is a program that can be started (a file; on Unix, one with
/// an execute bit; on Windows, also with `.exe`, `.cmd` or `.bat` added).
fn executable(p: &Path) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let m = std::fs::metadata(p).ok()?;
        (m.is_file() && m.permissions().mode() & 0o111 != 0).then(|| p.to_path_buf())
    }
    #[cfg(not(unix))]
    {
        ["", "exe", "cmd", "bat"].iter().find_map(|ext| {
            let q = if ext.is_empty() {
                p.to_path_buf()
            } else {
                p.with_extension(ext)
            };
            q.is_file().then_some(q)
        })
    }
}

/// Whether this build may start a program of the class `p`, and if not,
/// why: the one place that decides, for an untrusted site and for a build
/// without the `subprocess` feature (which runs none).
pub fn programs(p: Program, trust: Trust) -> Result<(), &'static str> {
    match (cfg!(feature = "subprocess"), p, trust) {
        (false, _, _) => Err("this build cannot run programs"),
        (true, Program::Steered, Trust::Untrusted) => Err("an untrusted site cannot run programs"),
        (true, _, _) => Ok(()),
    }
}

/// Whether this build may run the site's filter `f`, and if not, why: the
/// one place that decides which of a site's code runs (DESIGN, "Trust").
pub fn may_run(f: &Filter, trust: Trust) -> Result<(), &'static str> {
    match f {
        Filter::Wasm(_) => Ok(()),
        Filter::Lua(_) | Filter::Quarto(_) if trust == Trust::Trusted => Ok(()),
        Filter::Lua(_) | Filter::Quarto(_) => Err("an untrusted site's Lua filters are not run"),
        Filter::External(..) => programs(Program::Steered, trust),
    }
}

/// A filter of the site's (DESIGN, "Filters"), as the config names it
/// (`{ wasm = "f.wasm" }`): a path from the site's root.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "FilterEntry")]
pub enum Filter {
    /// A wasm filter (a WASI command), given no directory: run untrusted
    /// too.
    Wasm(PathBuf),
    /// A Lua filter, run by pandoc: trusted sites only.
    Lua(PathBuf),
    /// A Lua filter written for Quarto (`{ quarto = "f.lua" }`), run
    /// behind the shim of Quarto's API its filters use, as a filter a
    /// page names is: trusted sites only.
    Quarto(PathBuf),
    /// A program reading and writing pandoc's JSON (a name without `/` is
    /// found on `PATH`), run in the directory its `cwd` says, else in the
    /// site's for the read's and a profile's filters and in the page's for
    /// a filter a page names: trusted sites only, and with the
    /// `subprocess` feature.
    External(PathBuf, Option<Cwd>),
}

/// Where an external filter runs: the site's directory or the page's
/// source's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cwd {
    Site,
    Page,
}

/// A filter as written in the config: one of its kinds, and for an
/// external one its `cwd`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilterEntry {
    wasm: Option<PathBuf>,
    lua: Option<PathBuf>,
    quarto: Option<PathBuf>,
    external: Option<PathBuf>,
    cwd: Option<Cwd>,
}

impl TryFrom<FilterEntry> for Filter {
    type Error = &'static str;
    fn try_from(e: FilterEntry) -> Result<Filter, Self::Error> {
        match (e.wasm, e.lua, e.quarto, e.external, e.cwd) {
            (Some(p), None, None, None, None) => Ok(Filter::Wasm(p)),
            (None, Some(p), None, None, None) => Ok(Filter::Lua(p)),
            (None, None, Some(p), None, None) => Ok(Filter::Quarto(p)),
            (None, None, None, Some(p), cwd) => Ok(Filter::External(p, cwd)),
            _ => {
                Err("a filter is one of `wasm`, `lua`, `quarto` or `external`; `cwd` is an external filter's")
            }
        }
    }
}

/// How a source is read.
#[derive(Clone, Debug)]
pub struct Reader {
    /// pandoc's input format.
    pub format: String,
    /// Run on the document read, in order.
    pub filters: Vec<Filter>,
    /// pandoc's `--default-image-extension` and `--ipynb-output`.
    pub default_image_extension: Option<String>,
    pub ipynb_output: Option<String>,
    /// The include step (panclude), first, reading inside these roots (the
    /// first the site, from which an `include` starting with `/` is read);
    /// and the source's directory, from which another is read.
    pub include: Option<(Vec<PathBuf>, PathBuf)>,
    /// The source's directory, where an external filter with `cwd =
    /// "page"` runs (none: the site's).
    pub dir: Option<PathBuf>,
    /// The source, as its metadata's `para-input-file` (the Lua shim's
    /// `quarto.doc.input_file`).
    pub input: Option<PathBuf>,
    /// pandoc's `--metadata-file`: its keys under the document's own.
    pub metadata_file: Option<PathBuf>,
}

impl Reader {
    /// `format`, alone: no filter, no option.
    pub fn plain(format: &str) -> Reader {
        Reader {
            format: format.into(),
            filters: vec![],
            default_image_extension: None,
            ipynb_output: None,
            include: None,
            dir: None,
            input: None,
            metadata_file: None,
        }
    }
}

/// How a document is written.
#[derive(Clone, Debug)]
pub struct Writer {
    /// pandoc's output format.
    pub format: String,
    /// pandoc's template, a file (none: pandoc's own).
    pub template: Option<PathBuf>,
    /// The template's variables.
    pub variables: BTreeMap<String, String>,
    /// The filters the page names (Quarto's), run first, by default in
    /// `dir`.
    pub page_filters: Vec<Filter>,
    /// Then the profile's, by default in the site's directory (the Python
    /// generator's).
    pub filters: Vec<Filter>,
    /// A table of contents, this deep (pandoc's `--toc-depth`).
    pub toc: Option<u8>,
    /// citeproc runs after the filters, with these bibliographies and
    /// this style.
    pub bibliography: Vec<PathBuf>,
    pub csl: Option<PathBuf>,
    pub email_obfuscation: EmailObfuscation,
    /// pandoc's `--number-sections` and `--top-level-division`.
    pub number_sections: bool,
    pub top_level_division: Option<String>,
    /// pandoc's `--slide-level` (a deck's headings: which make slides).
    pub slide_level: Option<u8>,
    /// The page's source's directory: where its own external filters run
    /// by default (Quarto's), and those with `cwd = "page"`.
    pub dir: Option<PathBuf>,
    /// A transform after the filters, before citeproc: the theme's own,
    /// as Quarto's processing follows the user's filters.
    pub post: Option<fn(&mut Document)>,
}

pub trait Engine: Send + Sync {
    fn read(&self, source: &[u8], from: &Reader, trust: Trust) -> Result<Document>;
    fn write(&self, doc: &Document, to: &Writer, trust: Trust) -> Result<Vec<u8>>;
    /// What the outputs depend on besides the inputs (pandoc's version): a
    /// new one rebuilds everything.
    fn version(&self) -> String;
}

/// What makes a site's engine when it is opened (`Options::engine`): given
/// the directories pandoc may read in an untrusted site (the site first,
/// then the theme) and every filter the site names (those that may run).
#[derive(Clone)]
pub struct MakeEngine(pub Arc<MakeEngineFn>);

/// [`MakeEngine`]'s function.
pub type MakeEngineFn = dyn Fn(Vec<PathBuf>, &[&Filter]) -> Result<Box<dyn Engine>> + Send + Sync;

impl std::fmt::Debug for MakeEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MakeEngine")
    }
}

/// pandoc in this process, through libpandoc-rs. Untrusted, every call runs
/// in libpandoc's directory sandbox (pandoc whole in libpandoc.wasm), which
/// sees only `dirs`, read-only: the site and the theme.
#[cfg(feature = "libpandoc")]
pub struct Libpandoc {
    /// The site (where external filters run), then the theme.
    dirs: Vec<PathBuf>,
    /// The wasm filters, compiled once.
    wasm: HashMap<PathBuf, WasmFilter>,
    /// Where the external filters are found, and what they are given.
    programs: Programs,
}

#[cfg(feature = "libpandoc")]
impl Libpandoc {
    /// pandoc seeing `dirs` (the site first) when untrusted, with the wasm
    /// filters among `filters` compiled, and the external ones started as
    /// `programs` says.
    pub fn new<'a>(
        dirs: Vec<PathBuf>,
        filters: impl Iterator<Item = &'a Filter>,
        programs: Programs,
    ) -> Result<Self> {
        let mut wasm = HashMap::new();
        for f in filters {
            if let Filter::Wasm(p) = f
                && !wasm.contains_key(p)
            {
                let w = WasmFilter::from_file(p).map_err(|e| Error(e.to_string()))?;
                wasm.insert(p.clone(), w.no_files().no_env());
            }
        }
        Ok(Libpandoc { dirs, wasm, programs })
    }

    /// Every pandoc call passes here, so the trust mode holds by
    /// construction. `filters` have passed [`may_run`].
    /// Each external filter runs in the site's directory or in `page`, as
    /// its `cwd` says, else as given with it; `post` after the filters.
    #[allow(clippy::too_many_arguments)]
    fn pandoc<'a>(
        &self,
        mut options: Value,
        input: &[u8],
        mut run: Vec<libpandoc::Filter<'a>>,
        filters: impl Iterator<Item = (&'a Filter, Cwd)>,
        page: Option<&Path>,
        post: Option<fn(&mut Document)>,
        trust: Trust,
    ) -> Result<Vec<u8>> {
        if trust == Trust::Untrusted {
            options["sandbox"] = json!({ "read": self.dirs });
        }
        let site = self.dirs[0].as_path();
        for (f, default) in filters {
            run.push(match f {
                Filter::Wasm(p) => libpandoc::Filter::Wasm(self.wasm[p].clone()),
                // (a Quarto filter is its shim, a Lua filter, by now)
                Filter::Lua(p) | Filter::Quarto(p) => libpandoc::Filter::lua(&p.to_string_lossy()),
                Filter::External(p, cwd) => match cwd.unwrap_or(default) {
                    Cwd::Page => external(p, page.unwrap_or(site), &self.programs)?,
                    Cwd::Site => external(p, site, &self.programs)?,
                },
            });
        }
        if let Some(f) = post {
            run.push(libpandoc::Filter::func(move |doc, _| {
                f(doc);
                Ok(())
            }));
        }
        if options.get("bibliography").is_some() {
            run.push(libpandoc::Filter::citeproc());
        }
        Ok(libpandoc::convert_with(&options, Some(input), run)?.bytes)
    }
}

/// A JSON filter: the program, run in `dir` (pandoc would run it in the
/// working directory, which a library does not choose), given the
/// document on its standard input and the output format as its argument;
/// found and given its environment as `programs` says.
#[cfg(all(feature = "subprocess", feature = "libpandoc"))]
fn external<'a>(program: &Path, dir: &Path, programs: &Programs) -> Result<libpandoc::Filter<'a>> {
    use std::io::Write as _;
    use std::process::Stdio;
    let (program, dir, programs) = (program.to_path_buf(), dir.to_path_buf(), programs.clone());
    Ok(libpandoc::Filter::raw(move |json, conversion| {
        let name = program.display();
        let mut child = programs
            .command(&program)
            .arg(conversion.format.as_deref().unwrap_or_default())
            .current_dir(&dir)
            .env("PANDOC_VERSION", libpandoc::pandoc_version()?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{name}: {e}"))?;
        let mut stdin = child.stdin.take().expect("piped");
        let json = json.to_vec();
        let feed = std::thread::spawn(move || stdin.write_all(&json));
        let out = child.wait_with_output().map_err(|e| format!("{name}: {e}"))?;
        if !out.status.success() {
            return Err(format!("{name}: {}", out.status).into());
        }
        feed.join()
            .expect("no panic")
            .map_err(|e| format!("{name}: {e}"))?;
        Ok(out.stdout)
    }))
}

#[cfg(all(not(feature = "subprocess"), feature = "libpandoc"))]
fn external<'a>(_: &Path, _: &Path, _: &Programs) -> Result<libpandoc::Filter<'a>> {
    Err(Error(
        programs(Program::Steered, Trust::Trusted).unwrap_err().into(),
    ))
}

/// A PDF as SVG, by pdf2svg (a [`Program::Tool`]): what a page shows of a
/// PDF image, as browsers show no PDF in `<img>`. `pdf` is a file para.site
/// wrote (the bytes of a confined file of the site's), given by its
/// resolved path; pdf2svg runs in `empty`, an empty directory, found and
/// given its environment as `programs` says.
#[cfg(feature = "subprocess")]
pub(crate) fn pdf2svg(pdf: &Path, svg: &Path, empty: &Path, programs: &Programs) -> Result<()> {
    let pdf = pdf.canonicalize().map_err(crate::files::io(pdf))?;
    let out = programs
        .command(Path::new("pdf2svg"))
        .arg(&pdf)
        .arg(svg)
        .current_dir(empty)
        .output()
        .map_err(|e| Error(format!("pdf2svg: {e}")))?;
    match out.status.success() {
        true => Ok(()),
        false => Err(Error(format!("pdf2svg {}: {}", pdf.display(), out.status))),
    }
}

#[cfg(not(feature = "subprocess"))]
pub(crate) fn pdf2svg(_: &Path, _: &Path, _: &Path, _: &Programs) -> Result<()> {
    Err(Error(programs(Program::Tool, Trust::Trusted).unwrap_err().into()))
}

/// A PDF typeset by `engine` from `source` (pandoc's LaTeX, or its Typst
/// for Typst), in `dir`, a scratch directory holding that file alone
/// (made and removed here): a [`Program::Steered`] (LaTeX's `\input`,
/// `\write18`; Typst's reads). LaTeX runs again while its log asks
/// (cross-references, contents), three times at most, as pandoc does.
#[cfg(feature = "subprocess")]
pub(crate) fn typeset(
    source: &[u8],
    engine: PdfEngine,
    opts: &[String],
    pictures: &[(PathBuf, String)],
    dir: &Path,
    programs: &Programs,
) -> Result<Vec<u8>> {
    let io = crate::files::io;
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(io(dir))?;
    let (name, input) = match engine {
        PdfEngine::Lualatex => ("lualatex", "doc.tex"),
        PdfEngine::Xelatex => ("xelatex", "doc.tex"),
        PdfEngine::Pdflatex => ("pdflatex", "doc.tex"),
        PdfEngine::Typst => ("typst", "doc.typ"),
    };
    std::fs::write(dir.join(input), source).map_err(io(dir))?;
    // the pictures it names, at their places in the output
    for (from, to) in pictures {
        let to = dir.join(to);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        std::fs::copy(from, &to).map_err(io(from))?;
    }
    for _ in 0..3 {
        let mut c = programs.command(Path::new(name));
        match engine {
            PdfEngine::Typst => c.args(["compile"]).args(opts).args([input, "doc.pdf"]),
            _ => c
                .args(["-interaction=nonstopmode", "-halt-on-error"])
                .args(opts)
                .arg(input),
        };
        let out = c
            .current_dir(dir)
            .output()
            .map_err(|e| Error(format!("{name}: {e}")))?;
        let log = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        if !out.status.success() {
            let tail: Vec<&str> = log.lines().rev().take(15).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            return Err(Error(format!("{name}: {}\n{}", out.status, tail.join("\n"))));
        }
        if engine == PdfEngine::Typst || !log.contains("Rerun") {
            break;
        }
    }
    let pdf = std::fs::read(dir.join("doc.pdf")).map_err(io(dir));
    let _ = std::fs::remove_dir_all(dir);
    pdf
}

#[cfg(not(feature = "subprocess"))]
pub(crate) fn typeset(
    _: &[u8],
    _: PdfEngine,
    _: &[String],
    _: &[(PathBuf, String)],
    _: &Path,
    _: &Programs,
) -> Result<Vec<u8>> {
    Err(Error(
        programs(Program::Steered, Trust::Trusted).unwrap_err().into(),
    ))
}

/// pandoc's options for reading as `from` says, to pandoc's JSON (the
/// filters apart): the same for every engine.
pub(crate) fn read_options(from: &Reader) -> Value {
    let mut options = json!({"from": from.format, "to": "json"});
    if let Some(e) = &from.default_image_extension {
        options["default-image-extension"] = json!(e);
    }
    if let Some(o) = &from.ipynb_output {
        // (pandoc's options as JSON name it by its constructor)
        let (first, rest) = o.split_at(o.len().min(1));
        options["ipynb-output"] = json!(format!("IpynbOutput{}{rest}", first.to_uppercase()));
    }
    if let Some(f) = &from.metadata_file {
        options["metadata-files"] = json!([f]);
    }
    if let Some(i) = &from.input {
        options["metadata"] = json!({ "para-input-file": i });
    }
    options
}

/// pandoc's options for writing as `to` says (the filters and `post`
/// apart): the same for every engine.
pub(crate) fn write_options(to: &Writer) -> Value {
    let mut options = json!({
        "from": "json",
        "to": to.format,
        "standalone": true,
        "wrap": "none",
        // TeX in the page, typeset by MathJax (DESIGN, "Maths")
        "html-math-method": {"method": "mathjax"},
        "variables": to.variables,
        "number-sections": to.number_sections,
    });
    if let Some(t) = &to.template {
        options["template"] = json!(t);
    }
    if let Some(d) = &to.top_level_division {
        options["top-level-division"] = json!(d);
    }
    if let Some(l) = to.slide_level {
        options["slide-level"] = json!(l);
    }
    if !to.bibliography.is_empty() {
        options["bibliography"] = json!(to.bibliography);
    }
    if let Some(c) = &to.csl {
        options["csl"] = json!(c);
    }
    options["email-obfuscation"] = json!(match to.email_obfuscation {
        EmailObfuscation::None => "none",
        EmailObfuscation::References => "references",
        EmailObfuscation::Javascript => "javascript",
    });
    if let Some(depth) = to.toc {
        options["table-of-contents"] = json!(true);
        options["toc-depth"] = json!(depth);
    }
    options
}

#[cfg(feature = "libpandoc")]
impl Engine for Libpandoc {
    fn read(&self, source: &[u8], from: &Reader, trust: Trust) -> Result<Document> {
        let options = read_options(from);
        let mut first = Vec::new();
        if let Some((roots, dir)) = &from.include {
            first.push(libpandoc::Filter::func(move |doc, _| {
                crate::quarto::includes(doc, dir, &roots[0]);
                Ok(())
            }));
            let names = roots.iter().map(|r| r.to_string_lossy().into_owned());
            first.push(libpandoc::Filter::panclude_roots(names));
            first.push(libpandoc::Filter::func(move |doc, _| {
                crate::quarto::unwrap(doc, dir, &roots[0]);
                Ok(())
            }));
        }
        let filters = from.filters.iter().map(|f| (f, Cwd::Site));
        let json = self.pandoc(options, source, first, filters, from.dir.as_deref(), None, trust)?;
        panir::from_slice(&json).map_err(|e| Error(e.to_string()))
    }

    fn write(&self, doc: &Document, to: &Writer, trust: Trust) -> Result<Vec<u8>> {
        let options = write_options(to);
        // With no filter before it, `post` runs here, on the document before
        // it goes in, not as a filter inside the call: the same document,
        // without pandoc writing it out and reading it back (on 1.4 MB of
        // JSON, 0.16 s of a 0.73 s call in the sandbox, 0.06 s natively).
        let (post, input) = match to.post {
            Some(f) if to.page_filters.is_empty() && to.filters.is_empty() => {
                let mut doc = doc.clone();
                f(&mut doc);
                (None, panir::to_string(&doc))
            }
            post => (post, panir::to_string(doc)),
        };
        let filters =
            (to.page_filters.iter().map(|f| (f, Cwd::Page))).chain(to.filters.iter().map(|f| (f, Cwd::Site)));
        self.pandoc(
            options,
            input.as_bytes(),
            vec![],
            filters,
            to.dir.as_deref(),
            post,
            trust,
        )
    }

    fn version(&self) -> String {
        libpandoc::pandoc_version().unwrap_or_default()
    }
}

#[cfg(all(test, feature = "libpandoc"))]
mod tests {
    use super::*;

    fn writer(filters: Vec<Filter>) -> Writer {
        Writer {
            format: "html5".into(),
            template: None,
            variables: BTreeMap::new(),
            page_filters: vec![],
            filters,
            toc: None,
            bibliography: vec![],
            csl: None,
            email_obfuscation: Default::default(),
            number_sections: false,
            top_level_division: None,
            slide_level: None,
            dir: None,
            post: Some(|doc| doc.blocks.push(panir::Block::HorizontalRule)),
        }
    }

    /// `post` run before the call (no filter) or inside it (after a
    /// filter): the same page.
    #[test]
    fn post_before_the_call_is_post_inside_it() {
        let dir = tempfile::tempdir().unwrap();
        let lua = dir.path().join("identity.lua");
        std::fs::write(&lua, "return {}\n").unwrap();
        let engine = Libpandoc::new(
            vec![dir.path().to_path_buf()],
            std::iter::empty(),
            Programs::default(),
        )
        .unwrap();
        let doc = engine
            .read(b"*hello*", &Reader::plain("markdown"), Trust::Trusted)
            .unwrap();
        let inside = engine
            .write(&doc, &writer(vec![Filter::Lua(lua)]), Trust::Trusted)
            .unwrap();
        assert!(String::from_utf8_lossy(&inside).contains("<hr />"));
        for trust in [Trust::Trusted, Trust::Untrusted] {
            assert_eq!(engine.write(&doc, &writer(vec![]), trust).unwrap(), inside);
        }
        assert_eq!(doc.blocks.len(), 1, "the caller's document is left as it was");
    }
}
