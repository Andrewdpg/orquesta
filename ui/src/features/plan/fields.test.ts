import assert from "node:assert/strict";
import { test } from "node:test";
import { advancedFields, routes } from "./fields.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

test("a free agent step shows session and output shape", () => {
  assert.deepEqual(advancedFields({ name: "step-1" }), ["session", "shape"]);
});

test("an agent step that writes adds freezes and mutation", () => {
  assert.deepEqual(advancedFields({ name: "author", writes: ["src/"] }), ["session", "shape", "freezes", "mutation"]);
});

test("an instrument step adds measures, and one with measures too", () => {
  assert.deepEqual(advancedFields({ name: "m", instrument: true }), ["session", "shape", "measures"]);
  assert.deepEqual(advancedFields({ name: "m", measures: "instrument-x" }), ["session", "shape", "measures"]);
});

test("a research step adds research, even if it is still empty", () => {
  assert.deepEqual(advancedFields({ name: "i", researches: "propose-map" }), ["session", "shape", "research"]);
  assert.deepEqual(advancedFields({ name: "i", researches: "" }), ["session", "shape", "research"]);
});

test("a divergence step adds divergence with either of its two lists", () => {
  assert.deepEqual(advancedFields({ name: "d", divergence: ["a", "b"] }), ["session", "shape", "divergence"]);
  assert.deepEqual(advancedFields({ name: "d", map_divergence: [] }), ["session", "shape", "divergence"]);
});

test("your approval has no advanced fields", () => {
  assert.deepEqual(advancedFields({ name: "ok", approves: "author" }), []);
});

test("routes are split by comma or line break and trimmed", () => {
  assert.deepEqual(routes(" docs/ , src\n\n/abs/x ,"), ["docs/", "src", "/abs/x"]);
  assert.deepEqual(routes("  "), []);
});
