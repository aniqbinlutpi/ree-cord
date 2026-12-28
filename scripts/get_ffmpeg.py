"""Download the FFmpeg build that goes into the installer.

usage: python scripts/get_ffmpeg.py

The build is fixed and checked, so that every installer contains the same one.
It is the LGPL variant: without x264 and x265, which are under the GPL.
"""
import hashlib
import io
import pathlib
import shutil
import urllib.request
import zipfile

NAME = "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1"
URL = f"https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/{NAME}.zip"
SHA256 = "6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7"
TARGET = pathlib.Path(__file__).parent.parent / "crates/app/ffmpeg"

print("Downloading", URL)
data = urllib.request.urlopen(URL, timeout=60).read()
if hashlib.sha256(data).hexdigest() != SHA256:
    raise SystemExit("The download does not match its checksum. Nothing was changed.")

shutil.rmtree(TARGET, ignore_errors=True)
TARGET.mkdir()
with zipfile.ZipFile(io.BytesIO(data)) as archive:
    for entry in archive.namelist():
        path = pathlib.PurePosixPath(entry)
        wanted = path.parent.name == "bin" and path.name not in ("ffplay.exe", "ffprobe.exe")
        if path.name and (wanted or path.name == "LICENSE.txt"):
            # Only the plain file name is used, so nothing lands elsewhere.
            (TARGET / path.name).write_bytes(archive.read(entry))
print("Saved in", TARGET.resolve())
