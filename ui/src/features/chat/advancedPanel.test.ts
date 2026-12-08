import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const read = (f: string) => readFileSync(join(import.meta.dirname, f), "utf8");
const css = read("../../styles/pulso.css");

test("the scope block (.box-scope) is a tile like the other sections", () => {
  assert.match(css, /\.box-scope\s*\{[^}]*background:\s*var\(--surface-sunken\)[^}]*padding:/);
});
test("the advanced popover keeps its own padding over the generic .pop", () => {
  assert.match(css, /\.box-panel\.pop\s*\{[^}]*padding:\s*14px/);
});
test("a live run is tinted, not ringed (a ring is clipped by the scrolling tab)", () => {
  assert.doesNotMatch(css, /\.run-card\.live\s*\{[^}]*box-shadow/);
});
test("home job rows and journey pills carry no border", () => {
  for (const sel of [".job", ".journey-pill", ".journey-pill.add", ".journey-pill.here", ".job.broken small"]) {
    const m = css.match(new RegExp(`(?:^|\\n)${sel.replace(/[.]/g, "\\.")}\\s*\\{([^}]*)\\}`));
    assert.ok(m, `${sel} rule not found`);
    assert.doesNotMatch(m![1], /border:\s*(?!0|none)[^;]*solid|border:\s*[^;]*dashed/, `${sel} still has a border`);
  }
});

test("a segmented control wraps inside its tile instead of overflowing", () => {
  assert.match(css, /\.box-panel \.box-seg\s*\{[^}]*flex-wrap:\s*wrap[^}]*max-width:\s*100%/);
  assert.match(css, /\.box-seg button\s*\{[^}]*flex:\s*1 1 auto/);
});
