// Changes to the list of zooms. The list stays in time order without overlaps.

import type { Trim, Zoom } from "./types";

/** Shortest zoom or trimmed video, in seconds. */
export const SHORTEST = 0.3;
const NEW_LENGTH = 2;

const clamp = (value: number, low: number, high: number) =>
  Math.max(low, Math.min(value, high));

function limits(zooms: Zoom[], index: number, duration: number): [number, number] {
  return [zooms[index - 1]?.end ?? 0, zooms[index + 1]?.start ?? duration];
}

export function replace(zooms: Zoom[], index: number, change: Partial<Zoom>): Zoom[] {
  return zooms.map((zoom, i) => (i === index ? { ...zoom, ...change } : zoom));
}

/** Moves a zoom to a new start time, but not past its neighbours. */
export function move(zooms: Zoom[], index: number, start: number, duration: number): Zoom[] {
  const zoom = zooms[index]!;
  const [low, high] = limits(zooms, index, duration);
  const length = zoom.end - zoom.start;
  const at = clamp(start, low, high - length);
  return replace(zooms, index, { start: at, end: at + length });
}

export function resize(
  zooms: Zoom[],
  index: number,
  edge: "start" | "end",
  time: number,
  duration: number,
): Zoom[] {
  const [low, high] = limits(zooms, index, duration);
  return replace(zooms, index, drag(zooms[index]!, edge, time, low, high));
}

/** Moves one edge of a range, keeping it inside the limits and long enough. */
export function drag<T extends Trim>(
  range: T,
  edge: "start" | "end",
  time: number,
  low: number,
  high: number,
): Trim {
  const { start, end } = range;
  return edge === "start"
    ? { start: clamp(time, low, Math.max(low, end - SHORTEST)), end }
    : { start, end: clamp(time, Math.min(high, start + SHORTEST), high) };
}

/** Adds a zoom at `time`. Returns its index, or `undefined` if there is no room. */
export function add(
  zooms: Zoom[],
  time: number,
  level: number,
  duration: number,
): { zooms: Zoom[]; index: number } | undefined {
  const next = zooms.findIndex((zoom) => zoom.end > time);
  const index = next < 0 ? zooms.length : next;
  const low = zooms[index - 1]?.end ?? 0;
  const high = zooms[index]?.start ?? duration;
  if (time > high || high - low < SHORTEST) return undefined;
  const length = Math.min(NEW_LENGTH, high - low);
  const start = clamp(time, low, high - length);
  const zoom: Zoom = { start, end: start + length, level, target: { kind: "follow" } };
  return { zooms: zooms.toSpliced(index, 0, zoom), index };
}
