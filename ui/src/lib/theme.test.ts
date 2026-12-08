import test from "node:test";
import assert from "node:assert/strict";
import { effectiveTheme } from "./theme.ts";
import { setLocale } from "../i18n/index.ts";

setLocale("en");

test("system follows the system", () => {
  assert.equal(effectiveTheme("system", true), "dark");
  assert.equal(effectiveTheme("system", false), "light");
});
test("manual beats system", () => assert.equal(effectiveTheme("light", true), "light"));
