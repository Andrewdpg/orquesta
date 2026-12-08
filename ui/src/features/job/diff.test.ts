import assert from "node:assert/strict";
import { test } from "node:test";
import { countsLabel, parseDiff } from "./diff.ts";

const sample = [
  "diff --git a/a.txt b/a.txt",
  "index 1..2 100644",
  "--- a/a.txt",
  "+++ b/a.txt",
  "@@ -1,2 +1,3 @@",
  " one",
  "-two",
  "+TWO",
  "+three",
  "\\ No newline at end of file",
  "",
].join("\n");

test("the header is dropped and each line is typed", () => {
  assert.deepEqual(parseDiff(sample), [
    { kind: "hunk", text: "@@ -1,2 +1,3 @@" },
    { kind: "ctx", text: "one", n: 1 },
    { kind: "del", text: "two", n: 2 },
    { kind: "add", text: "TWO", n: 2 },
    { kind: "add", text: "three", n: 3 },
  ]);
});

test("a diff without hunks (binary, empty) has no lines", () => {
  assert.deepEqual(parseDiff("diff --git a/b b/b\nBinary files a/b and b/b differ\n"), []);
  assert.deepEqual(parseDiff(""), []);
});

test("a line starting with +++ inside a hunk is an added line, not a header", () => {
  assert.deepEqual(parseDiff("@@ -1 +1 @@\n+++ x\n"), [
    { kind: "hunk", text: "@@ -1 +1 @@" },
    { kind: "add", text: "++ x", n: 1 },
  ]);
});

test("each hunk restarts the numbers: new file for added and context lines, old file for removed ones", () => {
  const lines = parseDiff("@@ -10,2 +20,2 @@\n a\n-b\n+c\n@@ -40 +50 @@\n-z\n+y\n");
  assert.deepEqual(lines.map((l) => l.n), [undefined, 20, 11, 21, undefined, 40, 50]);
});

test("counts are shown only when both are known", () => {
  assert.equal(countsLabel(3, 1), "+3 \u22121");
  assert.equal(countsLabel(0, 0), "+0 \u22120");
  assert.equal(countsLabel(null, null), "");
  assert.equal(countsLabel(undefined, 2), "");
});
