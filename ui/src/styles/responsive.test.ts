import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const css = readFileSync(join(import.meta.dirname, "pulso.css"), "utf8");

test("the shell stacks under 900 px, not 760", () => {
  assert.match(css, /@media \(max-width: 900px\) \{\s*\.app\.app-bar \{ grid-template-columns: minmax\(0, 1fr\)/);
  assert.match(css, /@media \(min-width: 901px\) \{\s*\.state \{/);
});
test("the mobile menu is an overlay, not an accordion that pushes the page", () => {
  assert.match(css, /\.bar-body \{[^}]*position: absolute[^}]*\}/);
  assert.match(css, /\.bar\.open \.bar-body \{[^}]*display: block/);
});

const rule = (sel: string) => css.match(new RegExp(`(?:^|\\n)${sel.replace(/[.\\[\]()*+?^$|]/g, "\\$&")}\\s*\\{([^}]*)\\}`))?.[1] ?? "";

test("side columns wrap instead of holding a fixed width", () => {
  for (const sel of [".home-aside", ".summary", ".templates-lists", ".tab-side"]) {
    assert.doesNotMatch(rule(sel), /(?:^|[;\s])width:\s*3\d\d px/, `${sel} keeps a fixed width`);
    assert.match(rule(sel), /flex:\s*1 1 \d+px/, `${sel} needs a flex-basis`);
  }
  for (const sel of [".home.home-split", ".flow-row", ".templates-body", ".tab-split"]) assert.match(rule(sel), /flex-wrap:\s*wrap/, `${sel} must wrap`);
});
test("padding is fluid", () => {
  assert.match(readFileSync(join(import.meta.dirname, "tokens.css"), "utf8"), /--pad:\s*clamp\(/);
  assert.match(rule(".home.home-split"), /var\(--pad\)/);
  assert.match(rule(".home"), /var\(--pad\)/);
});
test("the details grid reflows by itself", () => {
  assert.match(rule(".details-grid"), /repeat\(auto-fit, minmax\(240px, 1fr\)\)/);
});
test("the two-pane layouts stack under 1000 px", () => {
  assert.match(css, /@media \(max-width: 1000px\) \{\s*\.job-tab:has\(> \.panes\)/);
  assert.match(css, /@media \(max-width: 1100px\) \{\s*\.tpl-editor/);
});

test("headers wrap instead of overflowing", () => {
  assert.match(rule(".project .head"), /flex-wrap:\s*wrap/);
  assert.doesNotMatch(rule(".project .head h1"), /white-space:\s*nowrap/);
  assert.match(rule(".project .head-actions"), /flex-wrap:\s*wrap/);
  assert.match(rule(".head-title .act"), /flex-wrap:\s*wrap/);
  assert.match(rule(".templates-detail-head"), /flex-wrap:\s*wrap/);
});
test("job rows become two lines on narrow screens", () => {
  assert.match(css, /@media \(max-width: 1000px\) \{\s*\.job-head \{ display: none; \}\s*\.job \{[^}]*grid-template-columns:\s*minmax\(0, 1fr\) auto/);
});

test("touch screens get 44 px targets", () => {
  const m = css.match(/@media \(pointer: coarse\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
  assert.match(m, /min-height:\s*44px/);
  for (const t of ["button", ".button", "select", ".job-tabs button"]) assert.ok(m.includes(t), `${t} missing from the coarse-pointer block`);
});

test("the graph legend sits at the bottom, never on the minimap", () => {
  assert.match(rule(".legend"), /bottom:\s*6px/);
  assert.doesNotMatch(rule(".legend"), /top:\s*12px/);
});
