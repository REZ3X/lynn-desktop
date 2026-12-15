"""Stage the pinned Cua Driver executable and cursor helper for desktop packaging."""

import argparse
import hashlib
from pathlib import Path
import shutil
import tarfile
from tempfile import TemporaryDirectory
from urllib.request import urlretrieve
import zipfile

VERSION = "0.73.7"
TAG = f"cua-driver-rs-v{VERSION}"
REPOSITORY = "https://github.com/trycua/cua"
ASSETS = {
    "windows": ("zip", "6c631eabe1504c613d16567a2df245c441a7f37f11ca7818416e5085f9b2d8c3"),
    "linux": ("tar.gz", "dd1fe766084961b7b13117b87321d7fc501ace870eb2d50330ef94921ba1081e"),
}


def stage(platform):
    extension, expected = ASSETS[platform]
    filename = f"cua-driver-rs-{VERSION}-{platform}-x86_64-binary.{extension}"
    suffix = ".exe" if platform == "windows" else ""
    destination = Path(__file__).resolve().parents[1] / "src-tauri" / "bundle-input" / "cua-driver"
    destination.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as temporary:
        archive = Path(temporary) / filename
        urlretrieve(f"{REPOSITORY}/releases/download/{TAG}/{filename}", archive)
        digest = hashlib.sha256()
        with archive.open("rb") as file:
            for chunk in iter(lambda: file.read(1024 * 1024), b""):
                digest.update(chunk)
        if digest.hexdigest() != expected:
            raise SystemExit(f"SHA-256 mismatch for {filename}")
        with (zipfile.ZipFile(archive) if platform == "windows" else tarfile.open(archive)) as release:
            for binary in ("cua-driver", "cua-cursor-theme"):
                name = f"{binary}{suffix}"
                source = release.open(name) if platform == "windows" else release.extractfile(name)
                with source, (destination / name).open("wb") as output:
                    shutil.copyfileobj(source, output)
                (destination / name).chmod(0o755)
    urlretrieve(
        f"https://raw.githubusercontent.com/trycua/cua/{TAG}/LICENSE.md",
        destination / "LICENSE.md",
    )
    print(f"Staged Cua Driver {VERSION} for {platform} x64")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=ASSETS)
    stage(parser.parse_args().platform)
