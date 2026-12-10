# bootblog4

para.site's built-in theme: the look of Nikola's bootblog4 theme (Bootstrap 4),
as the Python generator (`ickc/parasite`, `src/para/themes/bootblog4`) carries
it. Embedded in the binary.

- `page.html`: the one pandoc template, for pages and listings alike, from
  pandoc's `default.html5` (BSD-3-Clause) and Nikola's bootblog4 markup (MIT).
  The Python theme's `post.html` and `index.html` in one: a listing
  (`listing` set) shows its posts in bootblog4's index markup. With
  `search` set (the search page's URL) the header has the Python theme's
  search form; with `graph`, the page loads paragraphic's local graph;
  with `show-image` (a profile's `show-image`), a post's preview at the
  top of its content, as the Python theme's `show-image-in-post`. A
  few lines of script make a block that scrolls sideways (code, a
  table) focusable, to be scrolled by keys, as the `para` theme does.
- `slidy.html`: slides, pandoc's `default.slidy` (BSD-3-Clause) as the
  Python theme has it, with a bar linking home and to the page's other
  outputs.
- The style sheets, bundled in this order into `assets/css/all-nocdn.css`:
  - `bootstrap.css`: Bootstrap 4 (MIT);
  - `rst_base.css`: docutils' base style sheet, by Günter Milde (BSD-2-Clause);
  - `nikola_rst.css`, `code.css`, `theme.css`, `bootblog.css`: Nikola's (MIT);
  - `custom.css`: the Python generator's additions, and para.site's for
    contrast and focus (the accessibility test) and a gallery's grid.

The notices of the style sheets' projects (Bootstrap and Bootswatch, Nikola,
docutils) are in `LICENSE`, and in the release's `THIRD-PARTY-NOTICES.txt`.
