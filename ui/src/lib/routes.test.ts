import test from "node:test";
import assert from "node:assert/strict";
import { writeRoute, readRoute, type Route } from "./routes.ts";
import { setLocale } from "../i18n/index.ts";

setLocale("en");

const cases: [Route, string][] = [
  [{ route: "home" }, "#/"],
  [{ route: "project", project: "a b" }, "#/p/a%20b"],
  [{ route: "project", project: "a", module: "m/1" }, "#/p/a?module=m%2F1"],
  [{ route: "settings", project: "a" }, "#/p/a/settings"],
  [{ route: "templates", project: "a" }, "#/p/a/templates"],
  [{ route: "template", project: "a", kind: "intent", name: "hotfix" }, "#/p/a/templates/intent/hotfix"],
  [{ route: "template", project: "a", kind: "journey", name: "spec to code" }, "#/p/a/templates/journey/spec%20to%20code"],
  [{ route: "job", project: "a", job: "x", plan: false }, "#/p/a/t/x"],
  [{ route: "job", project: "a", job: "x", plan: true }, "#/p/a/t/x/plan"],
  [{ route: "journey", project: "a", job: "x" }, "#/p/a/t/x/journey"],
  [{ route: "releases" }, "#/releases"],
  [{ route: "providers" }, "#/providers"],
];

for (const [path, hash] of cases) {
  test(`round trip ${hash}`, () => {
    assert.equal(writeRoute(path), hash);
    assert.deepEqual(readRoute(hash), path);
  });
}

test("garbage or empty hash is home", () => {
  for (const h of ["", "#", "#/zzz", "#/p/", "#/p//t/x", "#/p/%E0%A4%A"]) assert.deepEqual(readRoute(h), { route: "home" });
});
