# parasite-rs: design

para.site is a static site generator on pandoc: the crate `parasite` (the
library) and the command `para`. pandoc runs in process through libpandoc
(libpandoc-rs), or, for a site that is not trusted, inside libpandoc's
WebAssembly build. It succeeds the Python generator (`ickc/parasite`): a
new core built from the bottom up, for which the Python generator is a
reference for what sites need, not for how it is done. Functional
equivalence with it on the sites it built is the aim; identical bytes are
not.

This document is the specification as it stands. The code and the tests
cite its sections by name (`DESIGN, "Trust"`).

## Goals

1. **A site is a graph.** Every output is a pure function of named inputs.
   A build runs the nodes whose inputs changed and nothing else.
2. **One source, many outputs.** A source is read once and written once per
   output profile (a page, a deck, a PDF).
3. **Valid XHTML5 by default.** Every HTML page para.site writes parses as
   XML. Raw HTML a user brings is theirs.
4. **One more page costs O(1)** in reads, pandoc calls and files written.
   The rules that keep it, and the honest exceptions, are in "The graph".
5. **A directory is trusted or it is not.** One distinction, made by the
   person building, outside the site ("Trust").
6. **Programs come in two classes, behind one feature.** A tool para.site
   chooses and feeds one file it has confined, or a program the site steers;
   everything that starts a process is behind the Cargo feature
   `subprocess` ("Trust").
7. **A library first.** `para` is a thin wrapper; an editor links the same
   library to build a site and to preview a page ("The library and the
   editor").

## Principles

- **pandoc first.** A typical pandoc user is not surprised. pandoc's own
  Markdown syntax, its option names, its Lua filter API and its template
  language are preferred to anything new; templates are pandoc's, with no
  second template language; what pandoc does by default, para.site does
  too, unless a site asks otherwise. Quarto's design and API are not
  copied. What remains of Quarto's in the code is listed in "Quarto
  compatibility", as compatibility to be removed or redesigned: an API
  that filters need belongs in pandoc or libpandoc, not here.
- **A site's source may be changed** rather than a foreign behaviour
  reproduced. When a site relies on a quirk of the tool that built it
  before, the site is edited (a link closed, an attribute renamed, a hook
  run as the site's own step), and para.site stays simple.
- **Small and maintainable first.** A feature arrives when a site needs
  it, in the simplest form that serves it. When a rule needs a paragraph of
  exceptions, the rule is wrong. What is not built is in "Later" with one
  line of why; what is not built by decision, in "Decisions".
- **Measured, not guessed.** Costs are stated as the tests count them
  (reads, renders, writes) and, where it matters, as measured time and
  memory on real sites.

## Trust

Stated first, because the rest is built on it.

**Trusted, always:** the `para` binary, libpandoc, and the programs the
person building installed. The programs para.site may start are its
**declared dependencies**, listed in the repository's `pixi.toml` (with
their hashes in `pixi.lock`): that file is where a builder verifies them,
and `pixi install` provides them (TeX, too big for it, is taken from the
system's `PATH`). Trusting a program is trusting what it is, not what a
site can make it do: that is the table's "programs" row.

**A site directory is untrusted unless the person building says
otherwise.** Its content, its config and its code are one thing: whoever
can write one can write the others.

| | untrusted (the default) | trusted |
|---|---|---|
| pandoc | libpandoc's directory sandbox (pandoc whole in libpandoc.wasm), seeing the site and the theme, read-only | in process |
| reads | inside the site directory only, links resolved | wherever the config says |
| the site's filters | wasm filters only (given no directory) | also Lua filters and external JSON filters |
| programs | a tool (para.site chooses it and feeds it one confined file: pdf2svg) runs; a steered program (one the site names, or one whose input can make it read other files or run commands: an external filter, LaTeX, Typst) does not, and what needs one is skipped with one warning | run |
| the site's own templates | read, in the sandbox: their partials are confined with them | read |
| a listing's template | read when inside the site, and given to pandoc in the sandbox (pandoc's template language: data, no code); one outside it is left out, the listing shown as a list, one warning | read |
| output | inside the site directory, not through a link; or where the builder says on the command line | where the config says, links followed |

- **How trust is given.** `para trust [DIR]` records the directory's
  resolved path in the builder's own config (`para/trusted` in the system's
  config directory, as the `dirs` crate finds it), outside any site; `para
  untrust` removes it. `para build --sandbox` builds as untrusted whatever
  the record says. Nothing in a site can grant itself trust. The library
  takes `Trust` as an argument: an editor has its own gate.
- **Untrusted means not run, not hardened.** There is no allow-list of
  pandoc options and no per-tool confinement. In an untrusted site the
  config can set only what para.site's typed config has a field for; there
  is no pass-through of pandoc's command line.
- **One function makes every pandoc call**, so the mode holds by
  construction.
- **The sandbox.** libpandoc offers two: pandoc's own `--sandbox`, and the
  directory sandbox (`"sandbox": {"read": [...]}`), its answer for
  documents you don't trust. pandoc's own does not confine a template's
  partials (a theme's `${ ../../x() }`, a partial that is a link leading
  out); the directory sandbox does: pandoc sees only the mounts
  (`a_theme_reads_only_inside_the_site`). So an untrusted site builds in
  the directory sandbox, the site and the theme mounted read-only and
  nothing writable (para.site writes the pages, not pandoc). Its cost:
  wasmtime compiles libpandoc.wasm once per machine (about 20 s, then
  cached), each process loads it in about 0.25 s, and a small page's
  conversion takes 2.5 ms against 1.8 ms natively, in parallel as
  natively.
- **para.site's own reads** in an untrusted site (sources, config, theme)
  follow a link only when it resolves inside the site; one leading out is
  left out (a source) or an error (the config, the theme).
- **An output directory that is a symbolic link** is part of the site
  directory: a trusted site's is followed, an untrusted site's refused
  unless the builder names the output on the command line. **Below the
  output's root**, an untrusted build follows no link, wherever the root
  is. Pages are written as a new file renamed into place, never through a
  link (`an_output_that_is_a_link`, `a_link_inside_the_output`).
- **Programs are one feature.** Everything that starts a process (external
  JSON filters, a PDF engine, pdf2svg) sits behind the Cargo feature
  `subprocess` of the `parasite` library: on for `para`, off for a
  restricted build (an editor on iOS). Without it none of that code is
  compiled, and a site that asks for such a step gets one warning and the
  rest is built: the same path as an untrusted directory. One place
  decides: `engine::programs(class, trust)` answers "may this build start a
  program of this class" (a `Program::Tool` whenever the build has
  `subprocess`, untrusted too, run by its resolved path in an empty working
  directory; a `Program::Steered` for a trusted site only), and
  `engine::may_run(filter, trust)` "may it run this filter" (wasm always,
  Lua trusted, external a steered program). `Site::open` asks them once and
  keeps only what may run, so nothing later decides again.
- **Where programs are found** (`Options::programs`, a `Programs`: `path`,
  directories searched first, and `env`, variables set). Every program a
  build starts (an external filter, pdf2svg, a PDF engine) is started
  through `Programs::command`: a name without `/` is looked for in `path`
  first, then on the process's `PATH`; `path` is put first on the `PATH`
  the program is given (so what it starts in turn, a script's
  `#!/usr/bin/env python3` or a filter running `pandoc`, is found there
  too), and `env` is set over the process's environment. It is the
  builder's choice, as `--config` and `-o` are, never read from the site,
  and per `Site`: two sites opened in one process (an editor's worker)
  each have their own, with no process-wide `PATH` changed. `para` passes
  none, so it finds programs on its own `PATH`, as inside `pixi run`. An
  editor passes a site's own environment (Panda: the pixi environment
  beside a trusted site, found by reading files). The library knows
  nothing of pixi. What `Programs` changes is not in the build's keys (as
  the `PATH` never was): a build after another environment rebuilds only
  what changed.
- **Search is not a program.** Pagefind is linked in as a Rust library: it
  reads no file of the site's and starts no process, so search is built
  untrusted and without `subprocess` too ("Search and the post graph"). It
  is a Cargo feature of its own, `search` (on by default); without it a
  site asking for search gets one warning.

## The graph

Nodes, each a pure function with a key (a hash of its inputs) and a value:

1. **source(path)** → the bytes' hash. Found by walking the site (the
   command) or told by the caller (an editor).
2. **read(source, reader settings)** → the document (pandoc JSON, through
   panir) and its **record**: URL(s), title, dates, tags, description, the
   local links and files it names. The record is small and serialisable.
