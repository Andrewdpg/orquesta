import test from "node:test";
import assert from "node:assert/strict";
import { groupByModule, howLongAgo, jobsOrder, recents } from "./order.ts";
import { setLocale } from "../../i18n/index.ts";
import type { Operation, Pending, Project, Row } from "../../api";

setLocale("en");

const tr = (o: Partial<Row>): Row =>
  ({ job: "t", stage: "ready", project: "p", last_run: null, in_progress: null, ...o }) as Row;
const makePending = (o: Partial<Pending>): Pending => ({ project: "p", job: "t", ...o }) as Pending;
const op = (o: Partial<Operation>): Operation =>
  ({ id: "o", project: "p", project_name: "P", title: "run", state: "done", start: 0, end: null, ...o }) as Operation;
const proj = (jobs: Row[]): Project => ({ id: "p", name: "P", jobs }) as Project;

test("a halted job with pending comes before the reviewed one", () => {
  const a = tr({ job: "a", stage: "reviewed" });
  const b = tr({ job: "b", stage: "halted" });
  const r = jobsOrder([a, b], [makePending({ job: "a" }), makePending({ job: "b" })]);
  assert.deepEqual(r.waitingOnes.map((t) => t.job), ["b", "a"]);
});
test("in progress with pending waits, does not run", () => {
  const t = tr({ in_progress: { step: "x" } as Row["en_curso"] });
  const r = jobsOrder([t], [makePending({})]);
  assert.equal(r.waitingOnes.length, 1);
  assert.equal(r.runningItems.length, 0);
});
test("running and closed; the pending belongs to its project", () => {
  const c = tr({ job: "c", in_progress: { step: "x" } as Row["en_curso"] });
  const apr = (d: number) => ({ by: "a", unix: 1_800_000_000 - d });
  const x = tr({ job: "x", last_run: "z-9", approval: apr(100) });
  const y = tr({ job: "y", last_run: "a-1", approval: apr(10) });
  const other = tr({ job: "z", project: "q" });
  const w = tr({ job: "w", project: "q" });
  const r = jobsOrder([w, c, x, other, y], [makePending({ job: "z", project: "p" })]);
  assert.deepEqual(r.runningItems.map((t) => t.job), ["c"]);
  assert.deepEqual(r.closedOnes.map((t) => t.job), ["y", "x", "w", "z"]);
});

const nowSeconds = 1_800_000_000;
test("recents drops old items, sorts, and respects the limit", () => {
  const dayNumber = 86400;
  const p = proj([tr({ job: "r", rejection: { reason: "m", unix: nowSeconds - 3600, stage: "proposal" } })]);
  const ops = [
    op({ id: "1", end: nowSeconds - 60 }),
    op({ id: "2", end: nowSeconds - 8 * dayNumber }),
    op({ id: "3", end: null }),
    op({ id: "4", end: nowSeconds - 2 * dayNumber, state: "error" }),
  ];
  const r = recents([p], ops, nowSeconds);
  assert.deepEqual(r.map((x) => x.unix), [nowSeconds - 60, nowSeconds - 3600, nowSeconds - 2 * dayNumber]);
  assert.equal(r[2].broken, true);
  assert.equal(r[1].broken, true);
  assert.equal(r[1].text, "You rejected a step of r");
  assert.equal(r[0].broken, false);
  assert.equal(recents([p], ops, nowSeconds, 2).length, 2);
});
test("recents counts the week's approvals", () => {
  const p = proj([
    tr({ job: "ok", approval: { by: "a", unix: nowSeconds - 600 } }),
    tr({ job: "old", approval: { by: "a", unix: nowSeconds - 9 * 86400 } }),
    tr({ job: "unapproved" }),
  ]);
  const r = recents([p], [], nowSeconds);
  assert.deepEqual(r, [{ project: "P", text: "You approved ok", unix: nowSeconds - 600, broken: false }]);
});
test("howLongAgo", () => {
  assert.equal(howLongAgo(nowSeconds - 7200, nowSeconds), "2 h ago");
  assert.equal(howLongAgo(nowSeconds - 86400 - 60, nowSeconds), "yesterday");
  assert.equal(howLongAgo(nowSeconds - 3 * 86400 - 60, nowSeconds), "3 days ago");
  assert.equal(howLongAgo(nowSeconds - 30, nowSeconds), "now");
  assert.equal(howLongAgo(nowSeconds - 600, nowSeconds), "10 min ago");
});
test("spanish: howLongAgo", () => {
  setLocale("es");
  try {
    assert.equal(howLongAgo(nowSeconds - 7200, nowSeconds), "hace 2 h");
    assert.equal(howLongAgo(nowSeconds - 86400 - 60, nowSeconds), "ayer");
    assert.equal(howLongAgo(nowSeconds - 3 * 86400 - 60, nowSeconds), "hace 3 días");
    assert.equal(howLongAgo(nowSeconds - 30, nowSeconds), "ahora");
    assert.equal(howLongAgo(nowSeconds - 600, nowSeconds), "hace 10 min");
  } finally {
    setLocale("en");
  }
});

test("groupByModule splits by label and leaves jobs without a module apart", () => {
  const jobs = [
    tr({ job: "a", module: "auth" }),
    tr({ job: "b", module: "payments" }),
    tr({ job: "c", module: null }),
    tr({ job: "d", module: "auth" }),
  ];
  const groups = groupByModule(jobs);
  assert.deepEqual(
    groups.map((g) => [g.module, g.jobs.map((t) => t.job)]),
    [["auth", ["a", "d"]], ["payments", ["b"]], [null, ["c"]]],
  );
});
