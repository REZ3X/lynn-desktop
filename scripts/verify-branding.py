#!/usr/bin/env python3
"""Verify the character icon and AppStream metadata in distribution artifacts."""
import argparse
import mmap
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ICONS = ROOT / "src-tauri" / "icons"


def windows(files):
    icon = (ICONS / "icon.ico").read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", icon)
    assert (reserved, kind) == (0, 1)
    sizes = set()
    payloads = []
    for index in range(count):
        width, height, _, _, _, _, size, offset = struct.unpack_from("<BBBBHHII", icon, 6 + index * 16)
        dimensions = (width or 256, height or 256)
        sizes.add(dimensions)
        if dimensions[0] >= 32:
            payloads.append(icon[offset:offset + size])
    assert {(n, n) for n in (16, 24, 32, 48, 64, 128, 256)} <= sizes, sizes
    for path in files:
        with path.open("rb") as binary, mmap.mmap(binary.fileno(), 0, access=mmap.ACCESS_READ) as image:
            assert any(payload and image.find(payload) >= 0 for payload in payloads), f"{path}: Lynn icon resource missing"
        print(f"Verified Lynn character icon in {path.name}")


def linux(appdir):
    from PIL import Image

    icon = appdir / ".DirIcon"
    assert icon.is_file(), "AppImage has no .DirIcon"
    actual = Image.open(icon).convert("RGBA")
    references = [Image.open(path).convert("RGBA") for path in ICONS.glob("*.png") if path.stem != "lynn-master"]
    assert any(actual.size == expected.size and actual.tobytes() == expected.tobytes()
               for expected in references), "AppImage icon is not the Lynn character artwork"
    desktop = appdir / "usr/share/applications/Lynn.desktop"
    text = desktop.read_text()
    assert "Comment=Animated AI desktop companion" in text
    assert "Categories=Utility" in text
    assert (appdir / "usr/share/metainfo/app.lynn.desktop.appdata.xml").is_file()
    print("Verified AppImage character icon, desktop metadata and AppStream file.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=("windows", "linux"))
    parser.add_argument("paths", nargs="+", type=Path)
    args = parser.parse_args()
    if args.platform == "windows":
        windows(args.paths)
    else:
        assert len(args.paths) == 1
        linux(args.paths[0])
