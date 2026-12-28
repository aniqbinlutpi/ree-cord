"""Make an artificial 1440p recording with the frame number as a barcode.

usage: python scripts/make_recording.py <folder> [minutes]
"""
import json
import math
import pathlib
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


if __name__ == "__main__":
    make(pathlib.Path(sys.argv[1]), int(sys.argv[2]) if len(sys.argv) > 2 else 1)
