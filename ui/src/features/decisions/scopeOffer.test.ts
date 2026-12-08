import assert from "node:assert/strict";
import { test } from "node:test";
import { candidates, shouldOfferScope } from "./scopeOffer.ts";
import type { Decision } from "../../api";
import { setLocale } from "../../i18n/index.ts";

setLocale("en");

const q = (id: string, mark: Decision["mark"], question = id, depends = "x"): Decision =>
  ({
    id,
    question,
    level: "partial",
    options: [],
    depends,
    step: "author",
    mark,
    unix: 1,
    history: [],
  }) as Decision;

test("the offer needs two questions closed as out of scope", () => {
  assert.equal(shouldOfferScope([q("Q-1", "out_of_scope")], {}), false);
  assert.equal(shouldOfferScope([q("Q-1", "out_of_scope"), q("Q-2", "out_of_scope")], {}), true);
  assert.equal(shouldOfferScope([q("Q-1", "out_of_scope"), q("Q-2", "open")], {}), false);
});

test("the offer stops once the scope has paths in or out", () => {
  const two = [q("Q-1", "out_of_scope"), q("Q-2", "out_of_scope")];
  assert.equal(shouldOfferScope(two, { inside: ["src/"] }), false);
  assert.equal(shouldOfferScope(two, { outside: ["docs/"] }), false);
  assert.equal(shouldOfferScope(two, { inside: [], outside: [] }), true);
});

test("candidates are the open questions that name an out-of-scope path or its last segment", () => {
  const open = [
    q("Q-1", "open", "Should the legacy importer keep running?"),
    q("Q-2", "open", "Naming", "depends on crates/orquesta-http/ routes"),
    q("Q-3", "open", "Unrelated"),
    q("Q-4", "answered", "Mentions legacy/", "legacy"),
  ];
  assert.deepEqual(candidates(open, ["legacy/"]).map((x) => x.id), ["Q-1"]);
  assert.deepEqual(candidates(open, ["crates/Orquesta-HTTP"]).map((x) => x.id), ["Q-2"]);
  assert.deepEqual(candidates(open, []), []);
});
