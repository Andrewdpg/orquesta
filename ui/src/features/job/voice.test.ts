import test from "node:test";
import assert from "node:assert/strict";
import {
  ACTIONS,
  cannotContinueNotice,
  consequence,
  jobState,
  stageLabel,
  lockPhrase,
  pendingPhrase,
  humanModel,
  homeSummary,
  greeting,
  verb,
} from "./voice.ts";
import type { Stage, Pending } from "../../api";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

function pendOf(o: Partial<Pending>): Pending {
  return {
    project: "p",
    job: "t",
    stage: "ready",
    action: "run",
    title: "",
    detail: null,
    reason: "",
    evidence: [],
    consequence: "",
    command: "",
    alternatives: [],
    ...o,
  };
}

test("every engine action has a verb and a consequence", () => {
  for (const a of ACTIONS) {
    assert.ok(verb(a).length > 0, `missing verb for ${a}`);
    assert.ok(consequence(a).length > 0, `missing consequence for ${a}`);
  }
});

test("pending phrase flags a halted job", () => {
  const f = pendingPhrase(pendOf({ action: "run", stage: "halted" }));
  assert.equal(f.broken, true);
  assert.equal(f.verb, "See why");
  assert.match(f.phrase, /A step of the job was halted/);
});

test("pending phrase in a normal run", () => {
  const f = pendingPhrase(pendOf({ action: "run", stage: "ready" }));
  assert.equal(f.broken, false);
  assert.equal(f.verb, "Run");
});

test("lock phrase names the step in the person's words", () => {
  const nowSeconds = 1_000_000;
  const s = lockPhrase({ pid: 1, step: "new", from: nowSeconds - 30, origin: "ui" }, nowSeconds);
  assert.match(s, /The author's work is in progress/);
  assert.match(s, /this page/);
  const cli = lockPhrase({ pid: 1, step: "review", from: nowSeconds - 120, origin: "cli" }, nowSeconds);
  assert.match(cli, /The review/);
  assert.match(cli, /the terminal/);
});

test("continue warning only appears on a fix", () => {
  assert.ok(cannotContinueNotice("fix") !== null);
  assert.equal(cannotContinueNotice("review"), null);
  assert.equal(cannotContinueNotice("continue"), null);
});

test("greeting follows the hour", () => {
  assert.equal(greeting(7), "Good morning.");
  assert.equal(greeting(14), "Good afternoon.");
  assert.equal(greeting(22), "Good evening.");
  assert.equal(greeting(2), "Good evening.");
});

test("home summary counts things in plain words", () => {
  assert.equal(homeSummary(0, 0), "Nothing is waiting for you. Nothing is running now.");
  assert.equal(homeSummary(1, 0), "One thing is waiting for you. Nothing is running now.");
  assert.equal(homeSummary(2, 1), "2 things are waiting for you. One thing is running now.");
  assert.equal(homeSummary(11, 3), "11 things are waiting for you. 3 things are running now.");
});

test("stage label covers every stage", () => {
  const stages: Stage[] = [
    "proposal", "ready", "halted", "paused", "wait", "run", "approved", "closed",
  ];
  for (const e of stages) {
    assert.ok(stageLabel(e).length > 0);
  }
});

test("job state prefers what is missing over the internal stage", () => {
  assert.equal(jobState("run", "fix"), "Fix pending");
  assert.equal(jobState("run", "review"), "Review pending");
  assert.equal(jobState("approved", "approve_job"), "Ready to approve");
  assert.equal(jobState("halted"), "Halted");
});

test("human model drops the prefix and keeps the short version", () => {
  assert.equal(humanModel("claude-sonnet-5-5"), "Claude Sonnet");
  assert.equal(humanModel("anthropic/claude-opus-4-1"), "Claude Opus");
  assert.equal(humanModel("openai/gpt-4o"), "gpt-4o");
});

test("spanish: the same phrases, with plural agreement", () => {
  setLocale("es");
  try {
    assert.equal(greeting(7), "Buenos días.");
    assert.equal(greeting(22), "Buenas noches.");
    assert.equal(homeSummary(0, 0), "Nada te espera. Nada está corriendo ahora.");
    assert.equal(homeSummary(1, 0), "Una cosa te espera. Nada está corriendo ahora.");
    assert.equal(homeSummary(2, 1), "Dos cosas te esperan. Una cosa está corriendo ahora.");
    assert.equal(homeSummary(11, 3), "11 cosas te esperan. Tres cosas están corriendo ahora.");
    assert.equal(jobState("run", "fix"), "Falta corregir");
    assert.equal(pendingPhrase(pendOf({ action: "run", stage: "halted" })).verb, "Ver por qué");
  } finally {
    setLocale("en");
  }
});
