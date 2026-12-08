import assert from "node:assert/strict";
import { test } from "node:test";
import { centerOn, fit, MAX_K, MIN_K, visible, zoomAt } from "./viewport.ts";

test("zooming keeps the point under the cursor fixed", () => {
  const v = zoomAt({ x: 10, y: 20, k: 1 }, 1.5, 100, 80);
  assert.equal(v.k, 1.5);
  // world point under (100,80) before: (90,60); after: (100-x)/k, (80-y)/k
  assert.ok(Math.abs((100 - v.x) / v.k - 90) < 1e-9);
  assert.ok(Math.abs((80 - v.y) / v.k - 60) < 1e-9);
});

test("zoom is clamped", () => {
  assert.equal(zoomAt({ x: 0, y: 0, k: 1 }, 100, 0, 0).k, MAX_K);
  assert.equal(zoomAt({ x: 0, y: 0, k: 1 }, 0.001, 0, 0).k, MIN_K);
});

test("fit centers a small graph without magnifying it", () => {
  const v = fit({ w: 200, h: 100 }, { w: 600, h: 400 });
  assert.deepEqual(v, { k: 1, x: 200, y: 150 });
});

test("fit shrinks a wide graph to the box", () => {
  const v = fit({ w: 2000, h: 100 }, { w: 1064, h: 400 });
  assert.equal(v.k, 0.5);
});

test("centerOn and visible agree", () => {
  const box = { w: 400, h: 200 };
  const v = centerOn({ x: 0, y: 0, k: 2 }, 300, 100, box);
  const r = visible(v, box);
  assert.equal(r.x + r.w / 2, 300);
  assert.equal(r.y + r.h / 2, 100);
});

test("fit never goes below the floor: a long graph overflows from the left edge", () => {
  const v = fit({ w: 2000, h: 100 }, { w: 600, h: 400 }, 32, 0.8);
  assert.equal(v.k, 0.8);
  assert.equal(v.x, 32);
});
