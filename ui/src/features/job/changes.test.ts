import assert from "node:assert/strict";
import { test } from "node:test";
import type { FileChange, MessageChange, RepoChange } from "../../api";
import { byFolder, linesOfStep, messageLabel, toCommit } from "./changes.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const file = (path: string, pending: boolean, steps = ["author"]): FileChange => ({
  file: path,
  steps,
  deleted: false,
  pending,
});

const message = (step: string, text: string): MessageChange => ({ step, text, by_agent: true });

const repo = (name: string, files: FileChange[], messages: MessageChange[] = []): RepoChange => ({
  repo: name,
  files,
  messages,
});

test("toCommit splits pending from committed and counts them", () => {
  const r = toCommit([
    repo("repos/api", [file("api/x.ts", true), file("api/y.ts", false, ["fix"]), file("api/z.ts", false)], [message("author", "message")]),
  ]);
  assert.equal(r.length, 1);
  assert.equal(r[0].repo.repo, "repos/api");
  assert.deepEqual(r[0].pending.map((a) => a.file), ["api/x.ts"]);
  assert.deepEqual(r[0].committed.map((a) => a.file), ["api/y.ts", "api/z.ts"]);
  assert.equal(r[0].committed.length, 2);
  assert.deepEqual(r[0].repo.messages.map((m) => m.text), ["message"]);
});

test("a repo without files does not appear", () => {
  assert.deepEqual(toCommit([repo("repos/api", [])]), []);
});

test("the deterministic message notice does not depend on how many messages there are", () => {
  assert.equal(messageLabel(message("author", "text"), false), "");
  assert.equal(messageLabel({ ...message("author", "text"), by_agent: false }, false), "suggested by orquesta");
  assert.equal(messageLabel({ ...message("fix", "text"), by_agent: false }, true), "fix · suggested by orquesta");
});

test("spanish: the notice is translated", () => {
  setLocale("es");
  try {
    assert.equal(messageLabel({ ...message("fix", "text"), by_agent: false }, true), "fix · sugerido por orquesta");
  } finally {
    setLocale("en");
  }
});

test("byFolder groups by the folder of each file, the root as `.`, in order of name", () => {
  const g = byFolder([file("src/b.rs", true), file("README.md", true), file("src/a.rs", true), file("docs/x.md", true)]);
  assert.deepEqual(g.map(([f, xs]) => [f, xs.map((x) => x.file)]), [[".", ["README.md"]], ["docs", ["docs/x.md"]], ["src", ["src/b.rs", "src/a.rs"]]]);
});

test("the lines of a step add up the counted files it touched, and are null without counts", () => {
  const counted = (path: string, step: string, added: number, removed: number): FileChange => ({ ...file(path, true, [step]), added, removed });
  const repos = [repo("r", [counted("a", "author", 3, 1), counted("b", "author", 2, 0), counted("c", "review", 9, 9), file("d", true)])];
  assert.deepEqual(linesOfStep(repos, "author"), { added: 5, removed: 1 });
  assert.equal(linesOfStep(repos, "none"), null);
});
