import assert from "node:assert/strict";
import { test } from "node:test";
import type { Zoom } from "./types.ts";
import { add, drag, move, resize } from "./zooms.ts";

const zoom = (start: number, end: number): Zoom => ({
  start,
  end,
  level: 2,
  target: { kind: "follow" },
});
const spans = (zooms: Zoom[]) => zooms.map((z) => [z.start, z.end]);
const zooms = [zoom(1, 3), zoom(5, 7), zoom(7, 9)];

test("moving stops at the neighbours and the ends", () => {
  assert.deepEqual(spans(move(zooms, 0, 2, 10)), [[2, 4], [5, 7], [7, 9]]);
  assert.deepEqual(spans(move(zooms, 0, 4, 10))[0], [3, 5]);
  assert.deepEqual(spans(move(zooms, 0, -4, 10))[0], [0, 2]);
  assert.deepEqual(spans(move(zooms, 2, 20, 10))[2], [8, 10]);
  assert.deepEqual(spans(zooms)[0], [1, 3], "the original list is unchanged");
});

test("resizing keeps a shortest length and no overlap", () => {
  assert.deepEqual(spans(resize(zooms, 1, "start", 0, 10))[1], [3, 7]);
  assert.deepEqual(spans(resize(zooms, 1, "end", 20, 10))[1], [5, 7]);
  assert.deepEqual(spans(resize(zooms, 0, "end", 0, 10))[0], [1, 1.3]);
  assert.deepEqual(drag({ start: 0, end: 10 }, "end", 50, 0, 10), { start: 0, end: 10 });
});

test("adding fits into the free space", () => {
  const added = (time: number) => {
    const result = add(zooms, time, 2, 10);
    return result && [result.index, ...spans(result.zooms)[result.index]!];
  };
  assert.deepEqual(added(3.5), [1, 3, 5]);
  assert.deepEqual(added(0.2), [0, 0, 1]);
  assert.deepEqual(added(9.5), [3, 9, 10]);
  assert.equal(added(6), undefined, "inside a zoom");
  assert.equal(added(7), undefined, "between touching zooms");
  assert.deepEqual(add([], 4, 2, 10)?.zooms.length, 1);
});
