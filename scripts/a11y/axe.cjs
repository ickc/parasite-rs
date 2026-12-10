// scripts/a11y/axe.cjs PAGE...: each page (an HTML file) in Chromium, in
// light and in dark (prefers-color-scheme), checked by axe-core against
// WCAG 2 A and AA, and each focus stop reached by Tab checked for a visible
// indicator. Prints the violations by rule, with their count and the first
// elements; exits 1 if a page has one. With A11Y_ALL=1, every element, and those whose contrast
// axe left to review; with A11Y_SHOTS=DIR, a screenshot of each page (its
// top) in each mode there. font.kolen.dev (the `para` theme's fonts) is
// served from FONTS, where scripts/a11y/run fetched it (the container has
// no network): each page says which families it loaded, and a page linking
// font.kolen.dev that did not load its body face fails. The pages are
// served over localhost from /t (as a site is served: the `para` theme's
// sidebar, and a menu of the bar a directory fills, is a file each page
// fetches, which a page opened from a file cannot), and a page with one has
// it opened, fetched late on purpose with the focus on its link: the focus
// must move to the page's own entry (else the first) when the list
// arrives, a menu must close on Escape with the focus back on its label,
// and the page is checked with both open. Then the sidebar, opened on one
// page, must be open on the next as it is parsed, and closed on the next
// once closed (sessionStorage). A page with a gallery: every picture is a
// Tab stop, and its lightbox opens on Enter, goes to the next picture by
// the arrow key, passes axe while open, and closes on Escape with the focus
// back on the picture's link.
// Run by scripts/a11y/run, in Playwright's container.
"use strict";
const fs = require("fs");
const http = require("http");
const path = require("path");
const { chromium } = require("playwright");

const AXE = fs.readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");
const TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];
const SHOWN = process.env.A11Y_ALL ? Infinity : 3;
const FONTS = "/t/a11y/fonts";
const BODY = "TeX Gyre Schola";

// the focus stops, by Tab from the top, whose indicator is neither an
// outline nor a shadow
async function unseenFocus(page) {
  const unseen = [];
  let first = null;
  for (let i = 0; i < 300; i++) {
    await page.keyboard.press("Tab");
    const stop = await page.evaluate(() => {
      const e = document.activeElement;
      if (!e || e === document.body) return null;
      const s = getComputedStyle(e);
      const outline = s.outlineStyle !== "none" && parseFloat(s.outlineWidth) > 0;
      const name = e.tagName.toLowerCase() + (e.className ? "." + String(e.className).split(" ")[0] : "");
      return { key: e.outerHTML.slice(0, 80), name, seen: outline || s.boxShadow !== "none" };
    });
    if (!stop || stop.key === first) break;
    first = first || stop.key;
    if (!stop.seen) unseen.push(stop.name);
  }
  return unseen;
}

// /t over HTTP on localhost, read only
const TYPES = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".json": "application/json", ".svg": "image/svg+xml", ".png": "image/png", ".woff2": "font/woff2" };
function serve() {
  const server = http.createServer((req, res) => {
    const file = path.normalize(decodeURIComponent(new URL(req.url, "http://x").pathname));
    fs.readFile(file, (err, body) => {
      if (err || !file.startsWith("/t/")) {
        res.writeHead(404);
        return res.end();
      }
      res.writeHead(200, { "content-type": TYPES[path.extname(file)] || "application/octet-stream" });
      res.end(body);
    });
  });
  return new Promise((ok) => server.listen(0, "127.0.0.1", () => ok(server)));
}

// a page's fetched fold (`sel`: the sidebar, a menu) opened, its file
// held back a moment while the focus is on its link: what is wrong, if
// anything (`name`-not-fetched, `name`-focus-lost)
async function fold(page, sel, release, name) {
  if (!(await page.$(sel))) return release(), null;
  await page.click(`${sel} > summary`);
  await page.focus(`${sel} > :last-child a`);
  release();
  try {
    // its link to the file gone, a list in its place
    await page.waitForFunction((sel) => {
      const fold = document.querySelector(sel);
      const src = new URL(fold.dataset.src, location.href).href;
      return ![...fold.querySelectorAll("a")].some((a) => a.href === src) && fold.querySelector("li a");
    }, sel, { timeout: 5000 });
  } catch (e) {
    return `${name}-not-fetched`;
  }
  // on the page's entry, else the first
  const kept = await page.evaluate((sel) => {
    const list = document.querySelector(sel).lastElementChild;
    const to = list.querySelector("[aria-current]") || list.querySelector("a");
    return document.activeElement === to;
  }, sel);
  return kept ? null : `${name}-focus-lost`;
}

