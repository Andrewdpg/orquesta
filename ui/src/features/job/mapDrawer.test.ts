import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const read = (f: string) => readFileSync(join(import.meta.dirname, f), "utf8");
const css = read("../../styles/pulso.css");

test("a record's questions are a plain list", () => {
  assert.match(css, /\.rec-questions\s*\{[^}]*list-style:\s*none/);
});

test("the step panel is as tall as the graph and only its body scrolls", () => {
  assert.match(css, /\.flow-row > \.panel\s*\{[^}]*contain:\s*size/);
  assert.match(css, /\.panel-scroll\s*\{[^}]*overflow-y:\s*auto/);
});

test("area rows carry their numbers under the name", () => {
  assert.match(css, /\.sa\s*\{[^}]*display:\s*grid/);
});
