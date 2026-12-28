// Must match the Rust types in `ree-cord-core`.

export type Target = { kind: "follow" } | { kind: "fixed"; x: number; y: number };

export interface Zoom {
  start: number;
  end: number;
  level: number;
  target: Target;
}

export interface Trim {
  start: number;
  end: number;
}

export interface Edits {
  /** `null` means the automatic zooms. */
  zooms: Zoom[] | null;
  /** `null` means the whole recording. */
  trim: Trim | null;
}

export type Color = [number, number, number];

export interface Settings {
  zoom: { level: number };
  cursor: { size: number };
  frame: {
    width: number;
    height: number;
    padding: number;
    radius: number;
    background: [Color, Color];
  };
}

/** Everything the user can change. */
export interface Doc {
  settings: Settings;
  edits: Edits;
}

export interface Opened extends Doc {
  name: string;
  screen: [number, number];
  fps: number;
  duration: number;
  clicks: number[];
}
