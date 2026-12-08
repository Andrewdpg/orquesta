import test from "node:test";
import assert from "node:assert/strict";
import { POINTS_CAP, isRunning, nodePoints, capPoints } from "./points.ts";
import type { Activity, Agent, RunDetail } from "../../api";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const agent = (name: string, ready: boolean): Agent => ({ name, ready, last: "", no_activity: 0, files: [], commands: [] });

function activity(step: string, agents: Agent[], total: number | null): Activity {
  return {
    project: "p",
    job: "t",
    stage: "ready",
    cursor: 0,
    total_steps: null,
    step,
    no_activity: 0,
    total_agents: total,
    agents,
  };
}

const run = (name: string, session: string | null = name, closed = true): RunDetail => ({
  name,
  events: 0,
  tools: 0,
  errors: 0,
  last: "",
  cost_usd: 0,
  session,
  seconds: 0,
  rejections: 0,
  final_text: "",
  prompt: null,
  files: [],
  commands: [],
  when: null,
  closed,
  log: "",
});
const ready = { stage: "ready" as const, last_run: null };

test("a running step takes its points from the agents and fills the queue up to the total", () => {
  const agents = [...Array.from({ length: 9 }, (_, i) => agent(`a${i}`, true)), agent("active", false)];
  const points = nodePoints("write", activity("write", agents, 13), [run("01-write")], ready);
  assert.deepEqual(points, [...Array(9).fill("done"), "running", "queue", "queue", "queue"]);
});

test("a pending step has no points", () => {
  assert.deepEqual(nodePoints("review", activity("escribir", [agent("a", false)], 4), [], ready), []);
  assert.deepEqual(nodePoints("review", null, [], ready), []);
});

test("a done step has one point per session, not per run", () => {
  const runs = [run("01-research-a", "s1"), run("02-research-a", "s1"), run("03-research-b", "s2"), run("04-research-c", "s3")];
  assert.deepEqual(nodePoints("research", null, runs, ready), ["done", "done", "done"]);
});

test("in a halted job, the last run's session is the broken point", () => {
  const runs = [run("01-research-a", "s1"), run("02-research-b", "s2"), run("03-research-b", "s2")];
  assert.deepEqual(nodePoints("research", null, runs, { stage: "halted", last_run: "03-research-b" }), ["done", "broken"]);
  assert.deepEqual(nodePoints("research", null, runs, { stage: "ready", last_run: "03-research-b" }), ["done", "done"]);
});

test("without activity, a running step shows the unclosed session live", () => {
  const runs = [run("01-author", "s1"), run("02-follow-up", "s2", false)];
  assert.deepEqual(nodePoints("author", null, runs, ready, true), ["done", "running"]);
  assert.deepEqual(nodePoints("author", null, runs, ready), ["done", "done"]);
});

test("more than POINTS_CAP points are cut and the rest is counted", () => {
  const many = Array<"done">(POINTS_CAP + 5).fill("done");
  assert.deepEqual(capPoints(many), { viewing: many.slice(0, POINTS_CAP), more: 5 });
  assert.deepEqual(capPoints(["done", "queue"]), { viewing: ["done", "queue"], more: 0 });
});

test("when cutting, the broken and running points are not hidden in the \"+n\"", () => {
  const points = [...Array<"done">(POINTS_CAP + 3).fill("done"), "running" as const, "broken" as const];
  const { viewing, more } = capPoints(points);
  assert.equal(viewing.length, POINTS_CAP);
  assert.equal(more, 5);
  assert.ok(viewing.includes("broken") && viewing.includes("running"));
});

test("with unknown total, a running step shows only its agents", () => {
  assert.deepEqual(nodePoints("x", activity("x", [agent("a", true), agent("b", false)], null), [], ready), ["done", "running"]);
});

test("paused does not run even with activity", () => {
  assert.equal(isRunning("paused", false, activity("x", [agent("a", false)], 2)), false);
});
test("ready with stale activity does not run: the fan-out hung", () => {
  assert.equal(isRunning("ready", false, { ...activity("x", [agent("a", false)], 2), no_activity: 3600 }), false);
});
test("a UI operation running counts as running", () => {
  assert.equal(isRunning("ready", true, null), true);
});
test("a live lock counts as running even if the terminal took it", () => {
  const lock = { origin: "cli" as const, step: "review" as const, from: 0 };
  assert.equal(isRunning("author", false, null, lock), true);
  assert.equal(isRunning("author", false, null, null), false);
});
test("a terminal run with fresh activity runs", () => {
  assert.equal(isRunning("ready", false, { ...activity("x", [agent("a", false)], 2), no_activity: 20 }), true);
  assert.equal(isRunning("ready", false, null), false);
});
