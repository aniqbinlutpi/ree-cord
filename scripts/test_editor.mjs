// Edits a recording in the app, then checks the preview, undo, saving and export.
// usage: node scripts/test_editor.mjs <recording folder>   [--speed]
// It works on a copy. --speed only measures how quickly edits appear, and playback.

import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, linkSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { check, finish, start, until, wait } from "./app_driver.mjs";

const source = process.argv[2];
const speedOnly = process.argv.includes("--speed");
const dir = "target/test-editor";
rmSync(dir, { recursive: true, force: true });
mkdirSync(dir, { recursive: true });
for (const name of ["project.json", "events.jsonl"]) copyFileSync(`${source}/${name}`, `${dir}/${name}`);
linkSync(`${source}/screen.mp4`, `${dir}/screen.mp4`); // only ever read
const saved = (name) => JSON.parse(readFileSync(`${dir}/${name}.json`));
const close = (a, b, by = 0.06) => Math.abs(a - b) <= by;

let app = await start([dir]);
let page = app.main;
const doc = () => page.run(() => editor.doc);
const zooms = () => page.run(() => editor.zooms);
const ready = () => until("the preview", () => page.run(() => !!window.editor?.preview));

/** Measures the time from the last change of each edit to the new preview. */
const watch = () =>
  page.run(() => {
    window.delays = [];
    let changed;
    const { change } = editor;
    editor.change = (...args) => {
      changed = performance.now();
      change.apply(editor, args);
    };
    const { preview } = editor;
    const { setScenes } = preview;
    preview.setScenes = (...args) => {
      setScenes.apply(preview, args);
      if (!editor.outdated && changed) {
        const from = changed;
        changed = undefined;
        preview.device.queue
          .onSubmittedWorkDone()
          .then(() => delays.push([performance.now() - from, window.edit]));
      }
    };
  });

/** X position of a time on the timeline, and Y of a row. */
async function at(time, row) {
  const track = await page.find(`.row.${row}`);
  return [track.left + (time / duration) * track.width, track.y];
}
const { duration } = JSON.parse(readFileSync(`${source}/project.json`));
const fps = 60;
const settle = () => until("saving", () => page.run(async () => (await editor.saving, !editor.refreshing)));

async function slowest() {
  const delays = (await page.run(() => window.delays)).sort((a, b) => b[0] - a[0]);
  console.log("slowest:", delays.slice(0, 5).map(([ms, edit]) => `${ms.toFixed(0)} ms ${edit ?? ""}`).join(", "));
  const usual = delays[delays.length >> 1][0].toFixed(0);
  check(`edits appear in ${delays[0][0].toFixed(0)} ms at most, usually ${usual} ms (${delays.length} measured)`, delays[0][0] <= 100);
}

async function measureSpeed() {
  const list = await zooms();
  const zoom = list[list.length >> 1];
  const middle = (zoom.start + zoom.end) / 2;
  await page.run((time) => editor.seek(time), middle);
  await wait(300);
  await page.run((time) => (editor.selected = editor.zooms.findIndex((z) => z.start <= time && time < z.end)), middle);
  const slider = await page.find("aside label input");
  await page.drag(slider.left + slider.width * 0.2, slider.y, slider.left + slider.width * 0.9, slider.y, 40);
  await settle();
  check("the level changed", (await zooms()).some((z) => z.level > 3));
  await page.key("z", "KeyZ", 90, 2);
  await settle();
  await slowest();

  // Playback while nothing else happens.
  await page.run(() => editor.toggle());
  await wait(1000);
  const { frames, seconds } = await page.run(async () => {
    const shown = new Set();
    const { onframe } = editor.preview;
    const started = performance.now();
    editor.preview.onframe = (index) => (onframe(index), shown.add(index));
    await new Promise((resolve) => setTimeout(resolve, 8000));
    return { frames: shown.size, seconds: (performance.now() - started) / 1000 };
  });
  check(`playback ${(frames / seconds).toFixed(1)} frames per second`, frames / seconds >= 58);
}

