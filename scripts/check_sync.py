"""Check that clicks and video line up in a recording of the test_target example.

usage: python scripts/check_sync.py <recording folder>
"""
import json
import pathlib
import statistics
import subprocess
import sys

folder = pathlib.Path(sys.argv[1])
video = str(folder / "screen.mp4")
project = json.loads((folder / "project.json").read_text())
events = [json.loads(line) for line in (folder / "events.jsonl").read_text().splitlines()]

times = [
    float(line.split(",")[0])
    for line in subprocess.check_output(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "frame=pts_time",
         "-of", "csv=p=0", video], text=True).split()
]
raw = subprocess.check_output(
    ["ffmpeg", "-v", "error", "-i", video, "-map", "0:v:0", "-fps_mode", "passthrough",
     "-vf", "crop=1000:40:0:0,scale=25:1:flags=area,format=gray", "-f", "rawvideo", "-"])
assert len(raw) == 25 * len(times), (len(raw), len(times))

lags, clocks, flips, drawn_flips, backwards, last, flash = [], [], [], [], 0, None, None
for index, pts in enumerate(times):
    row = raw[index * 25:index * 25 + 25]
    clock = sum((row[bit] > 127) << (23 - bit) for bit in range(24)) / 1000
    if clock > 3600:  # the test window was not on screen yet
        continue
    lags.append((pts, pts - clock))
    clocks.append((pts, clock))
    backwards += last is not None and clock < last
    last = clock
    if flash is not None and (row[24] > 127) != flash:
        flips.append(pts)
        drawn_flips.append(clock)
    flash = row[24] > 127

print(f"duration {project['duration']:.2f} s, {len(times)} frames, "
      f"{len(events)} mouse events, last frame at {times[-1]:.2f} s")
base = statistics.median(lag for _, lag in lags)
spread = [(lag - base) * 60 for _, lag in lags]
third = len(lags) // 3
drift = (statistics.median(l for _, l in lags[-third:]) -
         statistics.median(l for _, l in lags[:third])) * 60
print(f"barcode: drift {drift:+.2f} frames, jitter {min(spread):+.2f}..{max(spread):+.2f} frames, "
      f"{backwards} frames out of order")

clicks = [event["t"] for event in events if event["kind"] == "down"]
print(f"clicks: {len(clicks)} logged, {len(flips)} seen in the video")
sent = [float(line) / 1000 for line in (folder / "clicks.txt").read_text().split()]
# The logged and the sent time of a click differ by the offset between clocks.
offsets = [min((c - s for s in sent), key=lambda o: abs(o + -base)) for c in clicks]
offset = statistics.median(offsets)
print(f"test window clock: spread {(max(offsets) - min(offsets)) * 1000:.2f} ms; "
      f"a drawn frame gets its video time {(base + -offset) * 60:+.2f} frames after drawing")
# Error of the recording itself: video time against the real time of drawing.
errors = [(lag - offset) * 60 for _, lag in lags]
print(f"draw to video delay in frames: median {statistics.median(errors):.2f}, "
      f"first third {statistics.median(errors[:third]):.2f}, "
      f"last third {statistics.median(errors[-third:]):.2f}, "
      f"range {min(errors):.2f}..{max(errors):.2f}")
# Includes the time the test window needs to react and redraw.
delays = [min((flip - click for click in clicks), key=abs) * 60 for flip in flips]
reaction = [min((drawn - s for s in sent), key=abs) * 60 for drawn in drawn_flips]
print(f"click to visible flash: median {statistics.median(delays):.2f} frames, of which the test "
      f"window's own reaction is {statistics.median(reaction):.2f}")
repeats = sum(b == a for (_, a), (_, b) in zip(clocks, clocks[1:]))
print(f"{repeats} of {len(errors)} frames repeat the one before")
at_clicks = [min(((abs(pts - flip), (lag - offset) * 60) for pts, lag in lags))[1] for flip in flips]
# Windows needs one to two frames to show what a program draws. That delay is
# constant and real, so it is limited separately from the variation around it.
delay = statistics.median(errors)
variation = max(abs(error - delay) for error in at_clicks)
print(f"at the clicks: constant delay {delay:.2f}, variation up to {variation:.2f}, "
      f"worst total {max(at_clicks):.2f} frames")
passed = (len(clicks) == len(flips) > 5 and backwards == 0 and abs(drift) < 0.5
          and abs(delay) <= 2 and variation <= 1)
print("PASS" if passed else "FAIL")
sys.exit(not passed)
