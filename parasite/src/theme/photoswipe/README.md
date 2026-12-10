# PhotoSwipe

PhotoSwipe 5.4.4 (MIT, `LICENSE`), the lightbox of a gallery, its files
unchanged from the npm package
(`https://registry.npmjs.org/photoswipe/-/photoswipe-5.4.4.tgz`, its
`sha512-WNFHoKrkZNnvFFhbHL93WDkW3ifwVOXSW3w1UuZZelSmgXpIGiZSNlZJq37rR8YejqME2rHs9EhH9ZvlvFH2NA==`
as the registry gives it): `dist/photoswipe-lightbox.esm.min.js` (14 KB),
`dist/photoswipe.esm.min.js` (53 KB, loaded when a picture is opened) and
`dist/photoswipe.css` (7 KB). No build step.

`gallery.js` is para.site's own (BSD-3-Clause): it starts the lightbox on
each gallery of the page.

Embedded in the binary and written to `assets/photoswipe/` in a site with
a gallery, and loaded only by its pages that show one (DESIGN,
"Galleries").
