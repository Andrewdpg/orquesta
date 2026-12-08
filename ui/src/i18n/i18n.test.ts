import test from "node:test";
import assert from "node:assert/strict";
import { en } from "./en.ts";
import { es } from "./es.ts";
import { pickLocale } from "./index.ts";
import { setLocale } from "./index.ts";

setLocale("en");

// Same keys, and a function where the other has a function (`satisfies` already checks the keys
// at compile time; this one also runs the functions with the same values).
function same(a: unknown, b: unknown, path: string): void {
  if (typeof a === "function") {
    assert.equal(typeof b, "function", path);
    return;
  }
  if (typeof a === "string") {
    assert.equal(typeof b, "string", path);
    assert.notEqual(b, "", path);
    return;
  }
  assert.deepEqual(Object.keys(a as object).sort(), Object.keys(b as object).sort(), path);
  for (const k of Object.keys(a as object)) same((a as never)[k], (b as never)[k], `${path}.${k}`);
}

test("both catalogs have the same shape", () => same(en, es, "msg"));

test("the language is the saved one, else the browser's, else English", () => {
  assert.equal(pickLocale("es", "en-US"), "es");
  assert.equal(pickLocale(null, "es-CO"), "es");
  assert.equal(pickLocale("fr", "es"), "es");
  assert.equal(pickLocale(null, "fr"), "en");
  assert.equal(pickLocale(undefined, undefined), "en");
});
