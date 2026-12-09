// scripts/a11y/axe.cjs PAGE...: each page (an HTML file) in Chromium, in
// light and in dark (prefers-color-scheme), checked by axe-core against
// WCAG 2 A and AA, and each focus stop reached by Tab checked for a visible
// indicator. Prints the violations by rule, with their count and the first
// elements; exits 1 if a page has one. With A11Y_ALL=1, every element, and those whose contrast
// axe left to review; with A11Y_SHOTS=DIR, a screenshot of each page (its
// top) in each mode there. Run by scripts/a11y/run, in Playwright's container.
"use strict";
const fs = require("fs");
const { chromium } = require("playwright");

const AXE = fs.readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");
const TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];
const SHOWN = process.env.A11Y_ALL ? Infinity : 3;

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

(async () => {
  const browser = await chromium.launch();
  let failed = 0;
  for (const arg of process.argv.slice(2)) {
    const file = arg;
    for (const colorScheme of ["light", "dark"]) {
      const page = await browser.newPage({ colorScheme, viewport: { width: 1280, height: 900 } });
      await page.goto("file://" + file, { waitUntil: "load" });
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
      const count = result.violations.reduce((n, v) => n + v.nodes.length, 0) + unseen.length;
      console.log(`${file} ${colorScheme}: ${count} violations${note}`);
      if (review && process.env.A11Y_ALL) {
        lines.push(`  to review: ${review.nodes.map((n) => n.target.join(" ")).join("; ")}`);
      }
      lines.forEach((l) => console.log(l));
      if (count) failed = 1;
      await page.close();
    }
  }
  await browser.close();
  process.exit(failed);
})();
