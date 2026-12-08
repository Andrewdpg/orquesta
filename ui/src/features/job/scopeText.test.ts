import assert from "node:assert/strict";
import { test } from "node:test";
import { en } from "../../i18n/en.ts";
import { isScopeEmpty, parsePaths, pathsMentioned, pathsText, scopeChipLabel, scopeFixMessage } from "./scopeText.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const t = en.job.scope;

test("parsePaths trims lines and drops blanks and repeats", () => {
  assert.deepEqual(parsePaths("  src/ \n\n docs/\nsrc/\n"), ["src/", "docs/"]);
  assert.deepEqual(parsePaths(""), []);
});

test("pathsText writes one path per line", () => {
  assert.equal(pathsText(["a/", "b/c"]), "a/\nb/c");
  assert.equal(pathsText(undefined), "");
});

test("an empty scope has no chip text beyond None", () => {
  assert.equal(isScopeEmpty({ inside: [], outside: [], context: [] }), true);
  assert.equal(isScopeEmpty({}), true);
  assert.equal(isScopeEmpty({ context: ["docs/"] }), false);
  assert.equal(scopeChipLabel({}, t), "No scope");
});

test("the chip counts paths in and out, and the read-only ones only when there are some", () => {
  assert.equal(scopeChipLabel({ inside: ["a/", "b/"], outside: ["c/"] }, t), "Scope: 2 in · 1 out");
  assert.equal(scopeChipLabel({ inside: ["a/"], outside: [], context: ["d/", "e/"] }, t), "Scope: 1 in · 0 out · 2 read");
});

test("the fix message lists the paths it works on and leaves out", () => {
  assert.equal(
    scopeFixMessage("write", { inside: ["src/"], outside: ["legacy/", "vendor/"] }, t),
    "Narrow the report of step write to the job's scope: work only on src/; leave out legacy/, vendor/.",
  );
  assert.equal(
    scopeFixMessage("review", { inside: ["src/"] }, t),
    "Narrow the report of step review to the job's scope: work only on src/.",
  );
  assert.equal(
    scopeFixMessage("review", { outside: ["legacy/"] }, t),
    "Narrow the report of step review to the job's scope: work only on the whole project; leave out legacy/.",
  );
});

test("paths mentioned in question texts are found once, without the trailing punctuation", () => {
  assert.deepEqual(
    pathsMentioned(["Should legacy/importer be kept?", "See docs/legacy/ and README.md.", "no path here"]),
    ["legacy/importer", "docs/legacy/", "README.md"],
  );
});