3. **derive(records)** → what crosses documents: listings, tag pages,
   feeds, sitemap pieces, the post graph. From records only, never from
   documents.
4. **render(document, profile, site inputs)** → an output's bytes. The
   site inputs are the template, the bar (the navigation on every page) and
   the site's metadata, by hash.
5. **write(bytes, path)** → only when the bytes differ from what is there.

### Rules that keep it O(1)

- A page's render depends on its own document, its profile and the site
  inputs; on another page only through the **record fields it uses** (a
  link to a page needs that page's URL, nothing else). A change that leaves
  those fields alone stops there: a node whose value did not change does
  not wake its dependants (`a_change_stops_where_its_value_does`).
- **Listings are buckets anchored at the oldest page**, and a front page
  that shows the newest K. The buckets are **years**: a post's year, which
  no other post moves, so a backdated post changes its year's bucket alone.
  The archive is `archive/` and `archive/YYYY/`; a category's and a tag's
  page shows its newest K and links to its years (`tags/x/YYYY/`). The
  overview of the categories and of the tags (`categories/`, `tags/`) lists
  each term, linked to its page, and under it all its posts, newest first
  (date and title, as a year's page), so a reader reaches every post from
  one page: a post added to a term, or retitled, renders it again, one
  render whatever the site's size (its bytes are an exception below). Feeds
  carry the newest K. The sitemap's pieces are years too
  (`sitemap-YYYY.xml`, `sitemap-undated.xml`, which holds the front page
  the listings make; `404.html` is in none) behind `sitemap.xml`, which
  `robots.txt` names (`Sitemap:`) unless the site has its own among its
  static files.
- **Nothing stamped on a page comes from the clock.** One value comes from
  the whole site, its years (`{years}`: a dated page's year, else the
  first to the last year of the site's dates); it is one derived value, a
  key of each page showing it, so a post inside the range changes nothing
  that shows it, and a post in a new year renders those pages again
  (`the_site_years_are_one_value`).
- **What a directory fills in the navigation is fetched**, not written into
  every page: a sidebar, and a menu of the bar holding an `auto` entry, are
  each a file of their own ("The navigation").

### Keys

- **A read:** para.site's and pandoc's versions, the trust mode, the
  reader, the source's path and its bytes' hash; the reads' settings (the
  filters this build runs, a wasm or Lua filter by its bytes, a program by
  its name; citeproc's bibliography and style by their bytes;
  `metadata-file`'s bytes; the include roots; and every setting the read
  consults, `[read]` and `[read.ipynb]` whole, `[media]` and `[files]`).
  The index records the settings: when they differ, every source is read
  again (`a_read_setting_changed_reads_every_page`), as a source whose
  bytes did not change is not hashed again. Included files
  and folder metadata are a page's own inputs (their bytes in its key,
  their size and time in its cache entry).
- **The site inputs:** those versions and mode, the config's bytes, and
  every file of the theme (its partials among them).
- **A render:** the site inputs, the graph page's URL, the read key, the
  profile, the page's URL and its other profiles' URLs, and for each source
  it links to, that source's URL; what its listings show of each page they
  list; which sidebar it shows and its previous and next.
- A page's URL, category and whether it is a post come from its path and
  its collection, set again each build from the records (no read). A
  derived page is built from the records each build (O(N) in memory, no
  reads) and keyed by the site inputs, its URL and that document; a feed's
  or a sitemap piece's key is its bytes. A static file's copy is keyed by
  its path, size and modification time.
- **An output is skipped** when its key is unchanged and the file there is
  the one para.site left: the index records each written file's size and
  modification time, and a build compares them (one `stat` per output, no
  read). So a build into another directory (holding another generator's
  files, or an older build's), or a file put in place of one of para.site's,
  writes it again; recording the output directory instead would cover the
  first case only. An output no longer made is removed only while the file
  there is still the one para.site left: a file it did not write is never
  removed (`another_output_is_written_whole`). On the blog of 1,000 pages
  (2,051 outputs, 8 MB) a build with nothing changed takes 12.7 ms against
  12.3 ms before (the `stat` was made before too, as an existence test);
  reading and hashing every output instead would add 7 ms there, growing
  with the output's bytes.

### Costs, as the tests count them

In a blog of 10 and of 1,000 pages (one tag, one category, a feed, a
sitemap, the newest 5 shown, the post graph and search):

- one more post: 1 read, 12 renders, 12 writes (the post, the front page,
  the archive's year, the tag's page and year, the category's page and
  year, the overviews of the tags and of the categories, the feed, the
  sitemap's piece, `graph.json`), and the search step's few files
  (`one_more_post_costs_the_same`); naming a new image, one write more
  (`one_more_post_naming_an_image_costs_the_same`); in two profiles, one
  render and write more;
- an older post retitled (not among the newest K): 1 read, 7 renders, 7
  writes (the post, the three year pages listing it, the two overviews,
  `graph.json`);
- a post in a new year: `3y + 16` renders in a blog of `y` years
  (`the_site_years_are_one_value`);
- an included file changed: its page alone, 1, 1, 1
  (`an_included_file_is_a_dependency`);
- a page added to an `auto` sidebar: the page and the sidebar's file
  (1, 2, 2); with `page-navigation`, its two neighbours too (1, 4, 4)
  (`a_sidebar_is_a_file_of_its_own`);
- a page added under a fetched bar menu and a sidebar of the same
  directory: 1, 3, 3; with `page-navigation`, 1, 5, 5
  (`a_bar_menu_a_directory_fills_is_a_file_of_its_own`);
- a page a listing names, or a new value it shows: one render and write
  more per listing page (`listings_and_sidebars`).

A second build with nothing changed runs nothing
(`nothing_changed_runs_nothing`). A draft (`draft: true`) keeps its read
and record and makes no node. An unlisted page (`unlisted: true`) is built
at its URL and shown nowhere else: in no listing, feed, sitemap, search or
post graph (`a_blog`).

### Honest exceptions

- The command finds what changed by walking the tree and comparing size
  and modification time, and checks each output is the file it left: O(N)
  `stat`, no reads. An editor passes the changed path and skips the walk
  and the outputs' check.
- A change to a site input (the template, the config, the bar as the
  config writes it out) renders every page: it is a change to every page.
  An entry of the bar named by a page's title (an entry without `text`)
  renders every page when that title changes.
- Search sees the whole site. Pagefind has no incremental indexing, so
  when any page it indexes changed (its URL, read key, title, tags or
  category) it indexes all N pages again, their text from the cached
  documents (O(N) cache reads, no source read), and writes only the files
  whose bytes differ. On a site of about 100 pages the step takes 0.2 s.
- `graph.json` is one whole-site file, as the feed is one: one more post
  rewrites it (O(N) bytes, from the records in memory). Its viewer reads it
  whole, so it is not split.
- The overview of the tags and of the categories lists every post under
  each of its terms, so its bytes grow with the site (O(N) per post's
  terms): one render still, a page of 100 KB for the tags of the blog of
  1,000 posts, whose retitled post builds in 0.13 s, search included. A
  reader who wants every post on one page is what it is for; split by
  year if a site grows past what a page should hold.
- The cache's index is written whole each build (O(N) bytes, small at
  1,000 pages).

### Outsourced, and the cache

Parallel execution is `rayon`, hashing `blake3`, config `serde` and
`toml`. The graph's shape is fixed (sources, reads, then renders and
writes, the derived pages among the renders), so its order is the code's:
a graph library and an incremental framework (salsa, which keeps nothing
between runs, the case the command needs) were weighed and left. The
cache is para.site's own and small: the documents read, by key
(`docs/<key>.json`, with the files a page put beside it), and one index
file (each source's size, time, read key and record; each output's render
key); kept in the builder's cache directory (`para/<hash of the site's
path>`, from `dirs`), never in the site. Deleting it is always safe.

## Engine

A trait, so that the core does not name pandoc's binding:

```rust
trait Engine: Send + Sync {
    fn read(&self, source: &[u8], from: &Reader, trust: Trust) -> Result<Document>;
    fn write(&self, doc: &Document, to: &Writer, trust: Trust) -> Result<Vec<u8>>;
    fn version(&self) -> String; // in every key: a new pandoc rebuilds all
}
```

libpandoc-rs is the first and, for now, the only one. A lighter engine
(pandadown, for a phone) and libpandoc.wasm in a web view are the reason
for the trait; nothing is built for them yet.

## Profiles, templates, themes

### Profiles

- A **profile** is a writer, a template, typed options, filters and a URL
  rule. `[profiles.NAME]` has `writer` (pandoc's; default `html5`),
  `template` (a file of the theme; `page.html`), `file` (its name in the
  page's directory; `index.html`), `label` (what links to it say), `css`
  (style sheets after the theme's, as URLs from the output's root, not
  the site's: each is made relative to the page, and one with a scheme or
  starting with `/` is kept as written; `css` neither reads nor copies
  the file, which reaches the output by `[files]`, so a site's own sheet
  is named where `[files]` puts it: `static/x.css` under `static = ""` is
  `x.css`), `filters`, `include-after` (raw HTML at the end
  of the body), `email-obfuscation` (pandoc's), `show-image`,
  `metadata-file` (pandoc's `--metadata-file` for that profile's outputs
  alone, under each page's own; a site input: `a_profile_metadata_file`),
  and for a PDF `engine` and `pdf-engine-opts` (pandoc's
  `--pdf-engine-opt`, after the engine's own). `html` exists unless the
  site sets it, and makes the derived pages.
- A page names its profiles in its front matter (`format: [html, slides]`,
  or a map whose keys are the names; `format: {NAME: {...}}` sets metadata
  for that profile, and `format` itself is gone from that output's metadata,
  so another profile's raw header is no citation to citeproc), else takes
  its collection's `profiles` (`["html"]`).
  Each output links to the page's others (`output-links`).
- **URLs.** The page's directory and the profile's file (`x/index.html`).
  `file = "{stem}.html"` makes the page the file `a/b.html` instead of the
  directory `a/b/` (the first profile of a page decides; `pages_at_stem_html`);
  `{stem}` takes any suffix (`{stem}-slides.html`, `{stem}.pdf`). A page's
  `output-file` names its file in its directory instead of its source's; a
  profile's own (`format: {NAME: {output-file}}`) names that profile's file
  alone, and is the page's URL when it is the first profile's. Both are in
  the record, so the URL is still set each build without a read. A page at
  a file's URL (`404.html`) has its `index.html` profile only; `404.html`,
  which a server shows at any depth, makes its links from the site's path
  (`/`, or `url`'s path), where every other page's links are relative.
- **Writing a URL.** One rule for every URL para.site writes from a path
  (a page's, a term's, a file's): a space, a control character and
  `"<>\^`{|}` are percent-encoded (a tag `a b` is at `tags/a%20b/`; `%`,
  `?` and `#` are kept, so a URL the config writes keeps its query and
  fragment), and a relative one whose first segment holds a `:` starts
  `./`, else a browser reads `AB:CD/` as a URL of scheme `ab`
  (`a_name_holding_a_colon_is_no_scheme`). Read back, a URL has a scheme
  when its first segment holds a `:`: the same rule.
