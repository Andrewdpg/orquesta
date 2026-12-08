import assert from "node:assert/strict";
import { test } from "node:test";
import type { OriginView } from "../../api";
import { canRework, keepRequest, reopenOriginRequest, reworkRequest } from "./origins.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const origin: OriginView = {
  job: "understanding",
  project: "p-1",
  root: "/w/app",
  seen: 10,
  changed: true,
  accessible: true,
  files: ["/w/app/docs/understanding.md"],
  deleted_files: [],
  notes: ["author"],
};

test("keeping the base re-links the origin with keep_base and runs nothing", () => {
  assert.deepEqual(keepRequest("p-2", "design", origin), {
    action: "link",
    project: "p-2",
    job: "design",
    part_of: [{ project: "p-1", job: "understanding" }],
    keep_base: true,
  });
});

test("reworking is the catch-up step, offered only where it can run", () => {
  assert.deepEqual(reworkRequest("p-2", "design"), { action: "catch-up", project: "p-2", job: "design", seen: false });
  assert.equal(canRework("run"), true);
  assert.equal(canRework("approved"), true);
  assert.equal(canRework("proposal"), false);
});

test("reopening the origin names its own project and job, not the dependent's", () => {
  assert.deepEqual(reopenOriginRequest(origin, "finding of design"), {
    action: "reopen",
    project: "p-1",
    job: "understanding",
    reason: "finding of design",
  });
});
