import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const css = readFileSync(join(import.meta.dirname, "../styles/pulso.css"), "utf8");
const read = (f: string) => readFileSync(join(import.meta.dirname, f), "utf8");

test("the job tabs share one indicator that slides", () => {
  assert.match(read("../features/job/JobTabs.tsx"), /useIndicator\(/);
  assert.match(css, /\.slider-ready::after\s*\{[^}]*transition:[^}]*var\(--ease\)/);
  assert.match(css, /\.slider::after\s*\{[^}]*translateX\(var\(--ind-x/);
});
test("lists enter with one shared animation that follows the tokens", () => {
  assert.match(css, /@keyframes row-in\b/);
  assert.match(css, /\.act-row,[^{]*\{[^}]*animation:\s*row-in var\(--t-base\) var\(--ease\)/);
});
test("a button gives pressed feedback", () => {
  assert.match(css, /button:active:not\(:disabled\)[^{]*\{[^}]*scale/);
});

test("buttons never fall back to the browser's own border", () => {
  assert.match(css, /:where\(button\)\s*\{\s*border:\s*0/);
});

test("buttons on tonal cards get a step more than the card", () => {
  assert.match(css, /:is\(\.provider-card[^)]*\) \.button:not\(\.primary, \.dark\)\s*\{\s*background:\s*var\(--surface-raised\)/);
});

test("every segmented group slides its pill", () => {
  for (const f of ["../features/job/ActivityTab.tsx", "../features/job/Changes.tsx", "../features/navigation/NavBar.tsx", "../features/project/NewProject.tsx", "../features/chat/IntentChips.tsx"]) {
    assert.match(read(f), /<Segmented\b/, f);
  }
  assert.match(css, /\.slider-pill\.slider-ready::before\s*\{[^}]*var\(--ease\)/);
});
