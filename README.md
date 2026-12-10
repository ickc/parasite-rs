# parasite-rs

para.site in Rust: a static site generator on libpandoc. See `DESIGN.md`.

M3j (site-03 on `para`: a page's `body-classes`, the fetched
sidebar's maths, the post graph by a named list and title and its
citations of the works the pages list) adds to
M3i (site-15 on `para`: a listing by a site's pandoc template,
from YAML items too; a page's own bibliography; Quarto's equation
references; the post graph by categories) adds to
M3h (site-14 on `para`: a profile's own `output-file`, Quarto's
includes from the root and as its textual ones, Quarto's Lua filters
anywhere, a project's metadata file, a PDF by Typst, a page's abstract
and affiliation) adds to
M3g (hpc-guide and site-09 on `para`: a page's
`output-file`, aliases as redirect pages, an announcement, reveal.js
decks by pandoc's writer and template, a site's date format), which adds to
M3f (site-10 and site-12 on `para`: listings in a page, as a
list or a table; several sidebars, each on the pages it names), which adds to
M3e (four more sites on `para`: folder metadata, filters a page names,
PDF profiles typeset by LaTeX or Typst, repository links, tabsets,
notebooks' ANSI colours, `sitemap.xml` and `robots.txt`) adds to M3d
(five more sites on `para`: `auto` sidebars, sections in sections,
mermaid, Open Graph, includes by panclude), which adds to M3c (the site's years as one value, programs in two classes, email
obfuscation, bootblog4's card grid, translations and OpenCC) adds to
M3b (the small built-in theme `para`, with a sidebar and callouts, and
the accessibility test of the built-in themes) and M4a (search, by
Pagefind linked in, and the post graph, by paragraphic's viewer), all
built on M3a (collections by extension, `{stem}.html` pages,
media copied by reference, notebooks, drafts, a few fields the bootblog4
sites use), M2 (profiles: pages and slides; content per profile; wasm, Lua and
external filters; citeproc; maths by MathJax) and M1 (a blog on the
built-in bootblog4 theme). The Python generator
is `ickc/parasite`.

```sh
para build [DIR] [--sandbox] [-o OUTPUT] [--config FILE]  # untrusted unless `para trust DIR`
para check [DIR]                           # every page parses as XML
```

Building needs libpandoc 1.17 or later, found as libpandoc-rs finds it
(`LIBPANDOC_PREFIX`, an unpacked release; its README, "Finding libpandoc"),
and libpandoc.wasm for untrusted sites (`LIBPANDOC_WASM`). `scripts/ci-local`
fetches both when unset, and runs the format check, clippy and the tests.

The accessibility test of the built-in themes (axe-core, WCAG 2 AA, light
and dark, on `scripts/a11y/site` built with each) needs podman and
Playwright's image (`mcr.microsoft.com/playwright:v1.65.1-noble`), and the
network once for `npm ci` (`scripts/a11y/package-lock.json`) and for the
`para` theme's fonts from font.kolen.dev (kept in `target/a11y/fonts` and
served to the browser from there); it is not part of `scripts/ci-local`:

```sh
scripts/a11y/run                          # the fixture, both themes
scripts/a11y/run target/x/index.html      # and built pages under target/
A11Y_ALL=1 A11Y_SHOTS=1 scripts/a11y/run  # every element; screenshots in target/a11y/shots
```

Without the default feature `search`, `parasite` leaves Pagefind out;
without `opencc`, OpenCC (pages converted into another script).

The programs para.site may start (pdf2svg; pandoc-crossref, an external
filter of trusted sites, built for libpandoc's pandoc; Typst, a PDF
profile's engine) are declared in
`pixi.toml`, with their hashes in `pixi.lock`: `pixi install`, then put
`.pixi/envs/default/bin` on `PATH` to build sites. A PDF profile's
LaTeX is taken from `PATH`, the system's: TeX is too big
for `pixi.toml`. Building and testing para.site needs none of them.
An external filter runs in the site's directory, or, when a page names
it (`[filters]`), in the page's; `cwd = "site"` or `cwd = "page"` beside
`external` chooses (`{ external = "pantable", cwd = "page" }`). A Lua
filter written for Quarto is `{ quarto = "f.lua" }`: it runs behind a
shim of Quarto's API (`quarto.doc`, `quarto.project`, `quarto.log`), as
a filter a page names does.

## License

The source is BSD-3-Clause (`LICENSE`), but for paragraphic's viewer
(`parasite/src/theme/paragraphic/`, copied as data and written into sites
with the post graph), which is AGPL-3.0-or-later, and reveal.js
(`parasite/src/theme/revealjs/`, copied as data and written into sites
with a deck), which is MIT. A binary linked with libpandoc
(GPL-2.0-or-later, as pandoc is) is distributed under the GPL; a build on
another engine (the planned "lite" one) need not be.
