import test from "node:test";
import assert from "node:assert/strict";
import { findingsOf } from "./findings.ts";
import type { AreaFindings } from "../../api";

const all: AreaFindings[] = [
  { area: "users", findings: [{ number: 1, title: "They cut", kind: "path", source: "docs/brief.md", quote: "after 30 days" }] },
  { area: "business", findings: [] },
];

test("an area has the findings it wrote, and an area not researched has none", () => {
  assert.equal(findingsOf(all, "users")[0]?.title, "They cut");
  assert.deepEqual(findingsOf(all, "business"), []);
  assert.deepEqual(findingsOf(all, "pricing"), []);
});
