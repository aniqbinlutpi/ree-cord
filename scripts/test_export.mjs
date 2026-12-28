// Tests the look settings, the export and its errors, with the real dialogs.
// usage: node scripts/test_export.mjs <recording folder>   (works on a copy)

import { execFile, execFileSync } from "node:child_process";
import { copyFileSync, existsSync, linkSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { appExe, check, finish, start, until, wait } from "./app_driver.mjs";

const source = process.argv[2];
const dir = "target/test-export";
const out = path.resolve(dir, "out");
rmSync(dir, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const name of ["project.json", "events.jsonl"]) copyFileSync(`${source}/${name}`, `${dir}/${name}`);
linkSync(`${source}/screen.mp4`, `${dir}/screen.mp4`); // only ever read
const files = () => readdirSync(out).sort().join(" ");

/** Fills in a native dialog of the app and presses one of its buttons. */
function answer(title, button, file = "") {
  const script = `Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class U {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
}
'@
$A=[Windows.Automation.AutomationElement]; $T=[Windows.Automation.TreeScope]
function Is($property,$value) { New-Object Windows.Automation.PropertyCondition $A::$property,$value }
function Find($root,$condition,$class) {
  for($i=0;$i -lt 50;$i++){
    $e=$root.FindAll($T::Descendants,$condition) | ? { $_.Current.ClassName -match $class } | select -First 1
    if($e){return $e}; Start-Sleep -m 100 }
  throw "not found: $class $($condition.Value)" }
$app=$A::RootElement.FindFirst($T::Children,(New-Object Windows.Automation.AndCondition (Is ProcessIdProperty ${app.process.pid}),(Is NameProperty 'ree-cord')))
$d=Find $app (Is NameProperty '${title}') '32770'
if ('${file}') {
  Start-Sleep -m 700 # the dialog fills in its own suggestion first
  $edit=Find $d (Is AutomationIdProperty '1001') '^Edit$'
  [void][U]::SendMessageW($edit.Current.NativeWindowHandle,0xC,[IntPtr]::Zero,'${file}') # WM_SETTEXT
}
$b=Find $d (Is NameProperty '${button}') 'Button'
if ($b.Current.NativeWindowHandle) { [void][U]::PostMessageW($b.Current.NativeWindowHandle,0xF5,[IntPtr]::Zero,[IntPtr]::Zero) } # BM_CLICK
else { $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }`;
  return new Promise((resolve, reject) =>
    execFile("powershell", ["-NoProfile", "-Command", script], (error, _, stderr) =>
      error ? reject(new Error(stderr)) : resolve()),
  );
}

let app = await start([dir]);
let page = app.main;
const ready = () => until("the preview", () => page.run(() => !!window.editor?.preview));
const dialog = () => page.run(() => document.querySelector("dialog")?.innerText ?? "");
const exportTo = (file) =>
  page.run(async (out) => {
    const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
    const progress = `__CHANNEL__:${transformCallback(() => {})}`;
    return invoke("export", { out, ...editor.doc, progress }).catch(String);
  }, file);

try {
  await ready();

  // Look settings.
  const slide = async (label, share) => {
    const box = await page.run((label) => {
      const found = [...document.querySelectorAll("aside label")].find((l) => l.innerText.startsWith(label));
      const { x, y, width, height } = found.querySelector("input").getBoundingClientRect();
      return { x, y: y + height / 2, width };
    }, label);
    await page.drag(box.x + box.width * 0.4, box.y, box.x + box.width * share, box.y);
  };
  await page.click("[title=Ocean]");
  await slide("Padding", 0.75);
  await slide("Corners", 0.9);
  await slide("Cursor", 0.95);
  await slide("Zoom level", 0.8);
  await wait(300);
  const { settings } = await page.run(() => editor.doc);
  check(`look: ${JSON.stringify([settings.frame, settings.cursor.size, settings.zoom.level])}`,
    settings.frame.background[0][0] === 33 && settings.frame.padding > 0.13 && settings.frame.radius > 0.05 &&
      settings.cursor.size > 3.5 && settings.zoom.level > 3);
  check("  saved", JSON.stringify(JSON.parse(readFileSync(`${dir}/settings.json`)).frame) === JSON.stringify(settings.frame));
  check("  automatic zooms use the new level", await page.run(() => editor.zooms.every((zoom) => zoom.level === editor.doc.settings.zoom.level)));
  await page.run(() => editor.seek((editor.zooms[0].start + editor.zooms[0].end) / 2));
  await wait(300);
  await page.screenshot("target/look.png");

  // Leaving the save dialog.
  await page.click("button", "Export");
  await answer("Export video", "Cancel");
  await until("the dialog to close", async () => (await dialog()) === "");
  check("cancelling the save dialog changes nothing", files() === "");

  // Cancelling an export that would replace a file.
  const keep = path.join(out, "keep.mp4");
  writeFileSync(keep, "old");
  await page.click("button", "Export");
  await answer("Export video", "Save", keep);
  await answer("Confirm Save As", "Yes");
  await until("progress", async () => /[1-9]%/.test(await dialog()), 15000);
  await page.screenshot("target/export.png");
  await page.click("dialog button", "Cancel");
  await until("the dialog to close", async () => (await dialog()) === "");
  check("a cancelled export leaves the old file and nothing else", files() === "keep.mp4" && readFileSync(keep, "utf8") === "old");

  // Closing the app during an export.
  await page.click("button", "Export");
  await answer("Export video", "Save", path.join(out, "closed.mp4"));
  await until("progress", async () => /[1-9]%/.test(await dialog()), 15000);
  execFileSync("powershell", ["-NoProfile", "-Command", `[void](Get-Process -Id ${app.process.pid}).CloseMainWindow()`]);
  await answer("Export is running", "Stop and close");
  await Promise.race([app.closed, wait(5000)]);
  check("closing during an export stops it cleanly", app.process.exitCode === 0 && files() === "keep.mp4");

  // Errors.
  app = await start([dir]);
  page = app.main;
  await ready();
  const errors = {
    "a missing folder": [await exportTo("Q:\\nowhere\\a.mp4"), "folder is missing"],
    "a wrong ending": [await exportTo(path.join(out, "a.txt")), ".mp4"],
    "the recording itself": [await exportTo(path.resolve(dir, "screen.mp4")), "overwrite the recording"],
  };
  const lock = `$f=[IO.File]::Open('${keep}','Open','Read','None'); 'locked'; Start-Sleep 20`;
  const locker = execFile("powershell", ["-NoProfile", "-Command", lock]);
  await new Promise((resolve) => locker.stdout.once("data", resolve));
  errors["a file in use"] = [await exportTo(keep), "open in another program"];
  locker.kill();
  for (const [name, [message, expected]] of Object.entries(errors)) {
    check(`${name}: ${String(message).replaceAll("\n", " ")}`, String(message).includes(expected));
  }
  check("errors leave no files", files() === "keep.mp4");

  // A complete export, and showing it in its folder.
  const done = path.join(out, "done.mp4");
  await page.click("button", "Export");
  await answer("Export video", "Save", done);
  await until("the finished video", async () => (await dialog()).includes("ready"), 60000);
  check(`the export is complete (${(statSync(done).size / 1e6).toFixed(1)} MB)`, files() === "done.mp4 keep.mp4");
  execFileSync("ffmpeg", ["-v", "error", "-xerror", "-i", done, "-f", "null", "-"]);
  await page.click("dialog button", "Show in folder");
  const shown = execFileSync("powershell", ["-NoProfile", "-Command", `for($i=0;$i -lt 40;$i++){
    $w=(New-Object -ComObject Shell.Application).Windows() | ? { $_.Document.Folder.Self.Path -eq '${out}' }
    if($w){ 'shown'; $w | % { $_.Quit() }; break }; Start-Sleep -m 200 }`]).toString();
  check("the folder opens", shown.includes("shown"));
  await app.stop();

  // A full disk, simulated: a copy of the app with a stand-in for its bundled
  // ffmpeg, which fails like the real one.
  const fake = path.resolve(dir, "fake");
  mkdirSync(`${fake}/ffmpeg`, { recursive: true });
  copyFileSync(appExe, `${fake}/app.exe`);
  const real = execFileSync("where", ["ffmpeg"]).toString().split(/\r?\n/)[0];
  writeFileSync(`${fake}/fake.rs`, `use std::process::{Command, exit};
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.last().is_some_and(|a| a.to_string_lossy().ends_with("unfinished.mp4")) {
        std::fs::write(args.last().unwrap(), "part").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        eprintln!("av_interleaved_write_frame(): No space left on device");
        exit(228);
    }
    exit(Command::new(r"${real}").args(&args).status().unwrap().code().unwrap_or(1));
}`);
  execFileSync("rustc", ["-o", `${fake}/ffmpeg/ffmpeg.exe`, `${fake}/fake.rs`]);
  app = await start([dir], `${fake}/app.exe`);
  page = app.main;
  await ready();
  await page.click("button", "Export");
  await answer("Export video", "Save", path.join(out, "full.mp4"));
  const text = await until("the error", async () => ((await dialog()).includes("not exported") ? dialog() : ""), 20000)
    .catch(async (problem) => { throw new Error(`${problem.message}; shown: ${await dialog()}`); });
  await page.screenshot("target/full.png");
  check(`full disk: ${text.replaceAll("\n", " ")}`, text.includes("The disk is full"));
  check("  and no unfinished file is left", files() === "done.mp4 keep.mp4");
} finally {
  await app.stop();
}
finish();
