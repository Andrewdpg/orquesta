import assert from "node:assert/strict";
import { test } from "node:test";
import type { GrowthRecord, Graph as PlanGraph, CombinationStep, Row } from "../../api";
import { doneSteps } from "../job/steps.ts";
import { setLocale } from "../../i18n/index.ts";
import { graphOf, requestedBy } from "./graph.ts";

setLocale("en");

const job = {
  job: "t",
  stage: "run",
  harness: "claude",
  model: "m",
  task: "do something",
  cursor: 2,
  approval: null,
  runs: 2,
  cost_usd: 0,
  runs_without_cost_data: 0,
  seconds: 0,
  rejections: 0,
  last_run: null,
  in_progress: null,
  lock: null,
  project: "p",
} as Row;

const author: CombinationStep = { name: "author", task: "do something", writes: ["."] };
const review: CombinationStep = { name: "review", shape: "review", writes: [".orquesta-review/t/"] };
const simple: PlanGraph = {
  mode: "lineal",
  dependencies: { author: [], review: ["author"] },
  waves: [["author"], ["review"]],
  max_width: 1,
  errors: [],
};

test("a plan with author and review is drawn with only its steps, no synthetic nodes", () => {
  const g = graphOf(job, [author, review], null, [], simple, null, null);
  assert.deepEqual(g.nodes.map((n) => n.itemKey), ["author", "review"]);
  assert.deepEqual(g.waves, [["author"], ["review"]]);
  assert.deepEqual(g.dependencies, { author: [], review: ["author"] });
});

test("without a plan it invents no author, review, or fix", () => {
  const g = graphOf({ ...job, cursor: 0 }, [], null, [], null, null, null);
  assert.deepEqual(g.nodes, []);
  assert.deepEqual(g.waves, []);
  assert.deepEqual(g.dependencies, {});
});

test("done steps come from the plan state, not from the proposal's new length", () => {
  const dag = { nodes: { author: { state: "done" as const }, review: { state: "pending" as const } } };
  assert.deepEqual(doneSteps({ ...job, cursor: 4 }, [author, review], dag), ["author"]);
  assert.deepEqual(doneSteps({ ...job, cursor: 1 }, [author, review], null), ["author"]);
});

const growths: GrowthRecord[] = [
  { asked: "author", why: "need to research", steps: ["research"], outcome: "applied", unix: 1 },
  { asked: "author", why: "need to write", steps: ["write-more"], outcome: "pending", unix: 2 },
];

test("requestedBy finds who asked for a step in the growth records", () => {
  assert.equal(requestedBy({ name: "research" }, growths)?.asked, "author");
  assert.equal(requestedBy("write-more", growths)?.why, "need to write");
  assert.equal(requestedBy({ name: "review" }, growths), null);
});

test("the node adds who requested it and keeps the why as its title", () => {
  const research: CombinationStep = { name: "research", task: "research", writes: [".orquesta-investigacion/"] };
  const g = graphOf(job, [author, research, review], null, [], simple, null, null, growths);
  const node = g.nodes.find((n) => n.itemKey === "research");
  assert.match(node?.sub ?? "", /requested by “author”/);
  assert.equal(node?.whyText, "need to research");
});

test("spanish: node texts come out in Spanish, with plural approaches", () => {
  setLocale("es");
  try {
    const one: CombinationStep = { name: "d", task: "d", writes: [], divergence: ["a"] };
    const g = graphOf({ ...job, cursor: 0 }, [author, one], null, [], null, null, null);
    const node = g.nodes.find((n) => n.itemKey === "d");
    assert.equal(node?.title, "Divergencia");
    assert.equal(node?.sub, "1 enfoque");
  } finally {
    setLocale("en");
  }
});
