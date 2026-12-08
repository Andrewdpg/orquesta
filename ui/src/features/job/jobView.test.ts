import test from "node:test";
import assert from "node:assert/strict";
import { msg, setLocale } from "../../i18n/index.ts";
import { evidenceOf } from "./jobView.ts";
import type { VisibleFile } from "./artifacts.ts";

setLocale("en");

test("evidence says the plan in words, skips the engine's bookkeeping and opens only files it knows", () => {
  const known = { path: "notes/a.md" } as VisibleFile;
  const opened: string[] = [];
  const lines = evidenceOf(
    [".orquesta/jobs/j/combination.yaml", ".orquesta/jobs/j/state.json", ".orquesta/jobs/j/notes/a.md", "/abs/dir/other.md"],
    "j",
    [],
    [],
    [known],
    msg().job,
    () => {},
    (f) => opened.push(f.path),
  );
  assert.deepEqual(lines.map((l) => l.text), [msg().job.evidencePlan, "notes/a.md", "other.md"]);
  lines[1].openItem?.();
  assert.deepEqual(opened, ["notes/a.md"]);
  assert.equal(lines[2].openItem, null);
});
