import test from "node:test";
import assert from "node:assert/strict";
import { queuedSteps } from "./steps.ts";
import type { CombinationStep, RunDetail } from "../../api";

const step = (name: string, extra: Partial<CombinationStep> = {}) => ({ name, ...extra }) as CombinationStep;

test("queued steps are the agent steps not done and without a run: no approvals, no ones already running", () => {
  const steps = [step("a"), step("b"), step("gate", { approves: "plan" }), step("c"), step("d")];
  const runs = [{ step: "b" }] as RunDetail[];
  assert.deepEqual(queuedSteps(steps, runs, ["a"]).map((s) => s.name), ["c", "d"]);
});
