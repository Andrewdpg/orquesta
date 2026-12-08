import assert from "node:assert/strict";
import { test } from "node:test";
import { artifactGroup, isVisibleArtifact, visibleFiles, type VisibleFile } from "./artifacts.ts";

const file = (path: string, area: boolean): VisibleFile => ({ path, bytes: 10, kind: "md", large: false, area });

test("the findings of an area, which live in the project tree, are shown and grouped as research", () => {
  const f = file(".orquesta-research/business/findings.md", true);
  assert.equal(isVisibleArtifact(f), true);
  assert.equal(artifactGroup(f), "research");
});

test("machine folders of the job itself stay hidden", () => {
  assert.equal(isVisibleArtifact(file(".orquesta-map/x.md", false)), false);
  assert.equal(visibleFiles([file(".orquesta-research/a/findings.md", false)]).length, 0);
});

test("the prompt of a run is not a file the job produced", () => {
  assert.equal(isVisibleArtifact(file("08-review.prompt.md", false)), false);
  assert.equal(isVisibleArtifact(file("review-review.md", false)), true);
});
