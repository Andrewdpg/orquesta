import test from "node:test";
import assert from "node:assert/strict";
import { checkJourney, descendants, journeyDefinition, journeyDoc } from "./journeyModel.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const linear = { description: "d", jobs: [{ name: "design", intent: "investigate", task: "How? {task}" }, { name: "impl", intent: "build", options: ["tdd"] }] };
const branching = {
  jobs: [
    { name: "contracts", intent: "build" },
    { name: "front", intent: "build", after: ["contracts"] },
    { name: "back", intent: "build", after: ["contracts"] },
    { name: "docs", intent: "build", after: ["front", "back"] },
  ],
};

test("a linear journey round-trips without writing after", () => {
  assert.deepEqual(journeyDefinition(journeyDoc(linear)!), linear);
});

test("a branching journey keeps its after, and a job with no after follows the previous one", () => {
  const doc = journeyDoc(branching)!;
  assert.deepEqual(doc.jobs.map((j) => j.after), [[], ["j0"], ["j0"], ["j1", "j2"]]);
  // `front` names the job before it, which is what no `after` already says: it is written without it.
  const plain = { jobs: branching.jobs.map((j) => (j.name === "front" ? { name: "front", intent: "build" } : j)) };
  assert.deepEqual(journeyDefinition(doc), plain);
});

test("a job that starts from none, not the previous one, says so", () => {
  const def = { jobs: [{ name: "a", intent: "build" }, { name: "b", intent: "build", after: [] }] };
  assert.deepEqual(journeyDefinition(journeyDoc(def)!), def);
});

test("renaming a job follows the jobs that start from it", () => {
  const doc = journeyDoc(branching)!;
  doc.jobs[0].name = "api";
  const out = journeyDefinition(doc) as { jobs: { name: string; after?: string[] }[] };
  assert.deepEqual(out.jobs[1].after, undefined);
  assert.deepEqual(out.jobs[3].after, ["front", "back"]);
});

test("jobs are written after the ones they start from", () => {
  const doc = journeyDoc(branching)!;
  doc.jobs[0].after = ["j3"];
  assert.equal(checkJourney(doc), "These jobs start from each other: a journey cannot go in circles.");
  const doc2 = journeyDoc(branching)!;
  doc2.jobs.push({ key: "x", name: "first", intent: "build", task: "", options: [], after: [] });
  doc2.jobs[1].after = ["x"];
  const names = (journeyDefinition(doc2) as { jobs: { name: string }[] }).jobs.map((j) => j.name);
  assert.ok(names.indexOf("first") < names.indexOf("front"));
});

test("descendants and plain mistakes", () => {
  const doc = journeyDoc(branching)!;
  assert.deepEqual([...descendants(doc.jobs, "j1")], ["j3"]);
  doc.jobs[1].name = "Bad Name";
  assert.match(checkJourney(doc) ?? "", /Bad Name/);
  assert.equal(journeyDoc({ steps: [] }), null);
});
