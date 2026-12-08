import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const read = (f: string) => readFileSync(join(import.meta.dirname, f), "utf8");

test("the header title and summary stack in a column inside one bar", () => {
  assert.match(read("../../styles/pulso.css"), /\.head-text\s*\{[^}]*flex-direction:\s*column/);
});
