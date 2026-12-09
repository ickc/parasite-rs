# parasite-rs

para.site in Rust: a static site generator on libpandoc. See `DESIGN.md`.

Not yet usable for a real site (M0, the core, is built). The Python generator
is `ickc/parasite`.

```sh
para build [DIR] [--sandbox] [-o OUTPUT]   # untrusted unless `para trust DIR`
para check [DIR]                           # every page parses as XML
```

Building needs libpandoc 1.17 or later, found as libpandoc-rs finds it
(`LIBPANDOC_PREFIX`, an unpacked release; its README, "Finding libpandoc"),
and libpandoc.wasm for untrusted sites (`LIBPANDOC_WASM`). `scripts/ci-local`
fetches both when unset, and runs the format check, clippy and the tests.

## License

The source is BSD-3-Clause (`LICENSE`). A binary linked with libpandoc
(GPL-2.0-or-later, as pandoc is) is distributed under the GPL; a build on
another engine (the planned "lite" one) need not be.
