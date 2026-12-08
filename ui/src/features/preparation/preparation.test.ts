import assert from "node:assert/strict";
import { test } from "node:test";
import { lineDifference, servicesDifferences, preparationIndicators, pieceState, explainReason } from "./preparation.ts";
import type { Service } from "./types.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const service = (name: string, changes: Partial<Service> = {}): Service => ({
  name,
  image: "python:3",
  command: null,
  port: 8000,
  environment: [],
  files: [],
  restore: null,
  ...changes,
});

test("a piece without a file is not declared", () => {
  assert.equal(pieceState({ value: null, error: null }), "undeclared");
});

test("an unreadable piece is shown as an error", () => {
  assert.equal(pieceState({ value: null, error: "image missing" }), "error");
  assert.equal(pieceState({ value: [], error: null }), "declared");
});

test("preparation notices arrive as data and the UI writes them", () => {
  const out = preparationIndicators(["no_dockerfile", "no_checks"], null);
  assert.deepEqual(out.map((x) => x.itemKey), ["environment", "checks"]);
  assert.match(out[0].detail, /no environment set up|no tiene entorno/);
});

test("spanish: preparation notices come out in Spanish", () => {
  setLocale("es");
  try {
    assert.match(preparationIndicators(["no_checks"], null)[0].detail, /no declara comprobaciones/);
  } finally {
    setLocale("en");
  }
});

test("the Dockerfile difference shows what goes out and what comes in", () => {
  assert.deepEqual(lineDifference("FROM base\nRUN a\n", "FROM base\nRUN b\n"), ["- RUN a", "+ RUN b"]);
  assert.deepEqual(lineDifference("FROM base\n", "FROM base\n"), []);
});

test("service differences are counted by name and by field", () => {
  const isDeclared = [service("router"), service("db")];
  const proposed = [service("router", { command: "python server.py" }), service("cache", { image: "redis:7" })];
  const d = servicesDifferences(isDeclared, proposed);
  assert.ok(d.some((x) => x.includes("router") && x.includes("command")), d.join("\n"));
  assert.ok(d.some((x) => x.includes("db") && x.includes("no longer there")), d.join("\n"));
  assert.ok(d.some((x) => x.includes("cache") && x.includes("new service")), d.join("\n"));
});

test("explainReason builds the summary from the data and separates the output", () => {
  const failed = { state: "not_met", reason: { en: "raw", es: "raw" }, check: { name: "rust-format", exit: { code: 1 }, tail: "Diff in a.rs\n- x\n+ y\n" } };
  assert.deepEqual(explainReason(failed), { summary: "«rust-format» failed (exited with 1)", detail: "Diff in a.rs\n- x\n+ y" });
  const notRun = { state: "could_not", reason: { en: "raw", es: "raw" }, check: { name: "java", exit: { code: 127 }, tail: "sh: java: not found" } };
  assert.deepEqual(explainReason(notRun), { summary: "«java» could not run (exited with 127)", detail: "sh: java: not found" });
  assert.deepEqual(explainReason({ state: "could_not", reason: { en: "`db` runs with an old configuration", es: "`db` runs with an old configuration" } }), { summary: "`db` runs with an old configuration", detail: null });
});

test("spanish: explainReason with a signal and without output", () => {
  setLocale("es");
  try {
    const s = { state: "not_met", reason: { en: "raw", es: "raw" }, check: { name: "build", exit: "signal" as const, tail: "Killed" } };
    assert.deepEqual(explainReason(s), { summary: "«build» falló (salió por una señal)", detail: "Killed" });
    const n = { state: "could_not", reason: { en: "raw", es: "raw" }, check: { name: "java", exit: { code: 127 }, tail: "" } };
    assert.deepEqual(explainReason(n), { summary: "«java» no se pudo correr (salió con 127)", detail: null });
  } finally {
    setLocale("en");
  }
});
