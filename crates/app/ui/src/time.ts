/** Seconds as `m:ss`, or `m:ss.d` with `tenths`. */
export function clock(seconds: number, tenths = false): string {
  const units = Math.floor(seconds * (tenths ? 10 : 1) + 1e-6);
  const whole = tenths ? Math.floor(units / 10) : units;
  const text = `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
  return tenths ? `${text}.${units % 10}` : text;
}
