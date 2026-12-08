import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const read = (f: string) => readFileSync(join(import.meta.dirname, f), "utf8");
const css = read("../../styles/pulso.css");

// Why: these read the stylesheet because there is no DOM runner; each rule fixes a layout bug that happened
// (a ring clipped by a scrolling tab, a panel that did not scroll). Tests on JSX strings were dropped: a rename
// would break them without breaking behaviour.

test("a tab with two panes stops scrolling as a whole", () => {
  assert.match(css, /\.job-tab:has\(> \.panes\)\s*\{[^}]*overflow:\s*hidden/);
});
test("each pane of a list/detail tab scrolls on its own", () => {
  assert.match(css, /\.tab-split\.panes > :is\(\.tab-main, \.tab-side\)\s*\{[^}]*overflow-y:\s*auto/);
  assert.match(css, /\.panes \.changes-split > :is\(\.changes-list, \.changes-detail\)\s*\{[^}]*overflow-y:\s*auto/);
});

test("the whole job screen scrolls, with the tabs bar sticking to the top", () => {
  assert.match(css, /\.job-main\s*\{[^}]*overflow-y:\s*auto/);
  assert.match(css, /\.job-main > \.job-tab\s*\{[^}]*overflow:\s*visible/);
  assert.match(css, /\.job-tabs\s*\{[^}]*position:\s*sticky[^}]*top:\s*calc/);
  assert.match(css, /\.job-tab:has\(> \.panes\)\s*\{[^}]*height:\s*calc\(100vh/);
});