// a menu closes on Escape, the focus back on its label; opened again
async function escape(page, sel) {
  await page.keyboard.press("Escape");
  const ok = await page.evaluate((sel) => {
    const d = document.querySelector(sel);
    return !d.open && document.activeElement === d.querySelector("summary");
  }, sel);
  await page.click(`${sel} > summary`);
  return ok ? null : "menu-escape";
}

// a gallery's pictures each a Tab stop; its lightbox (PhotoSwipe) opened
// by Enter on the first, the next by the arrow key, checked by axe, closed
// by Escape, the focus back: what is wrong (`gallery-…`), and axe's
// violations in it
async function gallery(page) {
  const links = await page.$$eval("div.gallery a", (as) => as.map((a) => a.href));
  if (!links.length) return [[], []];
  const wrong = [];
  await page.evaluate(() => document.activeElement && document.activeElement.blur());
  const reached = new Set();
  for (let i = 0; i < 300; i++) {
    await page.keyboard.press("Tab");
    const at = await page.evaluate(() => {
      const e = document.activeElement;
      return e && e.closest && e.closest("div.gallery") ? e.href : null;
    });
    if (links.includes(at)) reached.add(at);
    if (reached.size === links.length) break;
  }
  if (reached.size !== links.length) wrong.push("gallery-not-reached");
  const first = "div.gallery a[data-pswp-width]";
  await page.focus(first);
  await page.keyboard.press("Enter");
  const open = await page.waitForSelector(".pswp--open .pswp__img", { timeout: 5000 }).then(() => true, () => false);
  if (!open) return [["gallery-not-opened"], []];
  const index = () => page.evaluate(() => document.querySelector(".pswp__counter")?.textContent.trim());
  // (once its opening has run: PhotoSwipe takes no key before)
  await page.waitForFunction(() => document.activeElement === document.querySelector(".pswp"), null, { timeout: 5000 }).catch(() => {});
  const at = await index();
  await page.keyboard.press("ArrowRight");
  await page.waitForTimeout(500);
  if ((await index()) === at) wrong.push("gallery-arrow");
  await page.addScriptTag({ content: AXE });
  const result = await page.evaluate((values) => axe.run(document.querySelector(".pswp"), { runOnly: { type: "tag", values } }), TAGS);
  await page.keyboard.press("Escape");
  const closed = await page.waitForFunction(() => !document.querySelector(".pswp"), null, { timeout: 5000 }).then(() => true, () => false);
  if (!closed) wrong.push("gallery-not-closed");
  else if (!(await page.evaluate(() => !!document.activeElement.closest("div.gallery")))) wrong.push("gallery-focus-lost");
  return [wrong, result.violations];
}

