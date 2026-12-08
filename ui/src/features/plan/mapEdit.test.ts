import test from "node:test";
import assert from "node:assert/strict";
import { splitArea, addArea, agentSummary, atOnce, areaSlug, mergeAreas, origins, removeAreas, setAgent, updateArea, validAreaName } from "./mapEdit.ts";
import type { Map, MapArea } from "../../api";

const area = (name: string, extra: Partial<MapArea> = {}): MapArea => ({
  name,
  decision: "research",
  why: `why ${name}`,
  questions: [`q ${name}`],
  from: [],
  agent: null,
  ...extra,
});
const map = (...areas: MapArea[]): Map => ({ areas });

test("a name is lowercase letters, digits and single hyphens", () => {
  assert.equal(validAreaName("pricing-fees"), true);
  for (const bad of ["Pricing", "a b", "-a", "a-", "a--b", ""]) assert.equal(validAreaName(bad), false, bad);
  assert.equal(areaSlug("  Precios & Comisión "), "precios-comision");
});

test("removing keeps at least one area", () => {
  const m = map(area("a"), area("b"));
  assert.deepEqual(removeAreas(m, ["a"]).areas.map((a) => a.name), ["b"]);
  assert.equal(removeAreas(m, ["a", "b"]), m);
});

test("merging joins questions, why and origins into the first area", () => {
  const m = map(
    area("a", { from: ["actors"], agent: { model: "x" } }),
    area("b", { from: ["risks", "actors"], agent: { model: "x" } }),
    area("c"),
  );
  const r = mergeAreas(m, ["a", "b"]);
  assert.deepEqual(r.areas.map((a) => a.name), ["a", "c"]);
  assert.deepEqual(r.areas[0].questions, ["q a", "q b"]);
  assert.equal(r.areas[0].why, "why a why b");
  assert.deepEqual(r.areas[0].from, ["actors", "risks"]);
  assert.deepEqual(r.areas[0].agent, { model: "x" }, "the same agent stays");
  assert.equal(mergeAreas(map(area("a"), area("b", { agent: { model: "y" } })), ["a", "b"]).areas[0].agent, null, "different agents go back to the step's");
  assert.equal(mergeAreas(m, ["a"]), m, "one area is nothing to merge");
});

test("adding needs a free valid name and a question", () => {
  const m = map(area("a"));
  assert.equal(addArea(m, "a", "", "q?"), null);
  assert.equal(addArea(m, "Bad Name", "", "q?"), null);
  assert.equal(addArea(m, "b", "", "  "), null);
  assert.deepEqual(addArea(m, "b", " why ", " q? ")?.areas[1], { name: "b", decision: "research", why: "why", questions: ["q?"], from: [], agent: null });
});

test("one agent for several areas, or back to the step's", () => {
  const m = map(area("a"), area("b"), area("c"));
  const r = setAgent(m, ["a", "c"], { model: "haiku" });
  assert.deepEqual(r.areas.map((a) => a.agent?.model ?? null), ["haiku", null, "haiku"]);
  assert.equal(setAgent(r, ["a"], null).areas[0].agent, null);
});

test("an update touches one area and the origins list is the sorted union", () => {
  const m = map(area("a", { from: ["risks"] }), area("b", { from: ["actors", "risks"] }));
  assert.equal(updateArea(m, "b", { why: "new" }).areas[1].why, "new");
  assert.equal(updateArea(m, "b", { why: "new" }).areas[0].why, "why a");
  assert.deepEqual(origins(m), ["actors", "risks"]);
});

test("the summary counts who researches what: the area's own agent or the default, most used first", () => {
  const m = map(
    area("a"),
    area("b"),
    area("c", { agent: { model: "sonnet" } }),
    area("d", { decision: "not_applicable" }),
  );
  assert.deepEqual(agentSummary(m, "haiku"), [["haiku", 2], ["sonnet", 1]]);
});

test("the areas researched at once are the cap, or fewer if there are fewer areas to research", () => {
  const m = map(area("a"), area("b"), area("c"), area("d", { decision: "not_applicable" }));
  assert.equal(atOnce(m, 2), 2);
  assert.equal(atOnce(m, 4), 3);
  assert.equal(atOnce(m, null), null);
  assert.equal(atOnce(map(area("d", { decision: "not_applicable" })), 4), null);
});

test("splitting moves the chosen questions to a new area next to the original, which keeps the rest", () => {
  const m = map(area("a", { questions: ["q1", "q2", "q3"], from: ["risks"], agent: { model: "x" } }), area("b"));
  const r = splitArea(m, "a", "a-two", [2])!;
  assert.deepEqual(r.areas.map((a) => a.name), ["a", "a-two", "b"]);
  assert.deepEqual(r.areas[0].questions, ["q1", "q2"]);
  assert.deepEqual(r.areas[1].questions, ["q3"]);
  assert.deepEqual([r.areas[1].from, r.areas[1].agent, r.areas[1].why], [["risks"], { model: "x" }, "why a"]);
});

test("splitting needs a free valid name and a question on each side", () => {
  const m = map(area("a", { questions: ["q1", "q2"] }), area("b"));
  assert.equal(splitArea(m, "a", "b", [0]), null, "taken");
  assert.equal(splitArea(m, "a", "Bad Name", [0]), null, "invalid");
  assert.equal(splitArea(m, "a", "c", []), null, "nothing moves");
  assert.equal(splitArea(m, "a", "c", [0, 1]), null, "nothing stays");
  assert.equal(splitArea(m, "ghost", "c", [0]), null);
  assert.equal(splitArea(map(area("a", { questions: ["q1", "q2"], decision: "not_applicable" })), "a", "c", [0]), null, "only an area to research");
});
