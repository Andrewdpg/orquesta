import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";

// The UI and the server are two programs: a route spelled differently in one of them is a 404 that no
// type checker sees (it once left "Connect" of the providers page answering "not found").
const API = new URL(".", import.meta.url).pathname;
const ROUTER = new URL("../../../crates/orquesta-http/src/ui_workspace/router.rs", import.meta.url).pathname;

// `/api/dirs${q}` appends a query string, not a path segment: only an interpolation after a `/` is one.
const shape = (route: string) => route.replace(/([^/])\$\{[^}]*\}/g, "$1").replace(/\$\{[^}]*\}|\{[^}]*\}/g, "{}").split("?")[0].replace(/^\//, "");

test("every literal API route of the UI exists in the server's router", () => {
  const known = new Set([...readFileSync(ROUTER, "utf8").matchAll(/"\/?(api\/[^"]*)"/g)].map((m) => shape(m[1])));
  // `/links/${action}` stands for several routes that differ in their last segment (allow, replace).
  const lastSegmentVaries = new Set([...known].map((k) => k.replace(/[^/]+$/, "{}")));
  const files = readdirSync(API).filter((f) => f.endsWith(".ts") && !f.endsWith(".test.ts"));
  const missing: string[] = [];
  for (const f of files) {
    const text = readFileSync(API + f, "utf8");
    // `${base(harness)}/connect` is the providers' prefix; `/links/${action}` is allow or replace.
    const withBase = text
      .replace(/const base = [^\n]*\n/, "") // the prefix's own definition is not a route
      .replace(/\$\{[^}]*"[^}]*\}/g, "${q}") // `${all ? "?all=1" : ""}` is a query string
      .replace(/\$\{base\([a-z]+\)\}/g, "/api/providers/{}");
    for (const m of withBase.matchAll(/[`"'](\/api\/[^`"']*)[`"']/g)) {
      const route = shape(m[1]);
      if (!known.has(route) && !lastSegmentVaries.has(route)) missing.push(`${f}: ${m[1]}`);
    }
  }
  assert.deepEqual(missing, []);
});