- **Aliases.** A page's `aliases` (from its directory, or from the root
  with `/`) are derived pages that send the reader to it (a refresh and a
  line of script keeping the query and fragment), where no page is. A site
  with no front page whose sidebar names one gets an `index.html` that
  redirects to it.
- **Content per profile**, a transform built in, run at the render: a div
  of class `content-visible` is kept, unwrapped, when its `when-format` is
  the profile's name (or its `unless-format` is not); `content-hidden` the
  other way round, and alone hides always. Profile names only. So the rule
  stays one read per source and one render per profile: the read, its
  filters and the record see every profile's content (a key a little wider
  than needed, never narrower).
- **Site settings** in `[site]`: `title`, `url`, `description`, `lang`,
  `output`, `theme`, `header-includes`, `footer`, `announcement` (raw HTML
  above the bar on every page of the `para` theme, a site input), `newest`,
  `grid`, `feed` (and `feed-file`, `rss.xml` unless named: where a moved
  site's readers subscribe, as a feed reader follows no page's redirect;
  every page of both themes links it, none while no post makes one:
  whether it is written is a derived value in each render's key, as the
  years are;
  `feed_file`), `sitemap`, `copyright` (`{years}`), `logo`, `nojekyll`,
  `open-graph`, `toc`, `date-format`, `repo` (links to view, edit and
  report an issue on each page's source), `page-navigation`.
- A page's `toc` (and `toc-depth`), `number-sections`,
  `top-level-division`, `fontsize`, `from` (the page read again with that
  reader) are pandoc's. Dates are shown as written, or by `[site]
  date-format` (tokens `YYYY`, `MMMM`, `MMM`, `MM`, `M`, `DD`, `D`, `Do`);
  listings sort by the date as written.
- **Control characters.** A Markdown source's characters below U+0020 but
  tab, line feed and carriage return (XML forbids them; pandoc writes them
  as they are) are dropped before the read, and a terminal's escape
  sequences (`ESC [ … m`) whole.

### Maths

MathJax, on every HTML profile (pages and decks): pandoc's `mathjax` method
leaves the TeX in `\(...\)` spans (valid XML) and the theme loads MathJax.
Not MathML: it would make texmath a dependency of every page with maths (a
lite engine has none), and MathJax's fonts are wanted. Its config is one
table, `[mathjax]` (`window.MathJax`; `macros-file`, a JSON file of the
site's, merged into `tex.macros`), written to `assets/js/mathjax-config.js`
and loaded before MathJax: a file, so no script in a page has to be
XML-safe. No choice of engines until a site needs one.

### Themes

Themes are data (pandoc templates, CSS, a little script), embedded in the
binary. A theme is one pandoc template, `page.html`, for pages and
listings alike (a listing sets `listing` and gives its posts as `index`),
and the partials it names. `[site] theme` names a built-in theme
(`bootblog4`, the default; `para`) or a directory of the site's. The
built-in themes turn pandoc's own document style off (`document-css`).

- **bootblog4** (`theme/bootblog4/`, its README): the look of Nikola's
  bootblog4 (Bootstrap 4), as the Python generator carried it, for blogs.
  Its style sheets are bundled into `assets/css/all-nocdn.css`. `[site]
  grid = n` shows the first `n` of a listing's newest posts as cards (title,
  subtitle, description, the front matter's `image` as preview) before the
  rest as a list (each a title, its subtitle under it); the `para` theme's
  front page is a list of title, date, subtitle and description; a profile's `show-image` shows the image at the top of the post.
  `slidy.html` is pandoc's slidy template with a bar; slidy's output is
  XHTML 1.0 and passes the check. A block that scrolls sideways is made
  focusable by a few lines of script.
- **para** (`theme/para/`, its README): a small theme with no framework.
  One template and its partials, one hand-written style sheet with custom
  properties (light and dark by `light-dark()`, the system's mode or a
  toggle's, remembered), one small script (`para.js`: the toggle, copy
  buttons on code, folds, tabs, fetched navigation). Its pages: an
  announcement, the bar (`[[nav]]`), a sidebar, the content, the table of
  contents (pandoc's, on unless `toc: false` or `[site] toc = false`),
  repository links (`[site.repo]`), previous and next (with
  `page-navigation`), the footer. On a narrow screen the contents are a
  fold above the content. A page without a title is called by its file's
  name. The title block shows `date-modified`, `institute` and `abstract`
  as pandoc's own template does. A page's `body-classes` are its `<body>`'s
  classes, for a site's style. A `.panel-tabset` div's headings are left out
  of the contents and become tabs (buttons of role `tab` in a `tablist`,
  arrow keys, Home and End; without script the panels follow one another
  under their headings). Callouts (`.callout-note`, `-tip`, `-warning`,
  `-important`, `-caution`) get a title from a transform built in (their
  `title`, a heading first in them, or their kind; none for
  `appearance="minimal"` or `"simple"` without one), and `collapse` makes
  them a `<details>`. A code block of class `mermaid` is a `<pre
  class="mermaid">` for mermaid's script, which the site loads. A block that
  scrolls sideways (code, a table) is focusable.

**Open Graph.** With `[site] open-graph`, every page and deck of both
themes (a partial, `og.html`) has Open Graph's `og:title`,
`og:description`, `og:site_name` and `og:image` (the page's `image`,
else its first image that is a file of the site or a URL: not a figure
a filter fills; `open_graph_image`). A page's description (`og:description`
and `<meta name="description">`, Open Graph or not) is its `description`,
whole, else its `abstract`'s opening sentences, else none: no tag. The
abstract's plain text is cut (`listing::opening`): its first paragraph
only; whole sentences from the start while they stay within 200
characters (counted as characters, not bytes), at least the first; a
first sentence over 200 cut at a space with "…" (at a character, if it
has no space). A sentence ends at `.`, `?` or `!`, with any closing quotes
or brackets after it, before a space or the end, or at `。`, `？` or `！`
with no space; a single capital's dot ("J. Smith", "U.S.") is no end,
and a dot inside a number ("3.5") has no space after it. Other
abbreviations ("e.g.", "Dr.") are taken as a sentence's end. 200 is what
previews show: X cuts a card's description at 200, Facebook's and
LinkedIn's cards show about two lines of it, search results about 160.
Only the front page (the
root, `index.html`, a source's or the derived listing's) falls back to the
site's `description`; a page made of the site's lists (the archive, a
year, a category or tag and their overviews, the search page) has none.
The feed's channel is described by the site's, its items only by their
own.

### The navigation

- `[[nav]]` (the bar) and `sidebar` are lists of the same entries: `href`
  (from the root, a URL, or a source, `a.md`, meaning its page's URL),
  `text` (without it, a source's title, else its first heading), `menu` (a
  menu in the bar, a section in the sidebar; inside it an entry without
  `href` is a header, `text = "---"` a separator; a top-level one without
  `href`, a disabled entry), and `auto` (`{ auto = "dir" }`, `""` the whole
  site): the pages under that directory, pages before sections, names
  compared in upper case, a directory a section linked to its index, the
  site's own index left out. A section may have an `href` and may hold
  sections (the template's levels alternate between `item.html`, key
  `menu`, and `item2.html`, key `items`: in pandoc's templates, iterating
  `it.menu` binds the entry's own `menu` to the entry, so one partial would
  recurse forever). Entries are resolved once a build from the records.
- **No partial calls itself.** pandoc expands a template's partials when
  it compiles the template, at every page, a partial calling itself (or
  two calling each other) up to its limit of 50 levels, each read from
  its file and parsed again, however shallow the navigation: that was
  about 20 ms of every page natively and 70 to 80 ms in the directory
  sandbox, most of a small page's time. So the build's theme has one
  entry partial a level, made from the two above, each calling the next
  (`item.html`, `item2.html`, ... `item8.html`), the last calling none;
  a navigation deeper than 8 levels (`NAV_DEPTH`; the deepest of the
  sites cut over is 5 levels) is an error at `open` and at a build, which says
  how deep: never cut short. Every page is the same as before, byte for
  byte.
- `[[sidebars]]`, each with its `contents`, is shown on the pages it names,
  a page showing the first naming it; `sidebar`, if set, on the others; a
  page neither names has none. A sidebar's `file` (from the site's root,
  inside it when untrusted) is a TOML file holding its `contents` instead,
  for a book's contents a script of the site writes; read when the site is
  opened, as the config is (an editor opens the site again). It is not a
  site input: what it holds reaches a page as every sidebar's entries do,
  through the sidebar's file and which sidebar the page shows, so a page
  added to it costs that file and that page (`a_sidebar_from_a_file`). It
  holds entries only: no general include of another config.
- **The bar** is on every page, its page's entry marked current, and is a
  site input by its key.
- **A sidebar is a file of its own**: `assets/sidebar.html` (`sidebar`),
  `assets/sidebar-N.html` (the `N`th of `[[sidebars]]`), written by the
  theme's `sidebar.html` with links from there, none current, keyed by its
  entries. It is a small XHTML page (the site's name linking home, the
  list, `noindex`), checked as every page. A page carries only a fold,
  closed (`<details class="side" data-src="…">`, its summary "Pages"),
  holding a link to that file: what a reader without script gets, the list
  one click further.
- **A menu of the bar that a directory fills** (one holding an `auto`
  entry at any depth, without an `href` of its own) is a file of its own by
  the same mechanism: `assets/menu-N.html` (a language's own bar's
  `assets/menu-LANG-N.html`), by the same template. The page carries the
  menu's fold, closed (`<details name="menu" data-src="…">`), holding the
  menu's text linking to the file. A menu written out by hand stays in the
  page. The rule: what `auto` fills is fetched, what the config writes out
  stays in the page.
- **Fetching.** `para.js` treats every fold with a `data-src` alike: once
  the page is loaded (not when the fold is opened, so the list is in place
  before the reader opens it, and the browser keeps one file for every
  page) it fetches the file (same origin, no other request), parses it with
  `DOMParser` (never `innerHTML`), takes the file's first element of the
  kind of the fold's last (`nav` for a sidebar, the list for a menu), makes
  its links absolute from the file's URL, marks the page's own entry
  `aria-current="page"` (URLs compared without a query, a fragment,
  `index.html` or `.html`), typesets its maths with the page's MathJax if
  the page loads it, and puts it in place of the link; a reader whose focus
  was on the link is moved to the page's entry, else the first. A fetch
  that fails (a page opened from a file) leaves the link. Escape and a
  click elsewhere close a menu.
- **The sidebar is remembered open for the visit**: opened, it is open on
  the next page until the reader closes it (`sessionStorage`, set on its
  fold's `toggle`); `para.js`, in the head, opens it as soon as the parser
  has made it (a `MutationObserver`, else at `DOMContentLoaded`), so it is
  never drawn closed first, and hides its link until its list is in place.
  Without storage it starts closed.
- **Previous and next** are behind `[site] page-navigation` (off by
  default: no links, nor `rel="prev"`/`"next"`): the page's neighbours in
  its sidebar's order, in its render key.
- Costs are in "The graph". On a real site of about 60 pages with an `auto`
  sidebar, one page added went from every page rendered (65 renders, 1.0 s
  and 826 MB trusted) to 5 (0.14 s and 231 MB); the sidebar's file is
  5.3 KB (1.5 KB compressed).

### Decks

- **slidy**: pandoc's writer and template, in bootblog4 (`slidy.html`).
- **reveal.js**: a profile whose writer is `revealjs` is pandoc's writer
  with the `para` theme's `revealjs.html`, pandoc's own template with its
  void elements closed (so a deck is XHTML), reveal.js from the site
  (`assets/revealjs/`), and in place of a reveal.js theme one small style
  sheet, `assets/para-reveal.css` (the `para` theme's type and colours,
  light, and a `.smaller` class). reveal.js is a pinned copy (6.0.2, the
  version pandoc's template is written for; `theme/revealjs/README.md`),
  embedded in the binary and written only into a site with a deck: nothing
  is fetched at the build, and a deck needs no network but for the fonts
  and MathJax (reveal.js's MathJax 4 plugin, with the site's `[mathjax]`
  settings and pandoc's delimiters only).
  A page's options for the profile are pandoc's variables; `slide-level`
  is pandoc's option. One more deck beside its article costs its read and
  its two outputs (`a_deck_beside_its_article`); reveal.js's files are
  written once.

### PDF profiles

A profile whose writer is `pdf` has a typed `engine` (`lualatex`, the
default; `xelatex`, `pdflatex`, `typst`); a page's `pdf-engine` picks
another. pandoc writes LaTeX or Typst with its own template and none of
the theme's variables; the engine runs as a steered program (a trusted
site, `subprocess`), in a fresh scratch directory holding that file and
the pictures it names that are the site's files (each where the document
names it, its place in the output), LaTeX again while its log says "Rerun"
(three runs at most). The PDF's
bytes go through the write node like any output; a failure is the page's
error with the log's last lines. pandoc's LaTeX reaches the engine as
pandoc writes it (under LuaTeX in a language its template loads
`selnolig`, which the TeX must have). Untrusted, or without `subprocess`,
a PDF profile is skipped with one warning. Cost: one more render and write
per page that asks for it (`folder_metadata_and_page_filters`).

### Fonts

The `para` theme is set in serif, in the fonts of font.kolen.dev: the head
links its `faces.css` (with preconnects), and `para.css` names the families
it declares, with fallbacks that hold if it is unreachable: TeX Gyre Schola
for the text (about 17 px, lines at 1.45), JetBrains Mono for code,
Gentium for `lang="el"`. The sidebar and the contents keep lines at 1.55,
so that each link is a 24 px target (WCAG 2.2). A site's style sheet may
set `--font-body`, `--font-mono` and `--measure`.

### Accessibility

Every built-in theme is tested for accessibility, and a theme with a
failure does not ship. `scripts/a11y/run` builds the fixture
(`scripts/a11y/site`: the combinations that go wrong in practice, code
inside a heading, a link, a callout or a table, links inside each, each
syntax-highlighting token on its background, a listing's cards, the tags' overview, a post's
tags, a wide code block, listings as a list, a table and by a template, an
announcement, an abstract, a bibliography, a notebook's coloured output,
a gallery) with each built-in theme, and runs axe-core (WCAG 2 A and AA) in
Playwright's Chromium, in its container with no network, in light and in
dark, and Tabs through every focus stop checking for an outline or a
shadow; more built pages may be given as arguments.

- The pages are served to the browser over localhost inside the container
  (a small server in `axe.cjs`, reading `target/` only), as a fetched
  sidebar needs.
- The pages are checked in their real fonts: the run fetches
  font.kolen.dev's `faces.css` and the files it names once
  (`target/a11y/fonts`) and serves them in its place; a page linking it
  that did not load its body face fails.
- On a page with a sidebar the run opens it with its file held back, puts
  the focus on its link, then lets the file through: the list must arrive
  and the focus be on the page's entry. A fetched bar menu is opened the
  same way, closed by Escape (the focus back on its label), and opened
  again for axe. The sidebar opened on one page must be open on the next
  and never drawn closed there (checked before each frame), and closed
  there, closed on the first. The sidebar's and the menu's own files are
  checked as pages.
- A page with a gallery: every picture's link is reached by Tab; the
  lightbox opens on Enter, goes to the next picture by the arrow key,
  passes axe while open, and closes on Escape with the focus back in the
  gallery.
- bootblog4 has no dark mode, so its dark run is its light one. A deck is
  not in the fixture; it is checked as a built page given to the run.
- Not in `scripts/ci-local` nor in CI: it needs podman, Playwright's image
  and the network once.

### XHTML5

Every HTML output is parsed as XML (`quick-xml`) in the tests and by `para
check`; a page that fails names its first error
(`the_fixture_builds_valid_xhtml`). `para check` reads the HTML files the
last build wrote, as the cache's index records them, so a file another
step put in the output (another tool's API docs) is not checked; with no
build recorded (a new or deleted cache) it says so and checks nothing.
`--all` reads every HTML file in the output but the site's static files
(`check_reads_what_the_build_wrote`). Its last line says how many files it
read, and how many have a fault, as a build says its counts.

## Filters

In order of preference: a transform built into para.site (Rust, on panir);
a wasm filter; a Lua filter (trusted sites); an external JSON filter
(trusted sites, `subprocess`; it cannot ship in an editor on iOS, so
nothing of para.site's own depends on one). Each filter left out is one
warning, and the rest is built.

- `[read] filters` run at the read, on every profile; `[profiles.NAME]
  filters` at that profile's render. Each is a list of `{ wasm = "f.wasm"
  }`, `{ lua = "f.lua" }` (paths from the site's root) and `{ external =
  "program" }` (a name without `/` on `PATH`, else a path in the site), run
  in that order within the one pandoc call of the read or the render.
- **citeproc** runs at the render, after the profile's filters, when
  `[read] bibliography` (with `csl`) is set, or a page names its own
  `bibliography` (from its directory, in place of the site's; its files are
  the page's inputs). A page's `csl` (from its directory, its profiles' too)
  is its style in place of the site's, an input as its bibliography is
  (`a_template_listing_and_a_page_bibliography`). So a filter that must see one profile's content alone
  (pandoc-crossref) is a profile's filter and still runs before citeproc.
- **Filters a page names.** `[filters]` maps the names pages give in their
  front matter's `filters:` to filters, gated as every filter; a page's run
  before its profile's, in its order. A name `[filters]` lacks is not run,
  one warning counting its pages.
- **A wasm filter** is given no directory and no variable.
- **An external filter** is run by para.site, not by pandoc (pandoc would
  run it in the process's working directory, which a library does not
  choose), with the output format as its argument and `PANDOC_VERSION`, as
  pandoc does. Where it runs: `cwd = "site"` (the site's root) or `cwd =
  "page"` (its source's directory, at the read too), wherever it is
  configured; without `cwd`, a filter a page names runs in the page's
  directory, the read's and the profiles' in the site's.
- A plain `{ lua = … }` is pandoc's Lua filter, nothing added. `{ quarto =
  "f.lua" }` runs behind a shim ("Quarto compatibility").
- `[read] metadata-file` is pandoc's `--metadata-file`, from the site's
  root: its keys under each page's own; its bytes are in the reads'
  settings.
- The theme's own transforms (callouts and the rest) run after the page's
  filters.
- What a filter reads by itself (a CSV file) is not in any key: through
  the include step it is.

### The include step

`[read] include-roots = [...]` turns on libpandoc's include step
(panclude) for a div or code block with an `include` attribute, paths from
the including source's directory, or from the site's root when they start
with `/`. The roots are the site and the directories listed; one outside
the site is kept for a trusted site only, else left out with a warning,
and its includes stay empty divs. An included file is a dependency of its
page: its bytes in the page's read key, its size and time in the cache
entry, so a change to it reads that page again and nothing else
(`an_included_file_is_a_dependency`). That holds in every form, raw ones
too (a code block with `raw`, an include inside a raw block, a page's
`include-after-body` and the like): the step leaves a raw include a raw block with no
attribute, so the paths are recorded in the document's metadata before
the step runs (`a_file_included_raw_is_a_dependency`). The step's image
form, an image alone in its paragraph carrying `include` (a figure from a
notebook, `![caption](#label){include="nb.ipynb"}`), is read as a div's;
the images of an included notebook's outputs (pandoc's media, which a
read to JSON does not keep) are put beside the including page as beside
a notebook's own (`a_figure_from_an_included_notebook`). Choosing the
cell and the output the label names is a filter's, after the step
(pannb's `pannb-figure.lua`, a Lua filter: a trusted site's); without
one the whole notebook follows the image. A file included by an included
file is not tracked. Every path the step made absolute is made relative
to the page again, so no path of the builder's disk is written.

## Collections, media, notebooks

### Collections

`[[collections]]` has `dir`, `out`, `listed`, `profiles`, `ext` (default
`[".md"]`; `.ipynb` is read as a notebook, any other as Markdown) and `exclude` (files and directories from `dir`; an entry with
`*` is a glob, a name alone at any depth). A source belongs to the
collection, of those with its extension, whose directory is the longest
that holds it, so several directories feed one listing and one directory
two collections. A URL is the path without its extension. Discovery skips
hidden entries and enters no directory that is a link. `[files]` (the
site's path → the output's) names files and directories copied whole.

### Media

`[media]` (as `[files]`) names directories whose files are copied only
when a page names them: an image, a link, raw HTML's `src="…"` or
`href="…"`. At the read, each local URL (percent-decoded) is looked for
from the source's directory, then the site's root, then the page's place
in the output (`/x`: the root only); found in a `[media]` or `[files]`
directory it is at its place in the output; an image found elsewhere is
copied beside its page, named by the SHA-1 of its bytes. The render makes
each URL relative to the page. The record lists these files, and each is
a copy node keyed as a static file, so a file named by many pages is
copied once. Untrusted, a file is read inside the site only. A PDF image
is also shown as SVG, by pdf2svg (a tool); without `subprocess` the page
shows the PDF, one warning counting the pages. A link to a source
(`.md`, `.qmd`, `.ipynb`), from the source's directory or, starting with
`/`, from the site's root, is a link to its page, its fragment kept (`#sec:x`).

### Notebooks

Read by pandoc's ipynb reader as stored: nothing in them runs.
`[read.ipynb]` has `from` (the reader with extensions; default
`ipynb+smart+footnotes`, as pandoc's `ipynb` reader has off the two
extensions its Markdown has on: curly quotes, and footnotes, defined in
the cell that cites them, as the reader reads each cell alone), `output`
(`--ipynb-output`), `keep-inputs` and `display`. pandoc's `best` chooses
an output's form by the output format, and the read, one for every
profile, is to JSON, for which an output's plain text
(`<IPython.core.display.HTML object>`) beats its HTML: so `best` is read
as `all` and chosen as pandoc chooses for HTML (its HTML, an image, the
plain text; escapes left out). A LaTeX or Typst profile shows nothing of
an output kept as HTML, as a raw block for another format; a result's
HTML read as below is shown everywhere. Built in, after the read's
filters: jupytext's front matter (a first raw cell) is the metadata, over
the reader's (`metadata-file`'s keys reach a notebook); a
code cell's result without an image is read from its Markdown, HTML or
LaTeX form (with `display`, a displayed output too); Python code is dropped
unless `keep-inputs`; code cells lose their classes `cell` and `code`. The
outputs' images are decoded and put beside the page under the names
pandoc's reader gives them. With `output = "all"`, an output's ANSI SGR
colours (the eight and their bright forms) and bold become spans (`<pre
class="ansi">`, classes `ansi-red`…, tested for contrast in both modes);
every other escape is left out. A notebook's title is its front matter's
`title`: pandoc makes no title of a first heading, so a notebook wanting
it says `shift-heading-level-by: -1` (pandoc's option, "Folder
metadata"), in its front matter or its folder's `_metadata.yml`.

### Galleries

A div naming a folder, `::: {gallery=FOLDER}`, is a gallery: a transform
built in, at the read (`src/gallery.rs`), gives it the class `gallery`,
drops the attribute and puts after what it holds (a caption, say) a list
of the folder's pictures (`.avif`, `.gif`, `.jpeg`, `.jpg`, `.png`,
`.svg`, `.webp`; not a hidden file), in name order (byte order: number
names with leading zeros). The folder is found as a file a page names is
(from the source's directory, then the site's root; `/x` from the root
only; untrusted, inside the site); not there, it is the page's error.

- **Each picture** is a link to it holding it: `alt` its file's name made
  readable (no extension, `-` and `_` as spaces: `2024-05_beach.jpg` is
  "2024 05 beach"), `loading="lazy"`, and on the link its size
  (`data-pswp-width`, `-height`, read from its header by the `imagesize`
  crate, no decoding) for the lightbox. No caption file is read: no site
  has needed one ("Later").
- **The pictures are copied as media are** ("Media"): in a `[media]`
  directory at their place, once however many pages show them; in a
  `[files]` one, copied whole; elsewhere, beside the page by their hash,
  the link too.
- **Without script** it is a grid of pictures, each a link to its file:
  complete. Each theme's style sheet makes the grid (squares about 9rem
  wide, the picture cut to fit by `object-fit: cover`).
