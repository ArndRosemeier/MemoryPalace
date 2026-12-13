// Memory Palace website: the top bar, fade-ins, the picture viewer, and the
// newest version and "What's new" read live from GitHub, so the site never
// needs uploading again for a new version.
(function () {
  "use strict";
  var REPO = "ArndRosemeier/MemoryPalace";

  // Top bar turns solid once the page is scrolled.
  var bar = document.querySelector(".topbar");
  function onScroll() { bar.classList.toggle("solid", window.scrollY > 40); }
  window.addEventListener("scroll", onScroll, { passive: true });
  onScroll();

  // Fade sections in as they come into view.
  var targets = document.querySelectorAll(".feature, .idea .narrow, .promise-grid > div, .steps li, .grid a, .download-card");
  if ("IntersectionObserver" in window) {
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (e) {
        if (e.isIntersecting) { e.target.classList.add("seen"); io.unobserve(e.target); }
      });
    }, { rootMargin: "0px 0px -8% 0px" });
    targets.forEach(function (t) { t.classList.add("reveal"); io.observe(t); });
  }

  // Picture viewer for the gallery grid.
  var box = document.querySelector(".lightbox");
  var links = Array.prototype.slice.call(document.querySelectorAll("[data-lightbox] a"));
  var img = box.querySelector("img"), cap = box.querySelector(".lb-cap"), at = 0;
  function show(i) {
    at = (i + links.length) % links.length;
    img.src = links[at].getAttribute("href");
    cap.textContent = links[at].querySelector("span").textContent;
    box.hidden = false;
  }
  links.forEach(function (a, i) {
    a.addEventListener("click", function (ev) { ev.preventDefault(); show(i); });
  });
  box.querySelector(".lb-close").onclick = function () { box.hidden = true; };
  box.querySelector(".lb-prev").onclick = function (ev) { ev.stopPropagation(); show(at - 1); };
  box.querySelector(".lb-next").onclick = function (ev) { ev.stopPropagation(); show(at + 1); };
  box.addEventListener("click", function (ev) { if (ev.target === box) box.hidden = true; });
  document.addEventListener("keydown", function (ev) {
    if (box.hidden) return;
    if (ev.key === "Escape") box.hidden = true;
    if (ev.key === "ArrowLeft") show(at - 1);
    if (ev.key === "ArrowRight") show(at + 1);
  });

  function esc(s) {
    return s.replace(/[&<>"]/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]; });
  }
  function inline(s) {
    return esc(s).replace(/`([^`]+)`/g, "<code>$1</code>").replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  }
  function niceDate(iso) {
    var d = new Date(iso);
    return isNaN(d) ? "" : d.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
  }

  // The newest release: version, date and installer size on the buttons.
  fetch("https://api.github.com/repos/" + REPO + "/releases/latest")
    .then(function (r) { return r.ok ? r.json() : Promise.reject(r.status); })
    .then(function (rel) {
      var v = (rel.tag_name || "").replace(/^v/, "");
      if (v) document.querySelectorAll("[data-version]").forEach(function (el) { el.textContent = "Version " + v; });
      document.querySelectorAll("[data-date]").forEach(function (el) { el.textContent = niceDate(rel.published_at); });
      var asset = (rel.assets || []).filter(function (a) { return a.name === "MemoryPalace-Setup.exe"; })[0];
      if (asset) {
        var mb = Math.round(asset.size / 1048576);
        document.querySelectorAll("[data-size]").forEach(function (el) { el.textContent = ", " + mb + " MB"; });
      }
    })
    .catch(function () { /* the buttons still work: they link to the newest release */ });

  // What's new, from CHANGELOG.md on main (the same list the program shows).
  var list = document.querySelector("[data-changelog]");
  fetch("https://raw.githubusercontent.com/" + REPO + "/main/CHANGELOG.md")
    .then(function (r) { return r.ok ? r.text() : Promise.reject(r.status); })
    .then(function (text) {
      var html = "", open = false;
      text.split(/\r?\n/).forEach(function (line) {
        var head = line.match(/^## (\S+)\s*\(?([^)]*)\)?/);
        var note = line.match(/^- (.*)/);
        if (head) {
          if (open) html += "</ul></div>";
          html += '<div class="entry"><div class="ver">' + esc(head[1]) + '<span class="date">' + esc(niceDate(head[2]) || head[2]) + "</span></div><ul>";
          open = true;
        } else if (note && open) {
          html += "<li>" + inline(note[1]) + "</li>";
        }
      });
      if (open) html += "</ul></div>";
      if (html) list.innerHTML = html;
    })
    .catch(function () { /* keep the link to the list on GitHub */ });
})();
