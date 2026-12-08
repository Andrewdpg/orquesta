import test from "node:test";
import assert from "node:assert/strict";
import { isDismissal } from "./useDismiss.ts";

const inside = (t: unknown) => t === "in";

test("Escape dismisses wherever the focus is", () => {
  assert.equal(isDismissal({ type: "keydown", key: "Escape", target: "in" }, inside), true);
});
test("another key does not dismiss", () => {
  assert.equal(isDismissal({ type: "keydown", key: "Enter", target: "out" }, inside), false);
});
test("a press outside dismisses, a press inside does not", () => {
  assert.equal(isDismissal({ type: "mousedown", target: "out" }, inside), true);
  assert.equal(isDismissal({ type: "mousedown", target: "in" }, inside), false);
});
