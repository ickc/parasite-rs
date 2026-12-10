// para.site (BSD-3-Clause): a gallery's lightbox. Each picture of a
// gallery (`div.gallery`, src/gallery.rs) is a link to itself carrying its
// size; PhotoSwipe opens it over the page, the rest of the gallery a swipe
// or an arrow key away. Without this script (or from a file, where modules
// do not load) the links open the pictures.
import PhotoSwipeLightbox from './photoswipe-lightbox.esm.min.js';

for (const gallery of document.querySelectorAll('div.gallery')) {
  new PhotoSwipeLightbox({
    gallery,
    children: 'a[data-pswp-width]',
    pswpModule: () => import('./photoswipe.esm.min.js'),
  }).init();
}
