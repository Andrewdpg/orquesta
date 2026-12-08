import assert from "node:assert/strict";
import { test } from "node:test";
import type { Pending } from "../../api";
import { uiAction, pendingKey, choosePending, questionOfPending } from "./pending.ts";
import { setLocale } from "../../i18n/index.ts";

function pendOf(action: string, question?: string): Pending {
  return {
    project: "p",
    job: "t",
    stage: "author",
    action,
    title: action,
    detail: question ? { question } : null,
    reason: "",
    evidence: [],
    consequence: "",
    command: "",
    alternatives: [],
  };
}

test("you can choose between two questions of the same job", () => {
  const p1 = pendOf("decide", "Q-1");
  const p2 = pendOf("decide", "Q-2");
  assert.equal(questionOfPending(choosePending([p1, p2], pendingKey(p2))), "Q-2");
  assert.equal(questionOfPending(choosePending([p1, p2], pendingKey(p1))), "Q-1");
});

test("if the chosen question disappears, it returns to the first", () => {
  const p1 = pendOf("decide", "Q-1");
  assert.equal(questionOfPending(choosePending([p1], "decide:Q-2")), "Q-1");
});

test("a question coexists with the normal pending item", () => {
  const question = pendOf("decide", "Q-1");
  const review = pendOf("review");
  assert.equal(questionOfPending(choosePending([question, review], null)), "Q-1");
  assert.equal(choosePending([question, review], pendingKey(review))?.action, "review");
});

test("catch up has its button and launches catch-up", () => {
  setLocale("en");
  assert.equal(uiAction("catch_up")?.kind, "catch-up");
  assert.equal(uiAction("catch_up")?.label, "Catch up");
});

test("spanish: button labels come out in Spanish", () => {
  setLocale("es");
  try {
    assert.equal(uiAction("catch_up")?.label, "Ponerse al día");
  } finally {
    setLocale("en");
  }
});
