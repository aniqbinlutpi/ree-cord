"""Write crates/app/THIRD-PARTY-LICENSES.txt for the installer.

usage: python scripts/collect_licenses.py   (after `npm install` in crates/app/ui)
"""
import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).parent.parent
FFMPEG = """FFmpeg is included as a separate program in the folder "ffmpeg", under the GNU
Lesser General Public License, version 3 (see ffmpeg/LICENSE.txt; the GNU General
Public License it refers to is at the end of this file). You may replace the
files in that folder with your own build.

Source code of this build:   https://github.com/FFmpeg/FFmpeg/tree/b19b76de55
Scripts and libraries used:  https://github.com/FFmpeg-Builds/FFmpeg-Builds/tree/autobuild-2026-11-30-12-45
"""


def texts(folder):
    files = sorted(path for path in pathlib.Path(folder).iterdir()
                   if path.is_file() and re.match(r"(?i)(licen[sc]e|copying|notice|copyright|unlicense)", path.name))
    return "\n\n".join(path.read_text("utf8", errors="replace").strip() for path in files)


def run(*command):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, encoding="utf8").stdout


used = set(run("cargo", "tree", "-p", "ree-cord-app", "-e", "normal", "--prefix", "none", "--target",
               "x86_64-pc-windows-msvc", "-f", "{p}").replace(" (proc-macro)", "").splitlines())
packages = []
for package in json.loads(run("cargo", "metadata", "--format-version", "1"))["packages"]:
    label = f"{package['name']} v{package['version']}"
    if package["source"] and label in used:
        folder = pathlib.Path(package["manifest_path"]).parent
        packages.append((label, package["license"] or "see text", texts(folder)))
for name in ("svelte", "@tauri-apps/api"):
    folder = ROOT / "crates/app/ui/node_modules" / name
    package = json.loads((folder / "package.json").read_text("utf8"))
    packages.append((f"{name} v{package['version']}", package["license"], texts(folder)))

# Many packages share the same text.
groups = {}
for label, license_name, text in packages:
    groups.setdefault(text, []).append(f"{label} ({license_name})")
line = "\n\n" + "=" * 78 + "\n\n"
parts = ["ree-cord uses the following software. Thank you to everyone who made it.", FFMPEG]
without = groups.pop("", [])
parts.append("These packages name their license but include no text:\n" + "\n".join(without))
parts += ["\n".join(labels) + "\n\n" + text for text, labels in sorted(groups.items(), key=lambda g: g[1])]
sysroot = pathlib.Path(run("rustc", "--print", "sysroot").strip())
parts.append((sysroot / "share/doc/rust/licenses/GPL-3.0-or-later.txt").read_text("utf8"))
out = ROOT / "crates/app/THIRD-PARTY-LICENSES.txt"
out.write_text(line.join(parts), "utf8")
print(f"{len(packages)} packages, {len(without)} without a text, {out.stat().st_size // 1000} kB")
