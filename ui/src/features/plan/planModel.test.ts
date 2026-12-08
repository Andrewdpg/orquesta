import test from "node:test";
import assert from "node:assert/strict";
import { nameError, nodesFrom, defaultPlan, serialize, stepsOf, sync, withDeps, linked, unlinked } from "./planModel.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

test("the default plan declares where the author writes and includes a review", () => {
  const plan = JSON.parse(serialize(defaultPlan("claude-sonnet-5-5", ".")));
  const [author, review] = plan.steps;
  assert.deepEqual(author.writes, ["."]);
  assert.equal(review.shape, "review");
  assert.equal(review.session, "new");
  assert.deepEqual(review.depends_on, ["author"]);
});

test("editing a linear plan does not turn it into a DAG when saved", () => {
  const linear = [
    { name: "author", harness: "claude" as const, model: "m", session: "new" as const, task: "do", writes: ["."] },
    { name: "review", harness: "claude" as const, model: "m", session: "new" as const, task: "review", shape: "review" as const, writes: [".orquesta-review/t/revision/"] },
  ];
  const plan = JSON.parse(serialize(nodesFrom(linear, "m")));
  assert.equal(plan.steps[0].depends_on, undefined);
  assert.equal(plan.steps[1].depends_on, undefined);
});

test("after saving, the editor adopts the review step the backend added", () => {
  const linear = [
    { name: "author", harness: "claude" as const, model: "m", session: "new" as const, task: "do", writes: ["."] },
  ];
  const saved = JSON.stringify(nodesFrom(linear, "m"));
  const backendSteps = [
    { name: "author", harness: "claude" as const, model: "m", session: "new" as const, task: "do", writes: ["."] },
    { name: "review", harness: "claude" as const, model: "m", session: "new" as const, task: "review", shape: "review" as const, writes: [".orquesta-review/t/revision/"] },
  ];
  const next = sync(nodesFrom(linear, "m"), saved, backendSteps, "m");
  assert.ok(next);
  assert.equal(next.length, 2);
  assert.equal(next[1].name, "review");
});

test("connecting two steps of a plan that came as a chain keeps the chain and writes it", () => {
  const nodes = nodesFrom([{ name: "a" }, { name: "b" }, { name: "c" }], "m");
  const keyOf = (name: string) => nodes.find((n) => n.name === name)?.key ?? "";
  // `c` also comes after `a`: the plan is a graph now, and nothing the chain said is lost.
  const next = withDeps(nodes, keyOf("c"), [keyOf("b"), keyOf("a")]);
  const plan = JSON.parse(serialize(next)) as { steps: { name: string; depends_on: string[] }[] };
  assert.deepEqual(plan.steps.map((s) => [s.name, s.depends_on]), [["a", []], ["b", ["a"]], ["c", ["b", "a"]]]);
});

test("a template's steps name no model, and keep one the file did name", () => {
  const steps = [
    { name: "author", task: "{task}", session: "new" as const, writes: ["."], role: "fix" },
    { name: "review", task: "r", session: "new" as const, shape: "review" as const, writes: [".orquesta-review/review/"], model: "opus" },
  ];
  const nodes = nodesFrom(steps, "", true);
  const out = stepsOf(nodes, true);
  assert.equal("model" in out[0], false);
  assert.equal("harness" in out[0], false);
  assert.equal(out[0].role, "fix");
  assert.equal(out[1].model, "opus");
  // A plan's step, on the other hand, always says its agent and model.
  const plan = stepsOf(nodesFrom([{ name: "a" }], "m"));
  assert.deepEqual([plan[0].harness, plan[0].model], ["claude", "m"]);
});

test("a template may repeat a step name between steps that exclude each other, and only then", () => {
  const nodes = nodesFrom(
    [
      { name: "author", when: "tdd" },
      { name: "author", unless: "tdd" },
      { name: "review" },
    ] as never,
    "",
    true,
  );
  assert.equal(nameError(nodes[0], nodes, true), null);
  assert.equal(nameError(nodes[1], nodes, true), null);
  assert.ok(nameError(nodes[0], nodes), "a plan has no such exception");
  const twice = nodesFrom([{ name: "x", when: "a" }, { name: "x", when: "b" }] as never, "", true);
  assert.ok(nameError(twice[0], twice, true), "two options can be on together");
});

test("linking two steps adds the dependency, refuses a loop, and unlinking removes it", () => {
  const nodes = nodesFrom(
    [
      { name: "a", harness: "claude" as const, model: "m", session: "new" as const, task: "a", writes: ["."], depends_on: [] },
      { name: "b", harness: "claude" as const, model: "m", session: "new" as const, task: "b", writes: ["."], depends_on: ["a"] },
      { name: "c", harness: "claude" as const, model: "m", session: "new" as const, task: "c", writes: ["."], depends_on: [] },
    ],
    "m",
  );
  const [a, b, c] = nodes.map((n) => n.key);
  const withC = linked(nodes, b, c);
  assert.deepEqual(withC?.find((n) => n.key === c)?.deps, [b]);
  assert.equal(linked(nodes, b, a), null);
  assert.equal(linked(nodes, a, a), null);
  assert.deepEqual(unlinked(nodes, a, b).find((n) => n.key === b)?.deps, []);
}
);
