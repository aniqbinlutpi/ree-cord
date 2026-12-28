// The state of an open recording: edits, undo history, saving and the preview.

import { invoke } from "@tauri-apps/api/core";
import { Preview, type Scenes } from "./preview";
import type { Doc, Edits, Opened, Settings, Trim, Zoom } from "./types";

/** Frames before and after the playhead that are updated during a drag. */
const NEARBY = 300;

const same = (a: Doc, b: Doc) => JSON.stringify(a) === JSON.stringify(b);

export class Editor {
  doc = $state.raw<Doc>()!;
  /** Index of the selected zoom. */
  selected = $state<number>();
  /** Frame on display. */
  index = $state(0);
  playing = $state(false);
  error = $state("");
  preview = $state.raw<Preview>();

  private automatic = $state.raw<Zoom[]>([]);
  private past = $state.raw<Doc[]>([]);
  private future = $state.raw<Doc[]>([]);
  /** The document before the current drag; `undefined` between drags. */
  private before: Doc | undefined;
  private saving = Promise.resolve();
  private refreshing = false;
  private outdated = false;
  private closed = false;

  constructor(readonly info: Opened) {
    this.doc = { settings: info.settings, edits: info.edits };
  }

  get frames(): number {
    return Math.max(1, Math.round(this.info.duration * this.info.fps));
  }
  get time(): number {
    return this.index / this.info.fps;
  }
  get zooms(): Zoom[] {
    return this.doc.edits.zooms ?? this.automatic;
  }
  get trim(): Trim {
    return this.doc.edits.trim ?? { start: 0, end: this.info.duration };
  }
  get canUndo(): boolean {
    return this.past.length > 0;
  }
  get canRedo(): boolean {
    return this.future.length > 0;
  }

  async open(canvas: HTMLCanvasElement) {
    const [scenes] = await Promise.all([this.calculate(this.doc), this.updateAutomatic(this.doc)]);
    const preview = await Preview.open(canvas, this.info, scenes, (text) => (this.error = text));
    if (this.closed) return preview.close();
    preview.onframe = (index) => {
      this.index = index;
      const last = Math.round(this.trim.end * this.info.fps) - 1;
      if (this.playing && index >= last) {
        preview.video.pause();
        if (index > last) preview.seek(last);
      }
    };
    preview.video.onplay = () => (this.playing = true);
    preview.video.onpause = () => (this.playing = false);
    this.preview = preview;
    this.seek(this.trim.start);
    void this.refresh(); // in case something was changed while loading
  }

  close() {
    this.commit();
    this.closed = true;
    this.preview?.close();
  }

  // Playing

  seek(time: number) {
    this.preview?.seek(Math.floor(time * this.info.fps + 1e-6));
  }

  toggle() {
    const video = this.preview?.video;
    if (!video) return;
    if (this.playing) return video.pause();
    const last = Math.round(this.trim.end * this.info.fps) - 1;
    if (this.time < this.trim.start - 0.01 || this.index >= last) this.seek(this.trim.start);
    video.play().catch((problem) => (this.error = String(problem)));
  }

  // Changing. `change` may be called many times during a drag; `commit` then
  // turns them into one step for undo.

  change(change: { settings?: Settings; edits?: Partial<Edits> }) {
    this.before ??= this.doc;
    this.doc = {
      settings: change.settings ?? this.doc.settings,
      edits: { ...this.doc.edits, ...change.edits },
    };
    void this.refresh();
  }

  commit() {
    const before = this.before;
    this.before = undefined;
    if (!before) return;
    void this.refresh(); // the frames that were left out during the drag
    if (same(before, this.doc)) return;
    this.past = [...this.past, before];
    this.future = [];
    this.save();
  }

  undo() {
    this.commit();
    const doc = this.past.at(-1);
    if (!doc) return;
    this.past = this.past.slice(0, -1);
    this.future = [...this.future, this.doc];
    this.show(doc);
  }

  redo() {
    this.commit();
    const doc = this.future.at(-1);
    if (!doc) return;
    this.future = this.future.slice(0, -1);
    this.past = [...this.past, this.doc];
    this.show(doc);
  }

  private show(doc: Doc) {
    if (doc.edits.zooms?.length !== this.doc.edits.zooms?.length) this.selected = undefined;
    this.doc = doc;
    void this.refresh();
    this.save();
  }

  private save() {
    const doc = this.doc;
    // One after another, so that the newest version is written last.
    this.saving = this.saving
      .then(() => invoke<void>("save", { ...doc }))
      .catch((problem) => {
        this.error = `Your changes could not be saved. ${problem}`;
      });
  }

  /** Resolves when all changes are on disk. */
  saved(): Promise<void> {
    this.commit();
    return this.saving;
  }

  private async calculate(doc: Doc, from = 0, to = this.frames): Promise<Scenes> {
    return new Float32Array(await invoke<ArrayBuffer>("scenes", { ...doc, from, to }));
  }

  private async updateAutomatic({ settings }: Doc) {
    this.automatic = await invoke<Zoom[]>("automatic_zooms", { settings });
  }

  /**
   * Updates the preview, first near the playhead and then, after a drag, for
   * the whole recording. Changes that come too fast are skipped.
   */
  private async refresh() {
    this.outdated = true;
    if (this.refreshing || !this.preview) return;
    this.refreshing = true;
    try {
      while (this.outdated && !this.closed) {
        this.outdated = false;
        const from = Math.max(0, this.index - NEARBY);
        const [near] = await Promise.all([
          this.calculate(this.doc, from, this.index + NEARBY),
          this.updateAutomatic(this.doc),
        ]);
        this.preview.setScenes(near, from);
        if (this.outdated || this.before) continue;
        this.preview.setScenes(await this.calculate(this.doc), 0);
      }
    } catch (problem) {
      this.error = String(problem);
    } finally {
      this.refreshing = false;
    }
  }
}
