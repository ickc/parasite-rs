# parasite-rs

para.site in Rust: a static site generator on pandoc. The library is the
crate `parasite`, the command `para`. pandoc runs in process through
[libpandoc](https://github.com/ickc/libpandoc) (by
[libpandoc-rs](https://github.com/ickc/libpandoc-rs)), or, for a site you
have not trusted, inside libpandoc's WebAssembly build, which sees only the
site. It succeeds the Python generator
[`ickc/parasite`](https://github.com/ickc/parasite). The specification is
`DESIGN.md`.

## What it does

- **pandoc first**: pandoc's Markdown, its options, its Lua filters and its
  template language; no second template language.
- **Incremental**: a site is a graph of pure functions; a build runs what
  changed, and one more page costs the same in a site of 10 pages as in one
  of 1,000.
- **Valid XHTML5**: every page it writes parses as XML; `para check` says
  where one does not.
- **Untrusted by default**: a site directory you have not trusted (`para
  trust DIR`) is built with pandoc in a directory sandbox, its reads kept
  inside the site, only its wasm filters run and no program started.
- **Many outputs from one source**: HTML pages, slidy and reveal.js decks,
  PDFs by LaTeX or Typst (trusted sites), per page or per collection.
- **Blogs and documentation**: collections, listings by year, tags and
  categories, an RSS feed, sitemaps; listings inside a page (a list, a
  table, or a pandoc template of the site's); a bar and sidebars, filled
  from a directory and fetched once rather than written into every page;
  previous and next links; aliases; folder metadata; translations, written
  by hand or converted by OpenCC; notebooks, read as stored.
- **Search and a post graph**: Pagefind linked in as a library, and a
  graph of the posts' links and shared sources drawn by paragraphic's
  viewer.
- **Filters**: wasm filters, Lua filters and external JSON filters (the
  last two for trusted sites), and citeproc.
- **Two built-in themes**: `bootblog4` (the look of Nikola's bootblog4) and
  `para` (small, no framework, light and dark), both tested for
  accessibility (WCAG 2 AA).

## Build and run

Rust 1.97 or later. Building needs libpandoc 1.17 or later, found as
libpandoc-rs finds it (`LIBPANDOC_PREFIX`, an unpacked release; see its
README, "Finding libpandoc"), and `libpandoc.wasm` for untrusted sites
(`LIBPANDOC_WASM`). `scripts/ci-local` fetches both from libpandoc's
`continuous` release into `.libpandoc/` when they are unset (it needs the
GitHub CLI, `gh`).

```sh
cargo build --release
para build [DIR] [--sandbox] [-o OUTPUT] [--config FILE]  # untrusted unless `para trust DIR`
para check [DIR]                                          # every page parses as XML
para trust [DIR]                                          # build DIR trusted from now on
para untrust [DIR]
```

A site is a directory with a `parasite.toml`; the config's fields are in
`parasite/src/config.rs` and explained in `DESIGN.md`.

Cargo features of `parasite`: `subprocess` (anything that starts a
process: external filters, a PDF engine, pdf2svg; chosen by `para`),
`search` (Pagefind) and `opencc` (pages converted into another script), the
last two on by default. Without one, a site asking for it gets one warning
and the rest is built.

The programs para.site may start are declared in `pixi.toml`, with their
hashes in `pixi.lock`: pdf2svg, pandoc-crossref (built for libpandoc's
pandoc) and Typst. `pixi install`, then put `.pixi/envs/default/bin` on
`PATH` to build sites that use them. A PDF profile's LaTeX is the system's.
Building and testing para.site needs none of them.

## Test

```sh
scripts/ci-local
```

runs the format check, clippy and the tests, with the default features and
without any (the build without `subprocess` keeps compiling). Tests that
need a program the machine lacks (LaTeX) skip that part. CI
(`.github/workflows/ci.yml`) runs the same script.

The accessibility test of the built-in themes (axe-core, WCAG 2 A and AA,
light and dark, every focus stop, on `scripts/a11y/site` built with each
theme) needs podman and Playwright's image
(`mcr.microsoft.com/playwright:v1.65.1-noble`), and the network once, for
`npm ci` and for the `para` theme's fonts from font.kolen.dev (kept in
`target/a11y/fonts` and served to the browser from there, which has no
network). It is not part of `scripts/ci-local`:

```sh
scripts/a11y/run                          # the fixture, both themes
scripts/a11y/run target/x/index.html      # and built pages under target/
A11Y_ALL=1 A11Y_SHOTS=1 scripts/a11y/run  # every element; screenshots in target/a11y/shots
```

## Licence

The source is BSD-3-Clause (`LICENSE`), except two copies of other projects
kept as data and written into the sites that use them:

- paragraphic's viewer (`parasite/src/theme/paragraphic/`, written into a
  site with the post graph) is AGPL-3.0-or-later, as each file's header
  states;
- reveal.js 6.0.2 (`parasite/src/theme/revealjs/`, written into a site with
  a reveal.js deck) is MIT, as its `LICENSE` and its files' headers state.

The built-in themes' templates derive from pandoc's (BSD-3-Clause), and
bootblog4's style sheets from Bootstrap, Nikola (MIT) and docutils
(BSD-2-Clause): see each theme's README. A binary linked with libpandoc
(GPL-2.0-or-later, as pandoc is) is distributed under the GPL.
