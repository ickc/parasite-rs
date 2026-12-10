//! `parasite.toml`: typed, and a field it does not know is an error.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

pub use crate::engine::{Cwd, Filter};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Config {
    #[serde(default)]
    pub site: SiteConfig,
    /// Where the sources are; none: every Markdown file of the site, as
    /// pages, at the URL its path gives.
    #[serde(default)]
    pub collections: Vec<Collection>,
    /// The navigation bar, on every page.
    #[serde(default)]
    pub nav: Vec<NavItem>,
    /// The sidebar, a tree (a section is an entry with a `menu`), on every
    /// page of the `para` theme, written once (`assets/sidebar.html`) and
    /// fetched by the page; its pages in order give each named page its
    /// previous and next (`[site] page-navigation`).
    #[serde(default)]
    pub sidebar: Vec<NavItem>,
    /// Sidebars each shown on the pages it names (Quarto's several, by
    /// id): a page shows the first naming it, else `sidebar`.
    #[serde(default)]
    pub sidebars: Vec<Sidebar>,
    /// Directories copied to the output as they are: the site's directory
    /// → the output's (`""`: its root).
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// Directories whose files are copied by reference, those the pages
    /// name: the site's directory → the output's.
    #[serde(default)]
    pub media: BTreeMap<String, String>,
    /// How every source is read.
    #[serde(default)]
    pub read: Read,
    /// MathJax's config (`window.MathJax`), as a table: written to
    /// `assets/js/mathjax-config.js`, loaded before MathJax. Its
    /// `macros-file`, a JSON file of the site's, is merged into `tex.macros`.
    #[serde(default)]
    pub mathjax: toml::Table,
    /// The outputs a source may have, by name; `html` is there unless
    /// the site sets it.
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
    /// The post graph (paragraphic's): `graph.json`, `graph/`, and a local
    /// graph on every page.
    pub graph: Option<Graph>,
    /// Search (Pagefind's): its index in `pagefind/`, its page, and a form
    /// in every page's header.
    pub search: Option<Search>,
    /// The site's other languages, by tag (`zh-Hans`): a source `x.LANG.md`
    /// is `x.md`'s version in it, and the site's values in it.
    #[serde(default)]
    pub translations: BTreeMap<String, Translation>,
    /// The filters a page may name (its metadata's `filters`, Quarto's),
    /// by the name it gives: run at its render, before the profile's, in
    /// the order it names them (DESIGN, "Filters").
    #[serde(default)]
    pub filters: BTreeMap<String, Filter>,
    /// The pandoc templates (HTML) that show a listing naming a `template`
    /// (Quarto's EJS file, as its page writes it), from the site's root
    /// (outside it, trusted only): given the listing's `items`, each a map
    /// of a page's front matter and its `path` (DESIGN, "Listings").
    #[serde(default)]
    pub listing_templates: BTreeMap<String, PathBuf>,
}

/// The repository a site's pages are from: links to each page's source
/// (Quarto's `repo-actions`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Repo {
    /// `https://github.com/o/r`.
    pub url: String,
    /// The site's directory in it (`docs`; default its root).
    #[serde(default)]
    pub subdir: String,
    #[serde(default = "branch")]
    pub branch: String,
    /// `source` (view it), `edit`, `issue` (report one), in this order.
    pub actions: Vec<RepoAction>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoAction {
    Source,
    Edit,
    Issue,
}

