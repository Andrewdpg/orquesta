/*
  Responsive audit. Paste in the browser console of the dev UI (`npm run dev`, signed in), or run it
  through a browser tool. A window cannot always be resized, so each width is an iframe of that width:
  media queries inside it answer to the iframe, which is what a narrower window would do.

    await __discover();            // finds the first project and its first job
    await __chunk(768);            // one width: a line per screen
    // widths worth checking: 1280, 1024, 768, 390

  Each line: hs = horizontal overflow in px (≤ 0 is fine: a negative number is the scrollbar),
  main = width of the content area, small = controls under 36 px, over = elements past the viewport edge.
*/
window.__mk = (w, h, hash = "") =>
  new Promise((res) => {
    document.body.innerHTML = "";
    const f = document.createElement("iframe");
    f.src = "/" + hash;
    f.style.cssText = `width:${w}px;height:${h}px;border:0`;
    document.body.appendChild(f);
    f.onload = () => setTimeout(() => res(f), 1800);
  });

window.__audit = (f) => {
  const w = f.contentWindow, d = f.contentDocument, iw = w.innerWidth;
  const sel = (e) => e.tagName.toLowerCase() + (e.className && typeof e.className === "string" ? "." + e.className.trim().split(/\s+/).slice(0, 2).join(".") : "");
  const over = [], small = [];
  for (const e of d.body.querySelectorAll("*")) {
    const cs = w.getComputedStyle(e);
    if (cs.position === "fixed" || cs.display === "none" || cs.visibility === "hidden") continue;
    const r = e.getBoundingClientRect();
    if (!r.width) continue;
    if (r.right > iw + 1 && !e.closest(".job-tabs, pre, code, .canvas")) over.push(sel(e) + " " + Math.round(r.right));
    if (["BUTTON", "A", "INPUT", "SELECT", "TEXTAREA"].includes(e.tagName) && e.type !== "checkbox" && (r.height < 36 || r.width < 36)) small.push(sel(e) + " " + Math.round(r.width) + "x" + Math.round(r.height));
  }
  const main = d.querySelector(".main, .job-main, .home, .body");
  return { hs: d.documentElement.scrollWidth - iw, main: main ? Math.round(main.getBoundingClientRect().width) : null, over: [...new Set(over)].slice(0, 4), small: new Set(small).size };
};

window.__discover = async () => {
  const f = await __mk(1280, 800);
  const d = f.contentDocument;
  [...d.querySelectorAll(".bar button")].find((b) => b.className.includes("it") && b.querySelector(".pt"))?.click();
  await new Promise((r) => setTimeout(r, 1200));
  const project = f.contentWindow.location.hash.replace("#/p/", "");
  const job = d.querySelector(".job .t")?.firstChild?.textContent;
  const P = project, J = job;
  window.__routes = [
    ["home", "#/"], ["project", `#/p/${P}`],
    ["job-flow", `#/p/${P}/t/${J}`], ["job-activity", `#/p/${P}/t/${J}`, "activity"], ["job-files", `#/p/${P}/t/${J}`, "files"],
    ["job-questions", `#/p/${P}/t/${J}`, "questions"], ["job-details", `#/p/${P}/t/${J}`, "details"],
    ["journey", `#/p/${P}/t/${J}/journey`], ["templates", `#/p/${P}/templates`], ["settings", `#/p/${P}/settings`], ["providers", "#/providers"],
  ];
  return { project, job };
};

window.__chunk = async (w) => {
  const out = [];
  for (const [name, hash, tab] of window.__routes) {
    const f = await __mk(w, 900, hash);
    if (tab) {
      f.contentDocument.getElementById("job-tab-" + tab)?.click();
      await new Promise((r) => setTimeout(r, 700));
    }
    const a = __audit(f);
    out.push(`${name}@${w}: hs=${a.hs} main=${a.main} small=${a.small} over=${a.over.join(" | ")}`);
  }
  return out;
};