// the sidebar opened on `a` is open on `b`, never drawn closed (checked
// before each frame until the page has loaded), and closed there, closed
// on `a`
async function remembered(browser, origin, a, b) {
  const page = await browser.newPage();
  await page.addInitScript(() => {
    const frame = () => {
      const d = document.querySelector("details.side");
      if (d && !d.open) window.drawnClosed = true;
      if (document.readyState !== "complete") requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  await page.goto(origin + a, { waitUntil: "load" });
  const before = await page.evaluate(() => document.querySelector("details.side").open);
  // (the state is stored on the fold's toggle event, which comes a moment
  // after the click)
  const stored = (v) => page.waitForFunction((v) => sessionStorage.getItem("para-side") === v, v);
  await page.click("details.side > summary");
  await stored("open");
  await page.goto(origin + b, { waitUntil: "load" });
  // its link hidden until its list is in place, then shown
  const listed = await page.waitForFunction(() => !document.documentElement.dataset.side && document.querySelector("details.side nav ul"), null, { timeout: 5000 }).then(() => true, () => false);
  const kept = listed && (await page.evaluate(() => !window.drawnClosed && document.querySelector("details.side").open));
  await page.click("details.side > summary");
  await stored("closed");
  await page.goto(origin + a, { waitUntil: "load" });
  const closed = await page.evaluate(() => !document.querySelector("details.side").open);
  await page.close();
  return !before && kept && closed;
}
(async () => {
  const server = await serve();
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await chromium.launch();
  let failed = 0;
  for (const arg of process.argv.slice(2)) {
    const file = arg;
    for (const colorScheme of ["light", "dark"]) {
      const page = await browser.newPage({ colorScheme, viewport: { width: 1280, height: 900 } });
      // each kind of file held back until its fold is opened
      const release = {}, held = {};
      for (const kind of ["sidebar", "menu"]) held[kind] = new Promise((ok) => { release[kind] = ok; });
      await page.route(/\/assets\/(sidebar|menu)(-[^/]*)?\.html$/, async (route) => {
        if (route.request().resourceType() !== "fetch") return route.continue();
        await held[route.request().url().match(/\/assets\/(sidebar|menu)/)[1]];
        return route.continue();
      });
      await page.route("https://font.kolen.dev/assets/*", (route) => {
        const name = new URL(route.request().url()).pathname.split("/").pop();
        const path = `${FONTS}/${name}`;
        if (!fs.existsSync(path)) return route.abort();
        const type = name.endsWith(".css") ? "text/css" : "font/woff2";
        return route.fulfill({ path, contentType: type, headers: { "access-control-allow-origin": "*" } });
      });
      await page.goto(origin + file, { waitUntil: "load" });
      const MENU = ".bar details[data-src]";
      const side = [await fold(page, "details.side[data-src]", release.sidebar, "sidebar")];
      side.push(await fold(page, MENU, release.menu, "menu"));
      if (!side[1] && (await page.$(MENU))) side.push(await escape(page, MENU));
      const [linked, fonts] = await page.evaluate(async () => {
        await document.fonts.ready;
        const loaded = [...document.fonts].filter((f) => f.status === "loaded");
        const linked = !!document.querySelector('link[href^="https://font.kolen.dev/"]');
        return [linked, [...new Set(loaded.map((f) => f.family.replace(/"/g, "")))].join(", ")];
      });
      if (process.env.A11Y_SHOTS) {
        const name = file.replace(/^\/t\//, "").replace(/\//g, "_").replace(/\.html$/, "");
        await page.screenshot({ path: `${process.env.A11Y_SHOTS}/${name}-${colorScheme}.png`, fullPage: true, clip: { x: 0, y: 0, width: 1280, height: 2400 } });
      }
      await page.addScriptTag({ content: AXE });
      const result = await page.evaluate((values) => axe.run(document, {
        runOnly: { type: "tag", values },
        resultTypes: ["violations", "incomplete"],
      }), TAGS);
      const lines = result.violations.map((v) => {
        const where = v.nodes.slice(0, SHOWN).map((n) => n.target.join(" ")).join("; ");
        return `  ${v.id} ${v.nodes.length}: ${where}`;
      });
      const unseen = await unseenFocus(page);
      if (unseen.length) {
        lines.push(`  focus-not-visible ${unseen.length}: ${[...new Set(unseen)].slice(0, 3).join("; ")}`);
      }
      const [pictures, lightbox] = await gallery(page);
      pictures.forEach((f) => lines.push(`  ${f} 1`));
      lightbox.forEach((v) => lines.push(`  lightbox ${v.id} ${v.nodes.length}: ${v.nodes.slice(0, SHOWN).map((n) => n.target.join(" ")).join("; ")}`));
      const inLightbox = lightbox.reduce((n, v) => n + v.nodes.length, 0) + pictures.length;
      const review = result.incomplete.find((v) => v.id === "color-contrast");
      const note = review ? ` (contrast to review by eye: ${review.nodes.length})` : "";
      const unloaded = linked && !fonts.includes(BODY) ? 1 : 0;
      if (unloaded) lines.push(`  font-not-loaded 1: ${BODY}`);
      const folds = side.filter((f) => f);
      folds.forEach((f) => lines.push(`  ${f} 1`));
      const count = result.violations.reduce((n, v) => n + v.nodes.length, 0) + unseen.length + unloaded + folds.length + inLightbox;
      console.log(`${file} ${colorScheme}: ${count} violations${note}; fonts: ${fonts || "none loaded"}`);
      if (review && process.env.A11Y_ALL) {
        lines.push(`  to review: ${review.nodes.map((n) => n.target.join(" ")).join("; ")}`);
      }
      lines.forEach((l) => console.log(l));
      if (count) failed = 1;
      await page.close();
    }
  }
  // the sidebar's state, remembered for the visit, on the fixture's pages
  const [a, b] = ["/t/a11y/para/content/index.html", "/t/a11y/para/more/other/index.html"];
  if (process.argv.includes(a)) {
    const ok = await remembered(browser, origin, a, b);
    console.log(`sidebar remembered for the visit: ${ok ? "yes" : "no: sidebar-not-remembered"}`);
    if (!ok) failed = 1;
  }
  await browser.close();
  server.close();
  process.exit(failed);
})();
