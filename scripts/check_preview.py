"""Test the app's live preview. It opens the app window for about a minute.

usage: python scripts/check_preview.py make <folder> [minutes]
       python scripts/check_preview.py run <recording folder> [--export] [--reuse]

`make` creates an artificial 1440p recording with the frame number as a barcode.
`run` measures playback and seeking; --export also compares with exported frames;
--reuse checks the results of the last run again without opening the app.
"""
import json
import math
import pathlib
import shutil
import subprocess
import sys

LOOP = 3600  # frames before the artificial video repeats


def make(folder, minutes):
    folder.mkdir(parents=True)
    minute = folder / "minute.mp4"
    encode = subprocess.Popen(
        ["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=2560x1440:rate=60",
         "-f", "rawvideo", "-pixel_format", "gray", "-video_size", "24x1", "-framerate", "60",
         "-i", "pipe:0", "-filter_complex",
         "[1]scale=960:40:flags=neighbor[code];[0][code]overlay=shortest=1:format=gbrp,"
         "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
         "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
         "-color_range", "tv", "-c:v", "h264_nvenc", "-preset", "p1", "-rc", "cbr",
         "-b:v", "30M", "-g", "60", "-frames:v", str(LOOP), str(minute)],
        stdin=subprocess.PIPE)
    for frame in range(LOOP):
        encode.stdin.write(bytes(255 * (frame >> (23 - bit) & 1) for bit in range(24)))
    encode.stdin.close()
    assert encode.wait() == 0
    subprocess.run(["ffmpeg", "-v", "error", "-stream_loop", str(minutes - 1), "-i", str(minute),
                    "-c", "copy", "-movflags", "+faststart", str(folder / "screen.mp4")],
                   check=True)
    minute.unlink()
    with open(folder / "events.jsonl", "w") as out:
        write = lambda t, kind, x, y: out.write(
            json.dumps({"t": t, "kind": kind, "x": float(x), "y": float(y)}) + "\n")
        for step in range(minutes * 600):
            t = step / 10
            x, y = 1280 + 1000 * math.sin(t / 3), 720 + 600 * math.sin(t / 5)
            write(t, "move", x, y)
            if step % 100 in (50, 60):
                write(t + 0.01, "down", x, y)
                write(t + 0.08, "up", x, y)
    (folder / "project.json").write_text(json.dumps(
        {"version": 1, "width": 2560, "height": 1440, "scale": 1.0, "duration": minutes * 60.0}))


def measure(folder, results):
    shutil.rmtree(results, ignore_errors=True)
    app = pathlib.Path("target/release/ree-cord-app").resolve()
    subprocess.run([str(app), str(folder), "--test", str(results)], timeout=120, check=True)


def run(folder, export, reuse):
    results = pathlib.Path("target/preview-test")
    if not reuse:
        measure(folder, results)
    result = json.loads((results / "result.json").read_text())
    if result.get("failed") or result["error"]:
        sys.exit(f"FAIL: {result.get('failed')} {result['error']}")

    seeks, play = result["seeks"], result["playback"]
    coded = "minutes" in folder.name
    slowest = max(seek["ms"] for seek in seeks)
    wrong = [s for s in seeks if s["shown"] != s["target"]
             or coded and s["barcode"] != s["target"] % LOOP]
    checks = {
        f"playback {play['fps']:.1f} fps, {play['skipped']} of about 600 frames skipped, "
        f"longest gap {play['longestGap']:.0f} ms": play["fps"] >= 58,
        f"seeking: slowest {slowest:.0f} ms, median "
        f"{sorted(s['ms'] for s in seeks)[len(seeks) // 2]:.0f} ms": slowest <= 200,
        f"seeking: {len(wrong)} of {len(seeks)} showed a wrong frame {wrong[:3]}": not wrong,
    }
    if coded:
        late = [pair for pair in play["pairs"] if pair[0] % LOOP != pair[1]]
        checks[f"playback: {len(late)} of {len(play['pairs'])} pictures did not match their "
               f"frame number {late[:3]}"] = not late
    if export:
        checks.update(compare(folder, results, result))
    for text, passed in checks.items():
        print("PASS" if passed else "FAIL", text)
    sys.exit(not all(checks.values()))


def compare(folder, results, result):
    video = results / "export.mp4"
    cli = pathlib.Path("target/release/ree-cord").resolve()
    subprocess.run([str(cli), "render", str(folder), "--out", str(video)],
                   check=True, stdout=subprocess.DEVNULL)
    width, height = result["info"]["output"]
    checks = {}
    size = ["-f", "rawvideo", "-pixel_format", "rgba", "-video_size", f"{width}x{height}"]
    for frame in result["saved"]:
        index = frame["index"]
        exported = subprocess.check_output(
            ["ffmpeg", "-v", "error", "-ss", f"{(index - 0.5) / 60:.5f}", "-i", str(video),
             "-frames:v", "1", "-vf", "scale,format=rgba", "-f", "rawvideo", "-"])
        (results / "export.rgba").write_bytes(exported)

        def similarity(w, h, x, y, dx, dy):
            log = subprocess.run(
                ["ffmpeg", "-hide_banner", *size, "-i", str(results / f"{index}.rgba"), *size,
                 "-i", str(results / "export.rgba"), "-lavfi",
                 f"[0]format=gbrp,crop={w}:{h}:{x}:{y}[a];"
                 f"[1]format=gbrp,crop={w}:{h}:{x + dx}:{y + dy}[b];[a][b]psnr",
                 "-f", "null", "-"], capture_output=True, text=True).stderr
            return float(log.split("average:")[1].split()[0])

        def in_place(w, h, x, y):
            """Whether the parts fit best without moving one of them."""
            shifts = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
            return max(shifts, key=lambda s: similarity(w, h, x, y, *s)) == (0, 0)

        whole = similarity(width - 2, height - 2, 1, 1, 0, 0)
        x, y = (max(1, min(int(at) - 10, limit - 51))
                for at, limit in zip(frame["cursor"], (width, height)))
        placed = in_place(width - 2, height - 2, 1, 1), in_place(50, 50, x, y)
        checks[f"frame {index}: similarity {whole:.1f} dB, picture in place: {placed[0]}, "
               f"cursor in place: {placed[1]}"] = all(placed) and whole >= 35
    return checks


if __name__ == "__main__":
    target = pathlib.Path(sys.argv[2])
    if sys.argv[1] == "make":
        make(target, int(sys.argv[3]) if len(sys.argv) > 3 else 1)
    else:
        run(target, "--export" in sys.argv, "--reuse" in sys.argv)