/// One of the site's other languages.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Translation {
    /// An OpenCC conversion (`hk2s`) making a page's version in this
    /// language from the page, when none is written (the `opencc`
    /// feature).
    pub convert: Option<String>,
    /// The language of the pages converted (default: the site's).
    pub from: Option<String>,
    /// The site's title on its pages in this language (default: the
    /// site's, converted if made by conversion).
    pub title: Option<String>,
    /// The navigation bar on its pages (default: the site's, converted if
    /// made by conversion).
    #[serde(default)]
    pub nav: Vec<NavItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Graph {
    /// The graph's page: a URL para.site writes its own at (`graph/`, the
    /// default; `graph.html`), a source of the site's (`graph.md`), the
    /// viewer placed after its content, or `""`: none.
    #[serde(default = "graph_page")]
    pub page: String,
    /// `0`: the posts are the nodes, coloured by their tags; `n`: every
    /// page, coloured by its directory, `n` deep.
    #[serde(default)]
    pub directories: usize,
    /// How many tags the viewer colours at first.
    #[serde(default = "colours")]
    pub colours: usize,
    /// Tags never coloured (they say what form a post takes).
    #[serde(default)]
    pub uncoloured: Vec<String>,
    /// Every page a node, coloured by the front matter's list of that
    /// name: `"categories"` (Quarto's, as paragraphic's quarto preset made
    /// them), `"keywords"` (pandoc's: a book's topics).
    pub categories: Option<String>,
    /// The front matter's field a node is called by (`"pagetitle"`:
    /// titles holding maths, given again as Unicode, as paragraphic's
    /// selector can read them); default its title.
    pub title: Option<String>,
    /// Pages never nodes, by their file in the output (`404.html`).
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Search {
    /// The search page: a directory's URL (`search/`) or a file's.
    #[serde(default = "search_page")]
    pub page: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Read {
    /// The Markdown reader, with extensions (default `markdown`).
    pub from: Option<String>,
    /// Filters run on every document as it is read, in order, for every
    /// profile.
    #[serde(default)]
    pub filters: Vec<Filter>,
    /// A bibliography from the site's root: citeproc runs at the render,
    /// after the read's filters and the profile's.
    pub bibliography: Option<PathBuf>,
    /// Its citation style (default: pandoc's, Chicago author-date).
    pub csl: Option<PathBuf>,
    /// pandoc's `--metadata-file`, from the site's root: its keys under
    /// each source's own (a project's metadata, Quarto's
    /// `_quarto.yml` keys; a change reads every source again).
    pub metadata_file: Option<PathBuf>,
    /// pandoc's `--default-image-extension`: for an image named without one.
    pub default_image_extension: Option<String>,
    /// The include step (panclude's `include`, and Quarto's `{{< include
    /// FILE >}}`) on every source, reading inside the site and these
    /// directories, from the site's root (outside it, trusted only).
    pub include_roots: Option<Vec<String>>,
    /// How notebooks (`.ipynb`) are read.
    #[serde(default)]
    pub ipynb: Ipynb,
}

/// How notebooks are read: as stored, nothing executed.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Ipynb {
    /// pandoc's reader, with extensions (default `ipynb+smart+footnotes`:
    /// the Markdown cells read with the two pandoc's Markdown has on).
    pub from: Option<String>,
    /// pandoc's `--ipynb-output` (`all`, `none`; default `best`, chosen
    /// as pandoc chooses for HTML).
    pub output: Option<String>,
    /// Keep the cells' Python code (pannb's `keep_inputs`; default: dropped,
    /// pannb's `main`).
    #[serde(default)]
    pub keep_inputs: bool,
    /// A displayed output (`display_data`) is read from its Markdown, HTML
    /// or LaTeX form too, as a result is (Quarto shows it so; pannb did
    /// not). Needs `output = "all"`, which keeps those forms.
    #[serde(default)]
    pub display: bool,
}

/// An output of a source: a writer, a template, typed options, filters,
/// and where it goes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Profile {
    /// pandoc's writer.
    #[serde(default = "writer")]
    pub writer: String,
    /// A file of the theme.
    #[serde(default = "template")]
    pub template: String,
    /// Its file in the page's directory (`index.html`: the page's URL);
    /// `{stem}.html`: the page is that file, beside its directory's place
    /// (`a/b.md` at `a/b.html`), in this profile alone.
    #[serde(default = "file")]
    pub file: String,
    /// What a link to it from the page's other outputs says (default: its
    /// name).
    pub label: Option<String>,
    /// Style sheets, as URLs (from the output's root unless absolute),
    /// after the theme's.
    #[serde(default)]
    pub css: Vec<String>,
    /// Filters run on its documents only, after the read's.
    #[serde(default)]
    pub filters: Vec<Filter>,
    /// Raw HTML at the end of the body.
    #[serde(default)]
    pub include_after: String,
    /// How `mailto:` links are written, pandoc's `--email-obfuscation`.
    #[serde(default)]
    pub email_obfuscation: EmailObfuscation,
    /// A page's `image` (its preview) at the top of its content, as
    /// bootblog4's posts showed it in the Python build (kcic.github.io).
    #[serde(default)]
    pub show_image: bool,
    /// For `writer = "pdf"`: the program that typesets it (a page's
    /// `pdf-engine` may choose another).
    #[serde(default)]
    pub engine: PdfEngine,
    /// pandoc's `--pdf-engine-opt`: arguments given to the engine
    /// (`--pdf-standard=a-2b` for Typst), after its own.
    #[serde(default)]
    pub pdf_engine_opts: Vec<String>,
    /// pandoc's `--metadata-file` for this profile's outputs alone, from
    /// the site's root: its keys under each page's own (a PDF's paper and
    /// fonts, which the site's pages do not want).
    pub metadata_file: Option<PathBuf>,
}

