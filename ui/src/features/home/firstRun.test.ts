import test from "node:test";
import assert from "node:assert/strict";
import type { Provider } from "../../api";
import { setupState } from "./firstRun.ts";

const provider = (connected: boolean) => ({ harness: "claude", connected }) as unknown as Provider;

test("the first-run screen is needed until a provider is connected and a project is open", () => {
  assert.deepEqual(setupState([provider(false)], 0), { provider: false, folder: false, needed: true });
  assert.deepEqual(setupState([provider(true)], 0), { provider: true, folder: false, needed: true });
  assert.deepEqual(setupState([provider(false)], 2), { provider: false, folder: true, needed: true });
  assert.equal(setupState([provider(false), provider(true)], 1).needed, false);
});

test("while the providers are being read, only the projects decide", () => {
  assert.equal(setupState(undefined, 1).needed, false);
  assert.equal(setupState(undefined, 0).needed, true);
});
