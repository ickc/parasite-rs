# para

para.site's small built-in theme (`theme = "para"`), for documentation,
notes and books: a bar, sidebars, the contents, callouts, tabsets and
decks, in light and dark. No framework. Embedded in the binary.

- `page.html`: the one pandoc template, for pages and listings (a plain
  list), from pandoc's `default.html5` (BSD-3-Clause): the bar (the site's
  name, `[[nav]]` with menus, a menu holding an `auto` entry a closed
  fold holding its text linking to its file, `$it.src$`, also its
  `data-src`; search, the mode's toggle), the sidebar's
  fold (`sidebar`, or of `[[sidebars]]` the one naming the page): closed,
  holding a link to the sidebar's file (`$sidebar$`, also its
  `data-src`), the table of contents (pandoc's `--toc`, on unless a page
  or `[site] toc` says false), the repository's links (`[site.repo]`),
  the title block (with `date-modified`; `institute`, "Affiliation",
  and `abstract` as pandoc's own template has them), previous and next
  (`[site] page-navigation`), the footer; a page's `body-classes`
  (Quarto's) are its `<body>`'s classes, for a site's style.
- `sidebar.html`: a sidebar's own file, `assets/sidebar.html` (and
  `assets/sidebar-N.html` for `[[sidebars]]`), and a fetched menu's of
  the bar, `assets/menu-N.html`, written once, not into every page: a
  small page (the site's name, linking home; its title, `$pagetitle$`,
  "Pages" or the menu's text; the list, by `item.html`; `noindex`) that
  a reader without script is sent to, and whose `main nav` (the
  sidebar) or its list (a menu) `para.js` fetches into each page.
  A page's listings (`listing` in its front matter) are not the
  template's: they are blocks in its body, a `div.listing` holding a
  list (titles, `.date`, subtitles, descriptions) or a table, styled
  here (`src/listing.rs`); one naming a `template` is the site's own
  markup (`[listing-templates]`), unstyled here.
  `[site] announcement`, raw HTML, is a band above the bar on every
  page, in the warning's colours.
- `revealjs.html`: a deck (a profile whose writer is `revealjs`), pandoc
  3.14's own reveal.js template (BSD-3-Clause, as pandoc's templates)
  with its void elements closed, reveal.js from `assets/revealjs/`
  (`../revealjs/`) and, in place of a reveal.js theme, `para-reveal.css`
  (written to `assets/para-reveal.css`, with reveal.js, only into a site
  with a deck): the page's type and colours, light, after reveal.js's
  `simple`, and Quarto's `.smaller`. Quarto's `slide-number: true` is
  reveal.js's `c/t`; its `min-scale` and `max-scale` are reveal.js's
  `minScale` and `maxScale`. Its maths is reveal.js's MathJax 4 plugin in
  place of the template's MathJax 2 one, with the site's `[mathjax]`
  settings (`assets/js/mathjax-config.js`) and pandoc's delimiters only.
- `item.html`: the partial for an entry of the bar or the sidebar's file: a
  fetched menu (`src`, the bar's only), a link,
  a header, a separator (`---`), a section (a link, or a fold,
  `<details>`, if it has none) with its entries, calling `item2.html` for
  them; `item2.html` is the same with `items` for `menu`, calling
  `item.html`: in pandoc's templates, iterating `it.menu` sets the
  entry's own `menu` to the entry, so a section in a section needs the
  two to take turns (the entries' lists are `menu` and `items` by turns).
  They are written into the build's theme as one partial a level,
  `item.html`, `item2.html`, `item3.html`, ... `item8.html`, each calling
  the next and the last none (`nav_levels` in `lib.rs`): pandoc expands
  a partial when the template is compiled, at every page, so two that
  call each other would be expanded to its limit, 50 levels, each read
  and parsed again. Edit `item.html` and `item2.html` here; the levels
  follow. A navigation deeper than 8 levels is an error.
- `para.css` (written to `assets/para.css`): the colours are custom
  properties, light and dark in one `light-dark()` each; a site's style
  sheet (`[profiles.html] css`) comes after it and may set them, and
  `--font-body`, `--font-mono`, `--measure`. The type is serif: the
  families font.kolen.dev's `faces.css` declares (the head links it):
  TeX Gyre Schola, JetBrains Mono, Gentium for Greek, each with
  fallbacks.
- `para.js` (`assets/para.js`, loaded in the head): the mode (the system's,
  or the toggle's, remembered in `localStorage`), a copy button on each
  code block, a block scrolling sideways focusable, tabsets (a
  `.panel-tabset`'s headings as tabs; without script, its panels one
  after another), the contents folded on a narrow screen, a menu (and a
  section in it) closed on a click elsewhere or Escape, the sidebar's
  state remembered for the visit (`sessionStorage`: opened, it is open
  on the next page, opened as the parser makes it, its link hidden by
  `para.css` until its list is in place), and every fold with a
  `data-src` (the sidebar, a fetched menu): its file fetched once the
  page is loaded, the file's first element of the kind of the fold's
  last (`nav`, or the menu's `ul`) with its links made absolute from
  the file's URL, the page's entry marked `aria-current="page"`, put in
  place of the fold's link (the focus, if it was on the link, moved to
  that entry), its maths typeset by the page's MathJax if it has one;
  if the fetch fails (a page opened from a file), the link stays.

Callouts get their title from a transform built in (`src/callout.rs`),
run after a page's filters (none for `appearance="minimal"` without one). A gallery (`div.gallery`,
`src/gallery.rs`) is a grid of squares, each picture cut to fit
(`object-fit: cover`) and linking to itself; a page with one loads
PhotoSwipe's lightbox (`../photoswipe/`). A notebook's coloured output is `pre.ansi`
with spans `ansi-red`… (`src/notebook.rs`), coloured here.
Every colour pair is tested by `scripts/a11y/run` (WCAG 2 AA, light and
dark), in the real fonts (served to the test's browser from a copy).
