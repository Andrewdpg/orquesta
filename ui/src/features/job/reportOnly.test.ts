import assert from "node:assert/strict";
import { test } from "node:test";
import { isReportOnly } from "./reportOnly.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const agent = { name: "a", harness: "claude" as const };

test("an agent step that writes only .orquesta-* is report only", () => {
  assert.equal(isReportOnly({ ...agent, writes: [".orquesta-audit/"] }), true);
  assert.equal(isReportOnly({ ...agent, writes: [] }), true);
});

test("writers, reviews and steps without writes are not", () => {
  assert.equal(isReportOnly({ ...agent, writes: ["src/"] }), false);
  assert.equal(isReportOnly({ ...agent, writes: [".orquesta-rev/"], shape: "review" }), false);
  assert.equal(isReportOnly({ ...agent }), false);
  assert.equal(isReportOnly({ name: "x", approves: "a" }), false);
});
