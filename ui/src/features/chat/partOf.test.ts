import assert from "node:assert/strict";
import { test } from "node:test";
import { partOfOptions } from "./partOf.ts";
import type { Project } from "../../api";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const project = (id: string, jobs: unknown[], error: string | null = null) =>
  ({ id, name: id.toUpperCase(), error, jobs }) as unknown as Project;

test("offers the jobs of all projects, without archived or errored ones", () => {
  const options = partOfOptions([
    project("a", [{ job: "t1", stage: "ready" }, { job: "old", stage: "closed", archived: true }, { project: "a", error: "broken" }]),
    project("b", [{ job: "t2", stage: "author" }]),
    project("c", [{ job: "t3", stage: "author" }], "root does not exist"),
  ]);
  assert.deepEqual(options, [
    { project: "a", job: "t1", labelText: "A · t1" },
    { project: "b", job: "t2", labelText: "B · t2" },
  ]);
});