/// What makes a PDF: a TeX engine (from pandoc's LaTeX) or Typst (from
/// its Typst), each a steered program (DESIGN, "Trust").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PdfEngine {
    #[default]
    Lualatex,
    Xelatex,
    Pdflatex,
    Typst,
}

/// pandoc's methods of hiding an email address from harvesters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmailObfuscation {
    /// The link as written (pandoc's default).
    #[default]
    None,
    /// Its letters as character references.
    References,
    /// Written by an inline script (`<noscript>`: the address in words).
    Javascript,
}

impl Default for Profile {
    fn default() -> Self {
        toml::from_str("").expect("every field has a default")
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SiteConfig {
    /// The site's name, on every page.
    #[serde(default)]
    pub title: String,
    /// Where the site is served, for the feed and the sitemap.
    #[serde(default)]
    pub url: String,
    /// The feed's description.
    #[serde(default)]
    pub description: String,
    #[serde(default = "lang")]
    pub lang: String,
    /// Where the pages are written, from the site directory. Untrusted:
    /// inside it and not through a symbolic link (DESIGN, "Trust").
    #[serde(default = "output")]
    pub output: PathBuf,
    /// A built-in theme, `para` or `bootblog4` (the default), or a
    /// directory of the site's own (its `page.html`, a pandoc template, and
    /// the partials it names; `./para` for one so named).
    pub theme: Option<PathBuf>,
    /// Raw HTML in every page's head.
    #[serde(default)]
    pub header_includes: String,
    /// Raw HTML at the foot of every page; `{years}` is a dated page's
    /// year, else the site's years (the first to the last of its pages'
    /// dates).
    #[serde(default)]
    pub footer: String,
    /// Raw HTML above the bar on every page, set apart as a warning
    /// (Quarto's announcement; the `para` theme).
    #[serde(default)]
    pub announcement: String,
    /// How many posts the front page, a tag's and a category's page, and
    /// the feed show: the newest.
    #[serde(default = "newest")]
    pub newest: usize,
    /// How many of the newest posts a listing's front page shows as cards,
    /// with their `image` (bootblog4's grid), before the rest.
    #[serde(default)]
    pub grid: usize,
    /// An RSS feed (`rss.xml`) of the newest posts; needs `url`.
    #[serde(default)]
    pub feed: bool,
    /// The feed's file, `rss.xml` unless named (where its readers already
    /// subscribe: a feed reader follows no page's redirect).
    #[serde(default = "rss")]
    pub feed_file: String,
    /// A sitemap (`sitemap.xml`, the index of a piece a year) and a
    /// `robots.txt` naming it; needs `url`.
    #[serde(default)]
    pub sitemap: bool,
    /// The feed's copyright; `{years}` is the site's years.
    #[serde(default)]
    pub copyright: String,
    /// An image in the header instead of the title: a URL from the
    /// output's root.
    #[serde(default)]
    pub logo: String,
    /// An empty `.nojekyll` at the output's root, for GitHub Pages.
    #[serde(default)]
    pub nojekyll: bool,
    /// Open Graph's tags in each page's head (the `para` theme): its
    /// title, description (else the site's) and first image (with `url`).
    #[serde(default)]
    pub open_graph: bool,
    /// A table of contents on each page of the `para` theme unless it says
    /// `toc: false`; `false`: on none unless it says `toc: true`.
    #[serde(default = "yes")]
    pub toc: bool,
    /// How a page's dates (`YYYY-MM-DD…`) are shown, on it and in
    /// listings: dayjs's `YYYY`, `MMMM`, `MMM`, `MM`, `M`, `DD`, `D`
    /// (Quarto's `date-format`); none, as written.
    pub date_format: Option<String>,
    /// Links to each page's source in its repository.
    pub repo: Option<Repo>,
    /// Previous and next links on each page a sidebar names, in its order
    /// (Quarto's `page-navigation`; off: none, nor `rel="prev"`).
    #[serde(default)]
    pub page_navigation: bool,
}

impl Default for SiteConfig {
    fn default() -> Self {
        toml::from_str("").expect("every field has a default")
    }
}

/// A directory of sources.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Collection {
    /// From the site's root (`""`: the whole site).
    pub dir: String,
    /// Where its pages go in the output (`""`: the root): `posts/a/b.md`
    /// with `out = ""` is at `a/b/`.
    #[serde(default)]
    pub out: String,
    /// Its pages are posts: dated, and in the listings and the feed. A
    /// post's directory below `dir` is its category.
    #[serde(default)]
    pub listed: bool,
    /// The profiles of its sources that name none in their front matter
    /// (`format`).
    #[serde(default = "html")]
    pub profiles: Vec<String>,
    /// The extensions of its sources (`.md`, `.markdown`: Markdown;
    /// `.ipynb`: a notebook).
    #[serde(default = "md")]
    pub ext: Vec<String>,
    /// Files and directories left out, from `dir` (no globs).
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// A sidebar shown on the pages it names.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Sidebar {
    /// Its entries, as `sidebar`'s.
    #[serde(default)]
    pub contents: Vec<NavItem>,
    /// Instead of `contents`: a TOML file of the site's holding them (its
    /// `contents`, the same entries), from the site's root, read when the
    /// site is opened (a book's contents a script of the site writes).
    pub file: Option<PathBuf>,
}

/// A sidebar's file (`[[sidebars]] file`): its entries alone.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SidebarFile {
    pub contents: Vec<NavItem>,
}

