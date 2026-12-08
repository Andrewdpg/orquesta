import assert from "node:assert/strict";
import { test } from "node:test";
import type { IntentView } from "../../api";
import { effective, labelOf, offeredAfter, stepsFor, usable } from "./intents.ts";

const step = (name: string, extra: Partial<IntentView["steps"][number]> = {}) =>
  ({ name, kind: "work", task: null, when: null, unless: null, role: null, by_policy: null, ...extra }) as IntentView["steps"][number];
const intent = (name: string, extra: Partial<IntentView> = {}) =>
  ({ name, label: name, description: "", built_in: true, options: [], steps: [], requires: null, fallback: null, degrades_to: null, error: null, ...extra }) as IntentView;

test("an intent with an error is no chip", () => {
  assert.deepEqual(usable([intent("build"), intent("bad", { error: "x" })]).map((i) => i.name), ["build"]);
});

test("the steps follow the options: `when` needs its option, `unless` needs it off", () => {
  const build = intent("build", {
    steps: [step("tests", { when: "tdd" }), step("author", { unless: "tdd" }), step("author", { when: "tdd" }), step("review")],
  });
  assert.deepEqual(stepsFor(build, []).map((s) => s.name), ["author", "review"]);
  assert.deepEqual(stepsFor(build, ["tdd"]).map((s) => s.name), ["tests", "author", "review"]);
});

test("an intent that needs what the project lacks is shown as its fallback", () => {
  const build = intent("build");
  const fix = intent("fix", { requires: "tests", fallback: "build", degrades_to: "build" });
  assert.equal(effective([build, fix], fix).name, "build");
  assert.equal(effective([build, fix], build).name, "build");
  // Without the fallback available, it stays as it is: the engine will refuse it with the reason.
  assert.equal(effective([fix], fix).name, "fix");
});

test("a built-in intent is named in the person's language; one of their own keeps the template's label", () => {
  const texts = { build: "Construir" };
  assert.equal(labelOf({ name: "build", label: "Build", built_in: true }, texts), "Construir");
  assert.equal(labelOf({ name: "build", label: "Mi build", built_in: false }, texts), "Mi build");
  assert.equal(labelOf({ name: "other", label: "Other", built_in: true }, texts), "Other");
});

test("what a template suggests goes first and the first suggestion is highlighted; unknown names are skipped", () => {
  const all = [{ name: "build" }, { name: "fix" }, { name: "investigate" }];
  const r = offeredAfter(all, ["ghost", "investigate", "build"]);
  assert.deepEqual(r.list.map((i) => i.name), ["investigate", "build", "fix"]);
  assert.equal(r.highlighted, "investigate");
  assert.equal(offeredAfter(all, []).highlighted, null);
});
