// Measures the preview. Runs only with `--test`, see `main.rs`.

import { invoke } from "@tauri-apps/api/core";
import type { Preview } from "./preview";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Frame number from the 24-square barcode that `scripts/check_preview.py` draws. */
function readBarcode(video: HTMLVideoElement, context: OffscreenCanvasRenderingContext2D) {
  context.drawImage(video, 0, 0, 960, 40, 0, 0, 960, 40);
  const row = context.getImageData(0, 20, 960, 1).data;
  let value = 0;
  for (let bit = 0; bit < 24; bit++) value = value * 2 + (row[(bit * 40 + 20) * 4]! > 127 ? 1 : 0);
  return value;
}

async function measure(preview: Preview) {
  const { video, frames, info } = preview;
  const show = preview.onframe;
  const barcode = new OffscreenCanvas(960, 40).getContext("2d", { willReadFrequently: true })!;

  const seekTo = (index: number) =>
    new Promise<number>((resolve, reject) => {
      const started = performance.now();
      const timer = setTimeout(() => reject(new Error(`seek to ${index} took over 5 s`)), 5000);
      preview.onframe = (shown) => {
        show(shown);
        if (video.seeking && shown !== index) return;
        clearTimeout(timer);
        resolve(performance.now() - started);
      };
      preview.seek(index);
    });

  const seeks = [];
  for (let i = 1; i <= 20; i++) {
    // Spread over the whole recording, in a jumpy order.
    const target = Math.floor((((i * 7) % 20) + 0.37) / 20 * (frames - 1));
    const ms = await seekTo(target);
    seeks.push({ target, shown: preview.index, barcode: readBarcode(video, barcode), ms });
  }

  // Playback speed, from the middle of the recording.
  await seekTo(Math.floor(frames / 3));
  const shownAt: number[] = [];
  const shown: number[] = [];
  preview.onframe = (index) => {
    show(index);
    shownAt.push(performance.now());
    shown.push(index);
  };
  await video.play();
  await wait(1000);
  shownAt.length = shown.length = 0;
  await wait(10000);
  const times = [...shownAt];
  const indexes = [...shown];
  // The same, also checking that each picture is the frame we think it is.
  const pairs: [number, number][] = [];
  preview.onframe = (index) => {
    show(index);
    pairs.push([index, readBarcode(video, barcode)]);
  };
  await wait(3000);
  video.pause();
  await wait(300);

  const gaps = times.slice(1).map((time, i) => time - times[i]!);
  const playback = {
    fps: ((times.length - 1) * 1000) / (times.at(-1)! - times[0]!),
    skipped: indexes.at(-1)! - indexes[0]! + 1 - new Set(indexes).size,
    longestGap: Math.max(...gaps),
    pairs,
  };

  const saved = [];
  for (const part of [0.1, 0.3, 0.5, 0.7, 0.9]) {
    const index = Math.floor(part * (frames - 1));
    await seekTo(index);
    await wait(100);
    const pixels = await preview.pixels();
    await invoke("save_test", pixels, { headers: { name: `${preview.index}.rgba` } });
    saved.push({ index: preview.index, cursor: preview.cursor(preview.index) });
  }
  preview.onframe = show;
  return { info, frames, seeks, playback, saved, visible: document.visibilityState };
}

export async function runTest(preview: Preview | undefined, error: () => string) {
  if (preview && !preview.info.test) return;
  let result: object = {};
  try {
    if (preview) result = await measure(preview);
  } catch (problem) {
    result = { failed: String(problem) };
  }
  const bytes = new TextEncoder().encode(JSON.stringify({ ...result, error: error() }));
  // Refused, and ignored, outside a test.
  await invoke("save_test", bytes, { headers: { name: "result.json" } }).catch(() => {});
  await invoke("finish_test");
}