- **With script**, a lightbox: PhotoSwipe 5.4.4 (MIT), a pinned copy as
  reveal.js is (`theme/photoswipe/README.md`: version, source and
  checksum), with para.site's few lines starting it (`gallery.js`), written
  to `assets/photoswipe/` in a site with a gallery and a built-in theme,
  and loaded (its style sheet and a module) only by the pages showing one.
  A picture opens over the page; arrows go through the gallery, Escape
  closes it, the focus back on its link. 14 KB of script and 7 KB of style
  on such a page, and 53 KB more when a picture is first opened.
- **Thumbnails** are the pictures themselves, sized by the style sheet:
  para.site has no image step (no library resizes a picture), so none is
  made. A page of 100 pictures is about 20 KB of HTML (some 200 bytes a
picture with a camera's file names), and the pictures
  the reader scrolls to, lazily, at full size: 100 phone photographs of
  3 MB are 300 MB scrolled to the end. Thumbnails made at the build wait
  in "Later".
- **The graph.** The folder is one of the page's inputs, as an included
  file is: its stat is checked with them each build, and its listing
  (its entries' names) is in the page's read key. So a picture added or
  removed reads, renders and writes that page and copies the picture, 1,
  1, 2 (removed, 1, 1, 1), in a blog of 10 and of 1,000 posts
  (`a_gallery_from_a_folder`); an editor's `update` given a picture finds
  the pages showing its folder.
- **Another generator's attribute** (`::: {OLD=FOLDER}`) is not read: the
  site's sources are edited (one substitution), or a trusted site keeps
  them with a one-line Lua filter of its own in `[read] filters`:
  `function Div(d) if d.attributes.OLD then d.attributes.gallery, d.attributes.OLD = d.attributes.OLD, nil; return d end end`.

### Folder metadata

A `_metadata.yml` applies to the pages of its folder and those below: its
top-level keys, a deeper file's first, the page's own front matter before
both. Each is an input of those pages alone (stat'd present or not): a
change, a new file or one removed reads, renders and writes its folder's
pages and nothing else (`folder_metadata_and_page_filters`).
`shift-heading-level-by` (negative) then makes the first heading at that
level the title and lifts the rest.

## Listings

The blog's listings (front page, archive, categories, tags) are derived
pages ("The graph"). A page can also hold listings of its own.

### Listings in a page

A page's `listing` (a type, a map, or a list of maps) shows the pages its
`contents` name: globs from its source's directory (`*` within a name, `**`
any directories; a name alone, on a page below the root, at any depth below
it, as in a `.gitignore`; none: every page below it; `!` leaves out; `/`
from the site's root), but itself, drafts and written versions; or a YAML
file of items (a list of maps, each with a `path`), read at the page's read
and so one of its inputs. Sorted by `sort` (`title`, `date desc`, a list;
default the date, newest first, then the title; `false`: in the order of
`contents`), case-sensitive, a missing value last when ascending, first
when descending. `type: table` is a table of `fields` (`title`, linked,
`subtitle`, `date`, `author`, `description`, `categories`); any other type
a list (the title, linked, and its date; under it the subtitle and the
description). A page without a `description` is described by the beginning of
its first paragraph, cut at a space before 175 characters with "…". It is a
block made at the render (a `div.listing` holding a list or pandoc's
table, so every theme and writer shows it), in the div whose id is its
`id`, else after the content. Globs are read as written (pandoc reads
`*/*.md` in metadata as emphasis; the stars are put back). Matching is
O(N) per listing page a build, in memory, from the records. A page's own
`listing` is taken out of what the template sees.

### A listing by a template partial

A listing naming a `template` is shown by the pandoc template the config
maps that name to, `[listing-templates] "name" = "path"` (from the site's
root; outside it, a trusted site only): pandoc's HTML writer renders an
empty document with the metadata `items`, each listed page's front matter
(its text values and lists of them, kept in its record as `meta`: `title`,
`subtitle`, `date`, `description` and the rest as written) with its
`path`, then the YAML file's items, sorted, and the result is the
listing's `div`. The template is a site input; a listed page's front
matter is in the listing page's render key
(`a_template_listing_and_a_page_bibliography`).

## Translations

- `[translations.LANG]` names the site's other languages. A source
  `x.LANG.md` beside `x.md` is that page's version in LANG, written by
  hand: its output is beside the page's (`a/x/index.LANG.html`); alone, it
  is a page in LANG at `x`'s place. A page's language is its file name's,
  else its front matter's `lang`, else the site's.
- `convert = "hk2s"` makes a version in LANG by OpenCC of each page in
  `from` (default the site's language) that has none written: at the
  render, from the page's document, its text and metadata's strings
  converted (code, URLs, identifiers, raw HTML left); one more render per
  output, no read (`translations`). OpenCC is a library, `ferrous-opencc`
  (pure Rust, its dictionaries embedded, Traditional to Simplified only),
  behind the Cargo feature `opencc` (on by default): without it, one
  warning and no converted page.
- Each version links to the others (`translations`: language, name, the
  file beside, the absolute URL for `hreflang`) and to itself
  (`self-href`). The site's `title` and `nav` are the language's if
  `[translations.LANG]` sets them, else the site's, converted in a
  converted version.
- Listings, the feed, search and the post graph show each page once
  (written versions are left out); the sitemap has every version. The
  versions are set each build from the paths and records, and are in each
  page's render key.

## Search and the post graph

- **The post graph.** `[graph]` writes `graph.json` in paragraphic's
  format (version 1): the posts are the nodes, by their first output's
  file; a post's links to another post are the edges, counted (a page's
  listings' pages and items count as its links); its tags are its
  categories (`colours`, default 7; `uncoloured`, tags never coloured); its
  citations (the keys it cites that a bibliography has, `nocite: '@*'`
  all) and its external links (scheme and host in lower case, no
  fragment) are the sources two posts share, an external link to a cited
  work's URL being that work. The record carries `urls` and `cites`, from
  what the page's first profile shows. The bibliography's entries come from
  citeproc itself, once at open, so any bibliography format works; with no
  bibliography of the site's, the works its pages' bibliographies list
  (citeproc's `ref-KEY` entries, kept in the record) are what is cited.
  `directories = n` makes every page a node, coloured by its directory `n`
  deep (the folder its source is in, as the output places it: `a/b.md`
  at `a/b/` is in `a`), a group named by the title of that directory's
  index page (`a/index.html`) when it has one, else by its path;
  `categories` every page a node coloured by the front matter's list
  of that name; `title` names the field a node is called by; `exclude`
  names pages never nodes.
- **Its page.** paragraphic's viewer (`paragraphic.js`,
  `paragraphic-local.js`, `paragraphic.css`) is copied unchanged as data
  (`theme/paragraphic/`). `[graph] page` is where the whole graph is drawn
  (d3 from cdnjs): a URL (default `graph/`; `graph.html`) is para.site's
  own page there, holding the viewer alone; a source of the site's (a path
  with a collection's extension, `graph.md`) is rendered as any page, with
  the viewer after its content (after, not in a div the page marks: one
  place, nothing to learn), and is not itself a node; `""` is none. Every
  page of the built-in themes loads its local graph, whose "whole graph"
  links to that page (its URL is in every render's key). A source named
  that the site lacks (or a draft) is one warning, and no page
  (`the_graph_page_is_a_page_of_the_site`).
- **Search.** `[search]` (`page`, default `search/`) indexes every page
  that is built, at its first output's URL, with Pagefind linked in (its
  indexing API returns the files in memory, which go through the write
  node): its title, its text (pandoc's `stringify`, a line a block) and its
  tags as words, its tags and category as filters, one index in the site's
  language. Pagefind's files, its UI's among them, are in `pagefind/`. The
  search page and the form in every page's header are the themes'. Chosen
  over running the `pagefind` program: no program gate, no file of the
  site's reaches it. Its cost: about 50 crates more and about 45 s more of
  a clean build.

## The library and the editor

```rust
let mut site = Site::open(dir, Trust::Untrusted, options)?;
site.build()?;                    // everything out of date
site.update(&[changed_path])?;    // after a save
site.preview(path, text)?;        // one page's HTML from unsaved text
site.page_url(path);              // where that page is, from the output's root
site.resource(url);               // what a URL the page names is, with no build
```

`open` reads the config and the theme: after a change to either, open the
site again. The config is the site's `parasite.toml`, or a file the
builder names (`--config`, `Options::config`), read wherever it is, as
`-o` is written wherever it is: the builder's choice; so is
`Options::programs`, where the programs the build starts are found
first and what environment they are given ("Trust", "Where programs are
found"). Opening makes no output directory (a build does). `update` pays the search step after
each save.

**An editor's preview** builds nothing and writes nothing into the site
or its output: it opens the site once (`Site` is `Send + Sync`: one site,
previews from any thread; `a_site_is_send_and_sync`) and asks for the
page on screen. `para preview PAGE` is the same call from the command
line.

- **`preview(path, text)`** reads `text` as a build reads the source
  `path` (one function: includes, folder metadata, galleries, notebooks,
  the files it names) and renders it in the profile `html` with the site
  inputs in memory, the other pages as the last build's records in the
  cache recorded them (links, listings, the navigation, the years, the
  feed's link), and a page linked that no build has placed by its path.
  What only a whole build makes (listings' and tags' pages, search, the
  post graph's data, a sidebar's file) is not made: a listing in the page
  shows the last build's records, the rest is missing (latency over
  freshness). Untrusted, it runs what a build runs
  (wasm filters, the tool pdf2svg), nothing more
  (`an_untrusted_preview_runs_nothing`). It writes only into the cache:
  the images it puts beside its page, by their hash, in `preview/`
  (written under a name of their own, then renamed: previews at once share
  it; `previews_at_once`), where a build keeps them with the document.
  A path that is no source is an error; so is a notebook's text that is
  not its JSON (an editor holding a notebook in another form, Jupytext's
  Markdown, previews the file as saved). On the accessibility fixture's
  page (4 KB: citations, listings, an include, a tabset), a preview takes
  about 60 ms trusted and 240 ms untrusted (pandoc in wasm), the first
  one twice that.
- **`page_url(source)`** is the URL of its page from the output's root
  (`a/b/`, `a/b.html`, `""`), as the last build placed it, else by its
  path: a preview's frame shows the page there, so that its relative links
  resolve. A link from the site's root (`/x`) needs the frame at its
  origin's root.
- **`resource(url)`** answers what the page then asks for, a path from the
  output's root: a page of the site is its source
  (`Resource::Page`, for the editor to open); a built-in theme's asset
  (reveal.js and the lightbox included) and the MathJax config are bytes;
  a static file and a `[media]` file (any in the folder, not only those
  a page names) are the site's file
  (`Resource::File`), found by the build's own rules (`files::walked_file`
  is `walk`'s rule for one path; a link leading out of an untrusted site
  is not followed); an image a preview put beside its page is the cache's.
  Everything else is none: the front page's and the tags' listings, the
  feed, the sitemap, `graph.json`, search's files, a sidebar's and a
  menu's file, other profiles' outputs, aliases. A page degrades without
  them as it does opened from a file: the sidebar's fold keeps its link,
  the local graph is not drawn, the search form finds nothing; the
  browser logs each missing file as a failed request, and the scripts
  catch each failed fetch (`what_a_preview_asks_for`). A few microseconds
  a URL.

## Distribution

`para` is one tarball per platform (Linux x86_64, macOS arm64) on this
repository's GitHub releases, made by CI's `package` and `publish` jobs:
the binary built with its default features, and the libpandoc it was
built against beside it, its shared library and `libpandoc.wasm`, so that
the two always match and nothing else is installed. The binary
(`libexec/para`) finds the library by a relative rpath (`$ORIGIN/../lib`,
libpandoc-rs's `LIBPANDOC_RPATH`); a four-line launcher (`bin/para`) sets
`LIBPANDOC_WASM` to the module beside it, as libpandoc-rs builds in the
module's absolute path at compile time and looks nowhere else. The
programs a site may start (`pixi.toml`) are not in it: they are the
builder's ("Trust"). Linux builds on the oldest Ubuntu GitHub offers
(22.04), so the binary needs glibc 2.35, and libpandoc the system's zlib,
GMP and libstdc++.

- **`continuous`**, the only release for now, is replaced on every push to
  `main` once CI has passed; its tag follows the commit built, and `para
  --version` names it. Tagged releases, which a site would pin, come with
  a version worth pinning.
- **Checked, not signed by us.** `SHA256SUMS` is made where the tarballs
  are built and published with them, with a build provenance attestation
  (`gh attestation verify`). `scripts/install` checks the checksum, which
  catches a download cut short or a release half-replaced, not a release
  replaced on purpose: the attestation does that.
- **No release tooling.** Two jobs and one script are smaller than
  cargo-dist's generated workflow, and the tarball's shape (a library
  beside the binary, a launcher) is not one it makes.
- A conda package (pandoc-forge) would serve pixi users better, from a
  tagged release: "Later".

## Quarto compatibility

para.site's first sites were built with Quarto or with the Python
generator's Quarto-like theme, so some of Quarto's surface is understood.
It is compatibility, not design: each item is to be removed once the
sites no longer need it, or redesigned in pandoc's terms, and an API that
filters need belongs in pandoc or libpandoc, not here. It lives mostly in
`src/quarto.rs`, `src/callout.rs`, `src/listing.rs` and the Lua shim in
`src/lib.rs`.

- **The Lua shim.** `{ quarto = "f.lua" }`, and a Lua filter a page names,
  run behind a shim written to the cache that gives a filter written for
  Quarto `quarto.doc.input_file`, `quarto.doc.is_format`,
  `quarto.project.directory`, `quarto.log` (to standard error),
  `PANDOC_SCRIPT_FILE`, `pandoc.pipe` run in the page's directory, and a
  file returning one table or none (its global functions) as pandoc does.
- **Includes.** A paragraph or a code block holding only `{{< include FILE
  >}}` is an include of the step ("Filters"); a paragraph's is unwrapped
  after the step, so filters see the file's blocks among the page's as a
  textual include leaves them, their paths as the file wrote them. A page's
  `include-in-header`, `include-before-body` and `include-after-body`
  (pandoc's options as front matter, in a page's or a profile's
  `format:` metadata, a profile's after the page's; `[read] metadata-file`
  gives them to every page), alike: each a file, a text (`text:`), or a
  list of them; in the head (after pandoc's `header-includes`), at the
  start and at the end of the content. A file is the include step's
  (raw, in the format its extension names: `.tex` LaTeX, `.typ` Typst,
  else HTML), so a dependency of the page, and needs `[read]
  include-roots`; a text is read by pandoc as Markdown, and in a PDF's
  writer is raw LaTeX or Typst, written back from what pandoc read. A file
  where the step cannot read it (a profile's metadata file, a site without
  the step), or an entry neither form, is the page's error.
- **Cross-references to equations.** `$$…$$ {#eq-x}` numbered (`\tag{n}`
  in a span with the id) and `@eq-x` a link, "Equation n" (`[-@eq-x]`:
  "n"). Other kinds are not built; pandoc-crossref is the program for them.
- **Spellings in the source.** The ```` ```{mermaid} ```` fence (read as
  ```` ```mermaid ````, a line rewrite before the read); an image's
  `fig-alt`; `.panel-tabset`; the callout classes and their `appearance`,
  `collapse` and `title`; `content-visible`/`content-hidden` with
  `when-format`/`unless-format`; `.qmd` sources and links to them.
- **Front-matter keys.** `format` (as profiles), `filters`, `output-file`,
  `aliases`, `listing` (`contents`, `sort`, `type`, `fields`, `id`,
  `template`; the description's 175-character rule; the sort's order),
  `body-classes`, `date-modified`, `institute`, `pdf-engine`,
  `shift-heading-level-by`, and in a reveal.js profile `slide-number: true`
  (reveal.js's `c/t`), `min-scale`, `max-scale`; `_metadata.yml` folder
  metadata.
- **Config names.** `page-navigation`, `date-format` (dayjs's tokens),
  `announcement`, `repo` (`repo-actions`), `[[sidebars]]`, the `auto`
  order of the navigation and its section names (`1-intro_call` → "1 Intro
  Call"), a page without a title called by its file's name, the
  `[listing-templates]` keys (the names of Quarto's EJS templates, mapped
  to pandoc templates), and the `.smaller` class of `para-reveal.css`.

## Later

What is not built yet, one line each, with why it waits.

- A page's URL from its front matter beyond `output-file` (a slug): the path and the collection give it.
- Readers besides Markdown and notebooks: a reader that includes files relative to the document (LaTeX's `\input`) will need the document given by path, as the sandbox's working directory is not the document's.
- pandoc's warnings in the build's report: dropped; wants a report type when a site needs it.
- Time and memory limits for the sandbox: none set; to be set by measuring when documents from the internet are built.
- The files a copied HTML, SVG or CSS file names in turn: no site's media names a local one.
- A file copied beside its page by its hash and changed alone keeps its old name until the page is read again: the read hashed it.
- A link to a draft is left pointing where the page would be; links to sources with percent-encoded names are left as written.
- A page or a term whose name holds `#`, `?` or `%` gets a link that cuts it there (those are kept as written, for the config's URLs): no site has one.
- paragraphic's viewer makes a post's link by `new URL(id, graph.json)`, so a post whose path starts with a segment holding `:` is read as a URL of that scheme: to be fixed there, as its markup.
- A PDF's files other than pictures (an included file the engine reads): the scratch directory holds the document and its pictures alone.
- A feed of full posts: the feed is derived from records, as every derived output is; the full text would make it depend on documents.
- Category pages for parent categories, a tag cloud's sizes: no decision yet.
- Folder metadata merges top-level keys only (a page's `format` replaces the folder's whole).
- ANSI background colours, 256 and RGB colours, italics and underline: left out until an output uses them.
- An include inside an included file: not a dependency of the page.
- `content-visible`/`content-hidden` spans, and matching writer names: divs and profile names suffice so far.
- The cache's index written whole each build: split it if profiling says.
- Directories emptied when their pages go stay in the output; so do search's and the graph's files when they are turned off.
- Files in the output that para.site did not write, or wrote in a build into another directory, stay: there is no clean step (delete the output for a clean build).
- Trust is recorded per directory, exactly: no parent trusting the sites below it until someone asks.
- Search after any change indexes all pages again: measure an editor's saves on a big site before doing more.
- `search: false` in a page's front matter; search in each language of a multilingual site (one index, in the site's language).
- A written translation is made in its first profile only; the `para` theme shows no links between a page's versions.
- OpenCC's dictionaries are `ferrous-opencc`'s, a little older than the C library's (3 characters in 141,000 differ on one site's text).
- The `para` theme: a listing's grid and its images, its sort and filter controls, `max-items`, a category box; `auto` by glob; collapse levels; breadcrumbs; a margin column (shown inline); callouts' `icon`; the bar's right side; a page's own date format.
- reveal.js beyond pandoc's writer: Quarto's menu, chalkboard, footer and logo; a deck's own theme (a profile's `css` instead).
- A page's bibliography heading: pandoc's list has none (a pandoc default kept).
- paragraphic's local graph card fails axe (`nested-interactive`, `target-size`, contrast in the dark): paragraphic's markup, to be fixed there.
- Windows: untried (paths are `/`-separated in the site; the link tests are Unix only).
- Releases for Linux aarch64, macOS x86_64 and Windows, and a musl build: no site builds there yet.
- A conda package of `para` on pandoc-forge (its libpandoc and the programs as dependencies): from a tagged release, by the channel's owner.
- `libpandoc.wasm` found relative to the executable by libpandoc-rs itself, which would retire the launcher.
- Hooks (a program a site runs before or after a build) are not run: see "Decisions".
- A gallery's thumbnails made at the build (smaller files, a `srcset`): wants an image library; the pictures sized by the style sheet serve so far.
- A gallery's captions from a file in its folder: no site has one; the file's name is the `alt`.
- A preview's images in the cache (`preview/`) are never pruned: one file per distinct image previewed; deleting the cache is safe.
- A preview's sidebar and fetched menus: none (`resource` gives no `assets/sidebar.html`); one render each from the last build's records would make them, when an editor wants them.
- A preview is the profile `html` alone: a deck or another profile of the page is seen after a build.
- A notebook previewed from Jupytext's Markdown: needs that conversion in Rust; until then an editor previews the saved notebook.
- `resource` finds a page in another language (`x/index.fr.html`) only once a build placed it.
- `open` writes a built-in theme's templates to the cache again: an editor opening a site while `para build` uses the same cache may fail that build once (an editor may give its own cache, `Options::cache`, at the cost of the last build's records).
- A gallery's picture replaced under the same name keeps the size the page read until the page is read again (the folder's listing did not change); a JPEG's EXIF orientation is not read, so a rotated photograph opens in the lightbox at the wrong shape.

## Decisions

Not built, or built one way, by decision; each a rule with its reason.

- **Untrusted by default, trust given outside the site** (`para trust`): a
  site cannot grant itself trust, and building a site from the internet is
  safe without reading it first.
- **pandoc's template language is the only one**: no second language to
  learn, sandbox or maintain.
- **Maths is MathJax**, not MathML or a choice of engines: one engine, its
  fonts, no texmath in every page.
- **Search is Pagefind linked in, not run**: no program gate, works
  untrusted and on iOS.
- **OpenCC is a pure-Rust library** behind a feature: no C dependency, a
  lite build without it.
- **RSS only**: one feed format.
- **No jumbotron**: the grid is the one way a listing shows a picture.
- **No Twitter cards**: Open Graph covers them.
- **A page without a description of its own has none**, not the site's
  (only the front page has the site's): "I'd rather it have no
  description than to use the site's as the page's."
- **A preview's description from an abstract is its opening sentence or
  two**, within 200 characters (see "Open Graph"), as the previous
  generator showed: a whole abstract of several paragraphs is more than
  any preview shows. A `description` the author wrote is used whole, and
  the abstract on the page and in listings is untouched.
- **Decks are each page's choice of pandoc's writers**: slidy as pandoc
  gives it; reveal.js as pandoc's own writer, a pinned copy, one small
  style sheet following the theme, none of Quarto's layer unless a deck
  uses a piece.
- **PDFs by both Typst and LaTeX**, each a steered program.
- **pandoc-crossref stays a program**, an external filter of trusted sites
  (`pixi.toml`), until a port on panir replaces it.
- **A pandoc default is kept** unless a site asks otherwise: so pandoc's
  LaTeX reaches the engine unchanged, and LuaLaTeX in a language needs
  `selnolig` in the TeX.
- **Tabsets stay tabs** (`.panel-tabset`, as the `para` theme builds them).
- **A site's hooks are the site's own step, run before `para`** (for
  instance a pixi task of the site), never by `para`: they start programs
  para.site did not choose, and what is on disk is what is built.
- **The graph's page may be a page of the site** (`[graph] page =
  "graph.md"`), para.site placing the viewer after its words: a site writes
  only its words, and how the viewer is loaded stays para.site's.
- **What `auto` fills in the navigation is a fetched file; what the config
  writes out stays in the page.** A sidebar is one file, not in every page:
  a page carries a fold, closed by default to hide the latency, with a
  plain link for a reader without script. One more page costs the page and
  the file, not every page.
- **The sidebar is remembered open for the visit** (`sessionStorage`,
  opened before the page is drawn): a reader who opened it wants it on the
  next page; without storage it starts closed.
- **Previous and next links are behind `page-navigation`, off by
  default**: they make a page's neighbours part of its key, so a page added
  renders its two neighbours.
- **The `para` theme is set in serif, in font.kolen.dev's fonts**: a change
  that would make this simpler belongs in font.kolen.dev, not worked round
  here.
- **The editor's preview builds only the page on screen**: latency over
  fresh listings, search and graph.
- **No graph library, no incremental framework**: the graph's shape is
  fixed, and the command needs what persists between runs.
