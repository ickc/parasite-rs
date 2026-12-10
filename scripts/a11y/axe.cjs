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
// sidebar is a file each page fetches, which a page opened from a file
// cannot), and a page with a sidebar has it opened, fetched late on
// purpose with the focus on its link: the focus must move to the page's
// own entry (else the first) when the list arrives, and the list is checked as the page.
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

// a page's sidebar opened, its file held back a moment while the focus
// is on its link: what is wrong, if anything
async function sidebar(page, release) {
  if (!(await page.$("details.side[data-src]"))) return null;
  await page.click("details.side > summary");
  await page.focus("details.side nav a");
  release();
  try {
    await page.waitForSelector("details.side nav ul", { timeout: 5000 });
  } catch (e) {
    return "sidebar-not-fetched";
  }
  // on the page's entry, else the first
  const kept = await page.evaluate(() => {
    const nav = document.querySelector("details.side nav");
    const to = nav.querySelector("[aria-current]") || nav.querySelector("a");
    return document.activeElement === to;
  });
  return kept ? null : "sidebar-focus-lost";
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
      let release;
      const held = new Promise((ok) => { release = ok; });
      await page.route(/\/assets\/sidebar(-\d+)?\.html$/, async (route) => {
        if (route.request().resourceType() !== "fetch") return route.continue();
        await held;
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
      const side = await sidebar(page, release);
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
      const review = result.incomplete.find((v) => v.id === "color-contrast");
      const note = review ? ` (contrast to review by eye: ${review.nodes.length})` : "";
      const unloaded = linked && !fonts.includes(BODY) ? 1 : 0;
      if (unloaded) lines.push(`  font-not-loaded 1: ${BODY}`);
      if (side) lines.push(`  ${side} 1: details.side`);
      const count = result.violations.reduce((n, v) => n + v.nodes.length, 0) + unseen.length + unloaded + (side ? 1 : 0);
      console.log(`${file} ${colorScheme}: ${count} violations${note}; fonts: ${fonts || "none loaded"}`);
      if (review && process.env.A11Y_ALL) {
        lines.push(`  to review: ${review.nodes.map((n) => n.target.join(" ")).join("; ")}`);
      }
      lines.forEach((l) => console.log(l));
      if (count) failed = 1;
      await page.close();
    }
  }
  await browser.close();
  server.close();
  process.exit(failed);
})();
