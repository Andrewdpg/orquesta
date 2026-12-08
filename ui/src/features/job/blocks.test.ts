import assert from "node:assert/strict";
import { test } from "node:test";
import { blocks } from "./blocks.ts";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const base = { busy: false, rejections: 0, seen: false };

test("with unsaved changes, approve is blocked but not reject", () => {
  const b = blocks({ ...base, plan: { unsaved: true, requiresModels: false, modelsOk: false } });
  assert.equal(b.approve, true);
  assert.equal(b.others, false);
});

test("with unconfirmed models, approve is blocked but not reject", () => {
  const b = blocks({ ...base, plan: { unsaved: false, requiresModels: true, modelsOk: false } });
  assert.equal(b.approve, true);
  assert.equal(b.others, false);
});

test("with models confirmed and saved, approve is free", () => {
  assert.equal(blocks({ ...base, plan: { unsaved: false, requiresModels: true, modelsOk: true } }).approve, false);
});

test("busy blocks everything; unseen permissions block everything except reject", () => {
  assert.deepEqual(blocks({ ...base, busy: true }), { approve: true, others: true, reject: true });
  assert.deepEqual(blocks({ ...base, rejections: 2 }), { approve: true, others: true, reject: false });
  assert.deepEqual(blocks({ ...base, rejections: 2, seen: true }), { approve: false, others: false, reject: false });
});

test("an unsaved plan does not block reject", () => {
  assert.equal(blocks({ ...base, plan: { unsaved: true, requiresModels: true, modelsOk: false } }).reject, false);
});
