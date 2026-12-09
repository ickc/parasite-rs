// para.site's `para` theme: the colour mode, copy buttons on code, and the
// folds (menus, the sidebar, the contents). Loaded in the head, so the mode
// is set before the page is drawn; the rest waits for the document.
(function () {
  "use strict";
  var root = document.documentElement;
  var KEY = "para-mode";
  try {
    var saved = localStorage.getItem(KEY);
    if (saved === "light" || saved === "dark") root.dataset.theme = saved;
  } catch (e) {}

  function dark() {
    if (root.dataset.theme) return root.dataset.theme === "dark";
    return matchMedia("(prefers-color-scheme: dark)").matches;
  }

  document.addEventListener("DOMContentLoaded", function () {
    // the mode's toggle: the other mode, remembered
    var toggle = document.querySelector("button.mode");
    if (toggle) {
      var show = function () { toggle.setAttribute("aria-pressed", String(dark())); };
      toggle.hidden = false;
      show();
      toggle.addEventListener("click", function () {
        root.dataset.theme = dark() ? "light" : "dark";
        try { localStorage.setItem(KEY, root.dataset.theme); } catch (e) {}
        show();
      });
      matchMedia("(prefers-color-scheme: dark)").addEventListener("change", show);
    }

    // a copy button on each code block
    document.querySelectorAll("pre > code").forEach(function (code) {
      var pre = code.parentNode;
      var box = document.createElement("div");
      box.className = "code";
      pre.replaceWith(box);
      box.append(pre);
      var button = document.createElement("button");
      button.type = "button";
      button.className = "copy";
      button.textContent = "Copy";
      button.addEventListener("click", function () {
        navigator.clipboard.writeText(code.innerText).then(function () {
          button.textContent = "Copied";
          setTimeout(function () { button.textContent = "Copy"; }, 1500);
        });
      });
      box.append(button);
    });

    // on a narrow screen the sidebar and the contents start folded
    if (!matchMedia("(min-width: 64rem)").matches) {
      document.querySelectorAll("details.side, details.toc").forEach(function (d) { d.open = false; });
    }

    // a menu of the bar closes on a click elsewhere and on Escape
    var menus = document.querySelectorAll(".bar details");
    document.addEventListener("click", function (e) {
      menus.forEach(function (d) { if (!d.contains(e.target)) d.open = false; });
    });
    document.addEventListener("keydown", function (e) {
      if (e.key !== "Escape") return;
      menus.forEach(function (d) {
        if (d.open) { d.open = false; d.querySelector("summary").focus(); }
      });
    });
  });
})();
