import test from "node:test";
import assert from "node:assert/strict";
import { navTree } from "./tree.ts";
import type { Project } from "../../api";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const proj = (id: string, of?: string): Project =>
  ({ id, name: id, worktree: of ? { of, branch: `b-${id}` } : null }) as Project;

test("a worktree goes right under its main project, keeping its color index", () => {
  const r = navTree([proj("wt", "main"), proj("other"), proj("main")]);
  assert.deepEqual(
    r.map((x) => [x.project.id, x.index, x.sub]),
    [
      ["other", 1, false],
      ["main", 2, false],
      ["wt", 0, true],
    ],
  );
});

test("a worktree whose main project is not listed stays a normal project", () => {
  const r = navTree([proj("wt", "/repos/main"), proj("a")]);
  assert.deepEqual(
    r.map((x) => [x.project.id, x.sub]),
    [
      ["wt", false],
      ["a", false],
    ],
  );
});
