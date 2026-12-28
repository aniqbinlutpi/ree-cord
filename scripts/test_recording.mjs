// Records from the app. Covers the main screen for about 20 seconds and uses
// the real mouse and keyboard. usage: node scripts/test_recording.mjs

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { check, finish, start, until, wait } from "./app_driver.mjs";

const folder = "target/test-recordings";
rmSync(folder, { recursive: true, force: true });
mkdirSync(folder, { recursive: true });

function powershell(script) {
  const types = `Add-Type @'
using System; using System.Runtime.InteropServices;
public struct P { public int X, Y; } public struct R { public int L, T, R2, B; }
public static class U {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(P p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
}
'@
[void][U]::SetProcessDPIAware()
`;
  return execFileSync("powershell", ["-NoProfile", "-Command", types + script]).toString().trim();
}
const findBar = `$h=[U]::FindWindowW([NullString]::Value,'ree-cord recording'); $r=New-Object R; [void][U]::GetWindowRect($h,[ref]$r);`;
// Clicks only if the bar is really under the pointer.
const clickStop = `${findBar}
$p=New-Object P; $p.X=$r.R2-45; $p.Y=($r.T+$r.B)/2
if ([U]::GetAncestor([U]::WindowFromPoint($p),2) -ne $h) { 'covered'; exit }
[void][U]::SetCursorPos($p.X,$p.Y); [U]::mouse_event(1,1,0,0,[UIntPtr]::Zero); Start-Sleep -m 100
[U]::mouse_event(2,0,0,0,[UIntPtr]::Zero); Start-Sleep -m 60; [U]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
"$($r.L) $($r.T) $($r.R2) $($r.B)"`;
const pressShortcut = `foreach ($k in 0x11,0x10,0x78) { [U]::keybd_event($k,0,0,[UIntPtr]::Zero) }
foreach ($k in 0x78,0x10,0x11) { [U]::keybd_event($k,0,2,[UIntPtr]::Zero) }`;

/** Share of pixels as dark as the app's own windows in a part of the last frame, and in the first frame. */
function dark(file, [x, y, w, h], from) {
  const pixels = execFileSync("ffmpeg", ["-v", "error", ...from, "-i", file, "-frames:v", "1", "-vf",
    `crop=${w}:${h}:${x}:${y},format=gray`, "-f", "rawvideo", "-"], { maxBuffer: 1e8 });
  return pixels.filter((value) => value < 50).length / pixels.length;
}

const app = await start(["--recordings", folder]);
try {
  await app.main.screenshot("target/start.png");
  check("an empty start screen says what to do", (await app.main.text()).includes("Press Record"));

  for (const way of ["button", "shortcut"]) {
    const target = spawn("target/release/examples/test_target.exe", ["12", "demo"]);
    const targetClosed = new Promise((resolve) => target.on("exit", resolve));
    let printed = "";
    target.stdout.on("data", (data) => (printed += data));
    await wait(700);
    await app.main.click(".record");
    await until("recording", async () => (await app.bar.text()).includes("0:01"));
    if (way === "button") await app.bar.screenshot("target/bar.png");
    await until("three clicks", () => printed.trim().split(/\s+/).length >= 3);
    await wait(700);
    const box = powershell(way === "button" ? clickStop : `${pressShortcut}\n${findBar} "$($r.L) $($r.T) $($r.R2) $($r.B)"`);
    if (box === "covered") throw new Error("another window covers the bar");
    const stopped = Date.now();
    await until("the editor", async () => (await app.main.text()).includes("Export"));
    check(`${way}: the editor opened ${Date.now() - stopped} ms after stopping`, true);
    target.kill();
    await targetClosed;

    const name = readdirSync(folder).sort().at(-1);
    const dir = `${folder}/${name}`;
    const events = readFileSync(`${dir}/events.jsonl`, "utf8").trim().split("\n").map((line) => JSON.parse(line));
    const count = (kind) => events.filter((event) => event.kind === kind).length;
    check(`${way}: ${count("down")} presses and ${count("up")} releases, 3 expected`, count("down") === 3 && count("up") === 3);
    const [left, top, right, bottom] = box.split(" ").map(Number);
    const area = [left, top, right - left, bottom - top];
    const video = `${dir}/screen.mp4`;
    const bar = dark(video, area, ["-sseof", "-1"]);
    check(`${way}: the bar (${area}) is not in the video, dark: ${bar.toFixed(4)}`, area[2] > 300 && bar < 0.001);
    const { width, height, duration } = JSON.parse(readFileSync(`${dir}/project.json`));
    const first = dark(video, [0, 50, width, height - 50], []);
    check(`${way}: the app window is not in the first frame, dark: ${first.toFixed(4)}`, first < 0.02);
    const length = execFileSync("ffprobe", ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", video]);
    check(`${way}: ${duration.toFixed(2)} s recorded, video ${Number(length).toFixed(2)} s`, Math.abs(duration - length) < 0.05);
    const visible = powershell(`${findBar} [U]::IsWindowVisible($h)`);
    check(`${way}: the bar is gone`, visible === "False");
    await app.main.screenshot("target/editor.png");
    await app.main.click("button", "← Recordings");
    await app.main.find(".item", name);
  }

  // The app crashes while recording.
  await app.main.click(".record");
  await until("recording", async () => (await app.bar.text()).includes("0:02"));
  await app.stop();
  await wait(1500);
  const name = readdirSync(folder).sort().at(-1);
  execFileSync("ffmpeg", ["-v", "error", "-xerror", "-i", `${folder}/${name}/screen.mp4`, "-f", "null", "-"]);
  check("after a crash, the raw video still plays", !existsSync(`${folder}/${name}/project.json`));
  const again = await start(["--recordings", folder]);
  await again.main.find(".item", "Interrupted");
  check("the interrupted recording is listed", true);
  await again.main.screenshot("target/list.png");
  await again.stop();
} finally {
  await app.stop();
}
finish();
