import assert from "node:assert/strict";
import { test } from "node:test";
import type { Project, Row } from "../../api";
import { blockedBy, component, intentLabel, layout, leaves, neighbors, tone } from "./journey.ts";

const row = (project: string, job: string, part_of: { project: string; job: string }[] = [], extra: Partial<Row> = {}) =>
  ({ project, job, stage: "ready", part_of, in_progress: null, lock: null, ...extra }) as unknown as Row;
const project = (id: string, jobs: Row[]) => ({ id, jobs }) as unknown as Project;

test("the neighbors of a job are the ones it continues and the ones that continue it, in any project", () => {
  const projects = [
    project("a", [row("a", "base"), row("a", "mid", [{ project: "a", job: "base" }]), row("a", "end", [{ project: "a", job: "mid" }])]),
    project("b", [row("b", "other", [{ project: "a", job: "mid" }, { project: "a", job: "gone" }])]),
  ];
  const n = neighbors(projects, { project: "a", job: "mid" });
  assert.deepEqual(n.from.map((x) => x.job), ["base"]);
  assert.deepEqual(n.follows.map((x) => `${x.project}/${x.job}`).sort(), ["a/end", "b/other"]);
  // An origin that is not in the workspace stays as a pill without state.
  const o = neighbors(projects, { project: "b", job: "other" });
  assert.deepEqual(o.from.map((x) => [x.job, x.row === null]), [["mid", false], ["gone", true]]);
  assert.deepEqual(neighbors(projects, { project: "a", job: "base" }).from, []);
});

test("a pill is colored by what the job is doing", () => {
  assert.equal(tone(null), "idle");
  assert.equal(tone(row("a", "x", [], { stage: "approved" })), "approved");
  assert.equal(tone(row("a", "x", [], { stage: "halted" })), "halted");
  assert.equal(tone(row("a", "x", [], { lock: {} as never })), "running");
  assert.equal(tone(row("a", "x")), "idle");
});

test("the whole journey is every job reachable in either direction, once", () => {
  const projects = [
    project("a", [
      row("a", "root"),
      row("a", "left", [{ project: "a", job: "root" }]),
      row("a", "right", [{ project: "a", job: "root" }]),
      row("a", "join", [{ project: "a", job: "left" }, { project: "a", job: "right" }]),
      row("a", "alone"),
    ]),
  ];
  const names = (here: string) => component(projects, { project: "a", job: here }).map((r) => r.job).sort();
  assert.deepEqual(names("join"), ["join", "left", "right", "root"]);
  assert.deepEqual(names("root"), ["join", "left", "right", "root"]);
  assert.deepEqual(names("alone"), ["alone"]);
});

test("a job goes one column after the furthest job it continues", () => {
  const jobs = [
    row("a", "root"),
    row("a", "left", [{ project: "a", job: "root" }]),
    row("a", "join", [{ project: "a", job: "left" }, { project: "a", job: "root" }]),
    row("a", "other", [{ project: "z", job: "outside" }]),
  ];
  const l = layout(jobs);
  assert.deepEqual(l.waves, [["a/root", "a/other"], ["a/left"], ["a/join"]]);
  assert.deepEqual(l.dependencies["a/join"], ["a/left", "a/root"]);
  // An origin outside the journey draws no edge.
  assert.deepEqual(l.dependencies["a/other"], []);
});

test("a cycle in a hand-edited disk does not hang the layout", () => {
  const a = row("a", "a", [{ project: "a", job: "b" }]);
  const b = row("a", "b", [{ project: "a", job: "a" }]);
  assert.equal(layout([a, b]).waves.flat().length, 2);
});

test("only a plan waiting for approval is blocked by a halted origin", () => {
  const origins = [{ job: "a", halted: true }, { job: "b", halted: false }, { job: "c", halted: true }] as never;
  const waiting = { action: "approve_combination" } as never;
  assert.deepEqual(blockedBy(origins, waiting), ["a", "c"]);
  assert.deepEqual(blockedBy(origins, { action: "approve_job" } as never), []);
  assert.deepEqual(blockedBy(origins, null), []);
  assert.deepEqual(blockedBy([{ job: "b", halted: false }] as never, waiting), []);
});

test("only approved jobs that nothing continues get a «what next» node", () => {
  const jobs = [
    row("a", "base", [], { stage: "approved" }),
    row("a", "mid", [{ project: "a", job: "base" }], { stage: "approved" }),
    row("a", "wip", [{ project: "a", job: "mid" }], { stage: "ready" }),
    row("a", "side", [{ project: "a", job: "base" }], { stage: "approved" }),
  ];
  assert.deepEqual(leaves(jobs).map((r) => r.job), ["side"]);
});

test("a job says the intent it started from: translated if built in, by name if the project's own, nothing if made by hand", () => {
  const texts = { build: "Construir" };
  assert.equal(intentLabel("build", texts), "Construir");
  assert.equal(intentLabel("hotfix", texts), "hotfix");
  assert.equal(intentLabel(undefined, texts), null);
});
