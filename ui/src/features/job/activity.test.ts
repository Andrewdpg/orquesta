import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const read = (f: string) => readFileSync(join(import.meta.dirname, f), "utf8");
const css = read("../../styles/pulso.css");

test("a run row is left-aligned and borderless", () => {
  assert.match(css, /\.act-row\s*\{[^}]*text-align:\s*left/);
  assert.doesNotMatch(css, /\.act-row\s*\{[^}]*border:\s*[1-9]/);
});
test("the drawer is fixed to the right edge", () => {
  assert.match(css, /\.drawer\s*\{[^}]*position:\s*fixed[^}]*right:\s*0/);
});

test("the strips carry no outline", () => {
  for (const sel of [".what-next", ".decision"]) {
    const m = css.match(new RegExp(`(?:^|\\n)\\${sel}\\s*\\{([^}]*)\\}`));
    assert.ok(m, `${sel} rule not found`);
    assert.doesNotMatch(m![1], /border:\s*[1-9]/, `${sel} still has a border`);
  }
  assert.match(css, /\.what-next\s*\{[^}]*flex-wrap:\s*wrap[^}]*align-items:\s*center/);
});

test("a step's facts are a label-above-value grid, not a two-column list", () => {
  assert.match(css, /\.step-facts\s*\{[^}]*repeat\(auto-fit,\s*minmax\(/);
  assert.doesNotMatch(css, /\.step-facts dd\s*\{[^}]*text-align:\s*right/);
});

test("graph nodes are tonal: no outlines", () => {
  for (const sel of [".node", ".node.running", ".node.wait", ".node.broken", ".node.gate.pending", ".node .handle", ".canvas-controls button", ".wave.parallel", ".job-screen .btn"]) {
    const esc = sel.replace(/[.\[\]]/g, "\\$&");
    const m = css.match(new RegExp(`(?:^|\\n)${esc}\\s*\\{([^}]*)\\}`));
    assert.ok(m, `${sel} rule not found`);
    assert.doesNotMatch(m![1], /border(-color)?:\s*[^0n\s]/, `${sel} still has a border`);
  }
});

test("the job totals strip lays out its cells in an auto-fit grid", () => {
  assert.match(css, /\.job-totals\s*\{[^}]*grid-template-columns:\s*repeat\(auto-fit/);
});
