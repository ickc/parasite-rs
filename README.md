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
  categories (an overview of each listing every term's posts), an RSS
  feed, sitemaps; listings inside a page (a list, a
  table, or a pandoc template of the site's); a bar and sidebars, filled
  from a directory and fetched once rather than written into every page;
  previous and next links; aliases; folder metadata; translations, written
  by hand or converted by OpenCC; notebooks, read as stored; galleries,
  a folder's pictures as a grid of links, opened in a lightbox with
  script.
- **Search and a post graph**: Pagefind linked in as a library, and a
  graph of the posts' links and shared sources drawn by paragraphic's
  viewer.
- **Filters**: wasm filters, Lua filters and external JSON filters (the
  last two for trusted sites), and citeproc.
- **Two built-in themes**: `bootblog4` (the look of Nikola's bootblog4) and
  `para` (small, no framework, light and dark), both tested for
  accessibility (WCAG 2 AA).

## Install

Linux x86_64 (glibc 2.35 or later, with zlib, GMP and libstdc++, as any
desktop or CI image has) and macOS arm64:

```sh
curl -fsSL https://raw.githubusercontent.com/ickc/parasite-rs/main/scripts/install | sh -s -- ~/.local/opt/para
~/.local/opt/para/bin/para --version     # para 0.1.0 (the commit it was built from)
```

`scripts/install [DIR [RELEASE]]` downloads the release's tarball for the
platform (`para-linux-64.tar.gz`, `para-osx-arm64.tar.gz`, about 75 MB)
and its `SHA256SUMS`, checks one against the other, and puts the whole
tree in `DIR` (default `~/.local/opt/para`) in one swap; the command is
`DIR/bin/para`, which can be linked from a directory on `PATH`. `DIR` must
be absent, empty or an earlier install. Running it again updates. It needs
`curl`, `tar`, and `sha256sum` or `shasum`. A download that fails in a
way that may pass (a 5xx answer, a connection refused, dropped or timed
out) is tried again twice, 5 and 10 s later; any other failure (a 404)
stops it at once.

The tarball holds `bin/para` (a launcher), `libexec/para` (the binary,
default features), libpandoc's shared library in `lib/`,
`share/libpandoc/libpandoc.wasm` (for untrusted sites), and
`share/doc/para/` (`LICENSE.md`, `THIRD-PARTY-NOTICES.txt`: the Rust crates
linked in and the web assets compiled in, each with its licence text;
libpandoc's `libpandoc-COPYING.md` and notices, with the pointer to its
source; and `BUILDINFO`: the
commit, the run that built it, and the libpandoc files it holds by
checksum). The programs a site may start (`pixi.toml`) are not in it.

**Releases.** `continuous` is the newest build of `main`, replaced on every
push once CI has passed; `para --version` and `BUILDINFO` say which commit
it is. It is the default and, for now, the only release; when tagged
releases come, a site pins one by fetching the installer at that tag and
naming it:

```sh
curl -fsSL https://raw.githubusercontent.com/ickc/parasite-rs/TAG/scripts/install | sh -s -- DIR TAG
```

**In a site.** The sites built with `para` share one install per machine,
at the installer's default directory, and call it there: a pixi task of
the site's installs it (and, run again, updates it), and its tasks run
`$HOME/.local/opt/para/bin/para`, so nothing of `para`'s is in the site:

```toml
[tasks]
para-install = "curl -fsSL https://raw.githubusercontent.com/ickc/parasite-rs/main/scripts/install | sh"
build = "$HOME/.local/opt/para/bin/para build"
```

**In GitHub Actions**, the same line, the cache directories kept between
runs (`~/.cache/para`, the build cache, so that a run builds what changed
since the last; and `~/.cache/wasmtime`, where libpandoc.wasm is compiled
once, for an untrusted build), and `para trust` where the site runs its own
filters or programs (`DESIGN.md`, "Trust"):

```yaml
- uses: actions/cache@v4
  with:
    path: |
      ~/.cache/para
      ~/.cache/wasmtime
    key: para-${{ runner.os }}-${{ github.sha }}
    restore-keys: para-${{ runner.os }}-
- name: para
  run: |
    curl -fsSL https://raw.githubusercontent.com/ickc/parasite-rs/main/scripts/install | sh
    echo "$HOME/.local/opt/para/bin" >> "$GITHUB_PATH"
- run: para trust .        # only a site that runs its own filters or programs
- run: para build
```

**An output that is a symbolic link.** An untrusted site's output
directory that is a link (to a checkout of a pages branch, say) is refused
unless the output is named on the command line, the builder's choice
rather than the site's: `para build -o output` (`DESIGN.md`, "Trust"). A
trusted site's is followed.

**Verifying.** The installer's checksum catches a download cut short or a
release caught half-replaced (run it again), not a release replaced on
purpose, as `SHA256SUMS` comes from the same place. Each tarball and
`SHA256SUMS` has a build provenance attestation, made by this repository's
workflow from the commit it names:

```sh
gh attestation verify para-linux-64.tar.gz -R ickc/parasite-rs
```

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
para check [DIR] [--all]                                  # every page built parses as XML
para preview PAGE [DIR] [-o FILE]                         # PAGE's HTML, as built, building nothing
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

Copyright (C) 2026 Kolen Cheung. The source is under the GNU General Public
License, version 2 or (at your option) any later version (`LICENSE.md`), the
licence of pandoc and of libpandoc, except three copies of other projects
kept as data and written into the sites that use them:

- paragraphic's viewer (`parasite/src/theme/paragraphic/`, written into a
  site with the post graph) is BSD-3-Clause, as its `LICENSE` and its files'
  headers state;
- reveal.js 6.0.2 (`parasite/src/theme/revealjs/`, written into a site with
  a reveal.js deck) is MIT, as its `LICENSE` and its files' headers state;
- PhotoSwipe 5.4.4 (`parasite/src/theme/photoswipe/`, written into a site
  with a gallery) is MIT, as its `LICENSE` and its files' headers state.

The built-in themes' templates derive from pandoc's (BSD-3-Clause), and
bootblog4's style sheets from Bootstrap, Nikola (MIT) and docutils
(BSD-2-Clause): see each theme's README. A released binary also links
crates under the Apache License 2.0, which combines with version 3 of the
GPL and not with version 2: the binary as a whole is distributed under
version 3 or later.

The release's `share/doc/para/THIRD-PARTY-NOTICES.txt` lists the crates the
binary links and the assets above, each with its licence: it is made by
`scripts/notices` (`cargo-about`; `about.toml` lists the licences accepted,
and a new one fails the build until it is read and added; `scripts/ci-local`
checks it when `cargo-about` is installed).