/// A link of the navigation bar or the sidebar, or a menu (a section) of
/// them. In a menu, an entry without `href` is a header, and `---` a
/// separator; an `href` naming a source (`a.md`) is its page's, and
/// without `text` says its title.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct NavItem {
    #[serde(default)]
    pub text: String,
    /// From the site's root (`about/`; `""`: the front page), or a URL.
    pub href: Option<String>,
    #[serde(default)]
    pub menu: Vec<NavItem>,
    /// Instead of the rest: the pages under this directory (from the
    /// site's root, `""`: all), as Quarto's `auto` makes them (DESIGN,
    /// "The navigation").
    pub auto: Option<String>,
}

fn yes() -> bool {
    true
}

fn branch() -> String {
    "main".into()
}

fn html() -> Vec<String> {
    vec!["html".into()]
}

fn md() -> Vec<String> {
    vec![".md".into()]
}

fn writer() -> String {
    "html5".into()
}

fn template() -> String {
    "page.html".into()
}

fn file() -> String {
    "index.html".into()
}

fn output() -> PathBuf {
    "output".into()
}

fn lang() -> String {
    "en".into()
}

fn colours() -> usize {
    7
}

fn graph_page() -> String {
    "graph/".into()
}

fn search_page() -> String {
    "search/".into()
}

fn newest() -> usize {
    10
}

fn rss() -> String {
    "rss.xml".into()
}
