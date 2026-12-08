import test from "node:test";
import assert from "node:assert/strict";
import { plain } from "./format.ts";

test("plain swaps backticks for quotes and cuts absolute paths", () => {
  assert.equal(plain("tarea `t3`: no existe `Q-1` en `/tmp/x/jobs/t3/state.json`"), "tarea «t3»: no existe «Q-1» en «t3/state.json»");
});
