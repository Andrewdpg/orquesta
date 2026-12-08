import assert from "node:assert/strict";
import { test } from "node:test";
import { blocksDecision, waitsForDecision, nodeOfQuestion, isToInvestigate, questionsOrder, questionsByNode } from "./questions.ts";
import type { Decision, CombinationStep } from "../../api";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const steps: CombinationStep[] = [
  { name: "author", writes: ["."] },
  { name: "review", shape: "review" },
  { name: "followup" },
  { name: "review-2", shape: "review" },
];

const empty: ReadonlySet<string> = new Set();

const d = (id: string, step: string, mark: Decision["mark"], level: Decision["level"] = "partial", unix = 1): Decision => ({
  id,
  question: id,
  level,
  options: [],
  depends: "x",
  step,
  mark,
  unix,
  history: [],
});

test("a question is placed by the name of the step that wrote it", () => {
  assert.equal(nodeOfQuestion("author", steps), 0);
  assert.equal(nodeOfQuestion("review", steps), 1);
  assert.equal(nodeOfQuestion("followup", steps), 2);
  assert.equal(nodeOfQuestion("review-2", steps), 3);
});

test("the per-node summary counts open and total", () => {
  const r = questionsByNode([d("Q-1", "author", "open"), d("Q-2", "author", "assumption"), d("Q-3", "review", "open")], steps, empty);
  assert.deepEqual(r, { 0: { openCount: 1, total: 2 }, 1: { openCount: 1, total: 1 } });
});

test("short open ones come first and answered ones last", () => {
  const order = questionsOrder([d("Q-1", "author", "answered"), d("Q-2", "author", "open", "partial"), d("Q-3", "author", "open", "short")], empty);
  assert.deepEqual(order.map((x) => x.id), ["Q-3", "Q-2", "Q-1"]);
});

const discoveredDecision = (id: string): Decision => ({ ...d(id, "author", "open"), is_discovered: "x" });

test("a discoverable one waits for the person unless its step is in the approved plan", () => {
  assert.equal(waitsForDecision(d("Q-1", "author", "open"), empty), true);
  assert.equal(waitsForDecision(discoveredDecision("Q-2"), empty), true);
  assert.equal(waitsForDecision(discoveredDecision("Q-2"), new Set(["Q-2"])), false);
  assert.equal(isToInvestigate(discoveredDecision("Q-2"), new Set(["Q-2"])), true);
  assert.equal(isToInvestigate(discoveredDecision("Q-2"), empty), false);
  assert.equal(questionsByNode([discoveredDecision("Q-2")], steps, new Set(["Q-2"]))[0].openCount, 0);
});

test("a free one waits for the person but does not block", () => {
  const free = d("Q-1", "author", "open", "free");
  assert.equal(waitsForDecision(free, empty), true);
  assert.equal(blocksDecision(free, empty), false);
  assert.equal(blocksDecision(d("Q-2", "author", "open", "partial"), empty), true);
  assert.equal(blocksDecision(discoveredDecision("Q-3"), new Set(["Q-3"])), false);
});