try {
  await ready();
  await watch();
  const automatic = await zooms();
  if (speedOnly) {
    await measureSpeed();
    await app.stop();
    finish();
    process.exit();
  }
  
  check(`${automatic.length} automatic zooms are shown`, (await page.run(() => document.querySelectorAll(".zoom").length)) === automatic.length);
  const history = [await doc()];
  async function edited(text, passed) {
    await settle();
    await page.run((text) => (window.edit = `after ${text}`), text);
    history.push(await doc());
    check(text, passed);
    const now = history.at(-1);
    check("  saved at once", JSON.stringify(saved("edits")) === JSON.stringify(now.edits) &&
      JSON.stringify(saved("settings")) === JSON.stringify(now.settings));
  }

  // Move the first zoom 0.6 s later.
  let list = await zooms();
  let zoom = list[0];
  const middle = (zoom.start + zoom.end) / 2;
  await page.drag(...(await at(middle, "zooms")), (await at(middle + 0.6, "zooms"))[0]);
  let after = (await zooms())[0];
  await edited("move", close(after.start, zoom.start + 0.6) && close(after.end - after.start, zoom.end - zoom.start, 0.001));

  // Drag its right edge 1 s to the left.
  zoom = after;
  let edge = (await at(zoom.end, "zooms"))[0] - 4;
  await page.drag(edge, (await at(0, "zooms"))[1], edge + (await at(1, "zooms"))[0] - (await at(2, "zooms"))[0]);
  after = (await zooms())[0];
  await edited("resize", close(after.end, zoom.end - 1) && after.start === zoom.start);

  // Change its level in the panel.
  await page.run(() => {
    const input = [...document.querySelectorAll("label")].find((l) => l.innerText.startsWith("Level")).querySelector("input");
    input.value = 2.5;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await edited("level", (await zooms())[0].level === 2.5);

  // A fixed point near the bottom right.
  await page.click("button", "Fixed point");
  await edited("fixed point", (await zooms())[0].target.kind === "fixed");
  const picker = await page.find(".picker");
  await page.drag(picker.x, picker.y, picker.left + picker.width * 0.7, picker.top + picker.height * 0.6);
  const [width, height] = await page.run(() => editor.info.screen);
  const { target } = (await zooms())[0];
  await edited("choosing the point", close(target.x, width * 0.7, 20) && close(target.y, height * 0.6, 20));
  await page.screenshot("target/zoom.png");

  // Delete the second zoom, then add one in the gap.
  zoom = (await zooms())[1];
  await page.drag(...(await at((zoom.start + zoom.end) / 2, "zooms")), (await at((zoom.start + zoom.end) / 2, "zooms"))[0], undefined, 0);
  await page.key("Delete", "Delete", 46);
  await edited("delete", (await zooms()).length === automatic.length - 1);
  await page.doubleClick(...(await at(zoom.start + 0.5, "zooms")));
  after = (await zooms())[1];
  await edited("add", (await zooms()).length === automatic.length && close(after.start, zoom.start + 0.5));

  // Trim both ends.
  const grab = async (time, by) => {
    const [x, y] = await at(time, "trim");
    await page.drag(x + by, y, (await at(time === 0 ? 1.5 : duration - 2, "trim"))[0] + by);
  };
  await grab(0, 6);
  await edited("trim the start", close((await doc()).edits.trim.start, 1.5));
  await grab(duration, -6);
  await edited("trim the end", close((await doc()).edits.trim.end, duration - 2));

  // Playing stays inside the trimmed part.
  await page.run(() => editor.seek(editor.trim.end - 0.5));
  await wait(200);
  await page.key(" ", "Space", 32, 0, " ");
  await until("playing", () => page.run(() => editor.playing));
  await until("the end", () => page.run(() => !editor.playing));
  const end = await page.run(() => editor.index);
  check(`playing stops at the trimmed end (frame ${end})`, close(end / fps, duration - 2, 0.1));
  await page.key(" ", "Space", 32, 0, " ");
  await wait(400);
  await page.key(" ", "Space", 32, 0, " ");
  const begin = await page.run(() => editor.time);
  check(`playing again starts at the trimmed start (${begin.toFixed(2)} s)`, begin >= 1.4 && begin < 2.5);

  // Undo everything, then redo everything.
  const same = async (index) => JSON.stringify(await doc()) === JSON.stringify(history[index]);
  let right = true;
  for (let i = history.length - 2; i >= 0; i--) {
    await page.key("z", "KeyZ", 90, 2);
    right &&= await same(i);
  }
  check(`undo goes back through ${history.length - 1} edits`, right && !(await page.run(() => editor.canUndo)));
  await settle();
  check("  and is saved", saved("edits").zooms === null);
  for (let i = 1; i < history.length; i++) {
    await page.key("y", "KeyY", 89, 2);
    right &&= await same(i);
  }
  check("redo brings them back", right && !(await page.run(() => editor.canRedo)));
  await page.click("button", "Reset to automatic");
  check("reset to automatic", JSON.stringify(await zooms()) === JSON.stringify(automatic));
  await page.click("button", "Undo");
  await settle();

  await slowest();

  // Kill the app right after an edit: nothing may be lost.
  const last = await doc();
  await app.stop();
  await wait(1000);
  app = await start([dir]);
  page = app.main;
  await ready();
  check("all edits are there after a restart", JSON.stringify(await doc()) === JSON.stringify(last));

  // Preview pictures, compared with the export.
  const first = Math.round(last.edits.trim.start * fps);
  const frames = Math.round(last.edits.trim.end * fps) - first;
  const pictures = [];
  for (const part of [0.02, 0.12, 0.3, 0.55, 0.8, 0.97]) {
    const index = first + Math.floor(part * frames);
    await page.run((index) => editor.preview.seek(index), index);
    await until("the frame", () => page.run((index) => editor.index === index && !editor.preview.video.seeking, index));
    const png = await page.run(async () => {
      const { width, height } = document.querySelector(".middle > canvas");
      const copy = new OffscreenCanvas(width, height);
      editor.preview.draw(); // readable only right after drawing
      copy.getContext("2d").drawImage(document.querySelector(".middle > canvas"), 0, 0);
      const bytes = new Uint8Array(await (await copy.convertToBlob()).arrayBuffer());
      return bytes.toBase64();
    });
    writeFileSync(`${dir}/${index}.png`, Buffer.from(png, "base64"));
    pictures.push(index);
  }
  execFileSync("target/release/ree-cord.exe", ["render", dir, "--out", `${dir}/export.mp4`]);
  const count = execFileSync("ffprobe", ["-v", "error", "-show_entries", "stream=nb_frames", "-of", "csv=p=0", `${dir}/export.mp4`]);
  check(`the export has ${frames} frames`, Number(count) === frames);
  for (const index of pictures) {
    const fits = [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1]].map(([dx, dy]) => {
      const { stderr } = spawnSync("ffmpeg", ["-hide_banner", "-i", `${dir}/${index}.png`, "-i", `${dir}/export.mp4`, "-frames:v", "1", "-lavfi",
        `[0]format=gbrp,crop=iw-2:ih-2:1:1[a];[1]select=eq(n\\,${index - first}),scale,format=gbrp,crop=iw-2:ih-2:${1 + dx}:${1 + dy}[b];[a][b]psnr`,
        "-f", "null", "-"]);
      return Number(/average:(\S+)/.exec(stderr)[1]);
    });
    const best = Math.max(...fits) === fits[0];
    check(`frame ${index}: preview matches the export, ${fits[0]} dB, in place: ${best}`, best && fits[0] >= 35);
  }
} finally {
  await app.stop();
}
finish();
