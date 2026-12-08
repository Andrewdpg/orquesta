import test from "node:test";
import assert from "node:assert/strict";
import { chainLocked, checkIntent, conditionOf, intentDefinition, intentDoc, newIntentDefinition, removeOption, renameOption, shown, withCondition } from "./intentModel.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

// Build as the engine has it: an option that turns steps on and off, and two steps with one name.
const BUILD = {
  label: "Build",
  description: "Make a change",
  requires: "tests",
  options: { tdd: { label: "Tests first", description: "A failing test first" } },
  steps: [
    { name: "tests", when: "tdd", session: "new", task: "t: {task}", writes: ["."], instrument: true },
    { name: "author", unless: "tdd", session: "new", task: "{task}", writes: ["."] },
    { name: "author", when: "tdd", session: "new", task: "{task}", writes: ["."], measures: "tests" },
    { name: "review", role: "review", session: "new", task: "r: {task}", shape: "review", writes: [".orquesta-review/review/"] },
  ],
};

test("what the server gave comes back as it was, without the page knowing the format", () => {
  const doc = intentDoc(BUILD);
  assert.ok(doc);
  assert.deepEqual(intentDefinition(doc), BUILD);
  assert.equal(checkIntent(doc), null);
});

test("the plan with an option on is the plan of the engine: steps in or out, the chain among those that are in", () => {
  const doc = intentDoc(BUILD)!;
  const names = (view: string[]) => shown(doc.nodes, view).map((n) => n.name);
  assert.deepEqual(names([]), ["author", "review"]);
  assert.deepEqual(names(["tdd"]), ["tests", "author", "review"]);
  const chain = shown(doc.nodes, ["tdd"]);
  assert.deepEqual(chain.map((n) => n.deps.length), [0, 1, 1]);
  assert.equal(chain[1].deps[0], chain[0].key);
  assert.ok(chainLocked(doc.nodes), "a chain with conditions is not connected by hand");
  assert.equal(chainLocked(intentDoc(newIntentDefinition("Q"))!.nodes), false);
});

test("a step's inclusion is always, with an option or without it", () => {
  const doc = intentDoc(BUILD)!;
  assert.deepEqual(conditionOf(doc.nodes[0]), { kind: "when", option: "tdd" });
  assert.deepEqual(conditionOf(doc.nodes[1]), { kind: "unless", option: "tdd" });
  assert.deepEqual(conditionOf(doc.nodes[3]), { kind: "always" });
  const flipped = withCondition(doc.nodes[0].extra, { kind: "unless", option: "tdd" });
  assert.deepEqual([flipped.when, flipped.unless], [undefined, "tdd"]);
  assert.equal("when" in withCondition(doc.nodes[0].extra, { kind: "always" }), false);
});

test("renaming an option follows its steps, and removing it leaves them in the plan", () => {
  const doc = intentDoc(BUILD)!;
  const renamed = renameOption(doc, "tdd", "tests-first");
  const out = intentDefinition(renamed) as { options: Record<string, unknown>; steps: { when?: string; unless?: string }[] };
  assert.deepEqual(Object.keys(out.options), ["tests-first"]);
  assert.deepEqual(out.steps.map((s) => s.when ?? s.unless), ["tests-first", "tests-first", "tests-first", undefined]);
  const gone = intentDefinition(removeOption(doc, "tdd")) as { options?: unknown; steps: { when?: string; unless?: string }[] };
  assert.equal(gone.options, undefined);
  assert.ok(gone.steps.every((s) => s.when === undefined && s.unless === undefined));
});

test("the plain mistakes are said before the server is asked", () => {
  const doc = intentDoc(BUILD)!;
  assert.match(checkIntent({ ...doc, label: " " }) ?? "", /name/i);
  assert.match(checkIntent({ ...doc, options: [{ name: "Bad Name", label: "x", description: "" }] }) ?? "", /Bad Name/);
  assert.match(checkIntent({ ...doc, options: [{ name: "a", label: "", description: "" }] }) ?? "", /a/);
  assert.ok(checkIntent({ ...doc, options: [...doc.options, ...doc.options] }));
  assert.equal(intentDoc({ label: "x" }), null);
  assert.equal(intentDoc("steps: nope"), null);
});

test("a new intent is the smallest that meets the floor: someone writes and a review looks", () => {
  const def = newIntentDefinition("Hotfix") as { steps: { name: string; shape?: string; writes: string[] }[] };
  assert.deepEqual(def.steps.map((s) => s.name), ["author", "review"]);
  assert.equal(def.steps[1].shape, "review");
  assert.ok(def.steps[1].writes.length > 0);
  assert.equal(checkIntent(intentDoc(def)!), null);
});
