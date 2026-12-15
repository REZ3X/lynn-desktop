"""Exercise the packaged companion under a composited X11 test display."""

import contextlib
import subprocess
import sys
import tempfile
import time

from PIL import ImageGrab


def xdotool(*args):
    return subprocess.check_output(["xdotool", *map(str, args)], text=True).strip()


def window(title):
    result = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", f"^{title}$"],
        capture_output=True,
        text=True,
    )
    return result.stdout.splitlines()[0] if result.returncode == 0 else None


def geometry(window_id):
    fields = dict(line.split("=", 1) for line in xdotool(
        "getwindowgeometry", "--shell", window_id
    ).splitlines())
    return tuple(int(fields[key]) for key in ("X", "Y", "WIDTH", "HEIGHT"))


def wait_for(description, check, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if result := check():
            return result
        time.sleep(0.08)
    raise RuntimeError(f"Timed out waiting for {description}.")


def preview_button(window_id):
    x, y, width, height = geometry(window_id)
    wizard = ImageGrab.grab(bbox=(x, y, x + width, y + height)).convert("RGB")
    # The Preview button is present even when the desktop keyring is unavailable.
    border = (200, 179, 204)  # .setup-preview border in src/styles.css
    edges = [
        row for row in range(height)
        if all(wizard.getpixel((column, row)) == border
               for column in range(width // 4, 3 * width // 4))
    ]
    if len(edges) == 2 and edges[1] - edges[0] >= 20:
        return x + width // 2, y + (edges[0] + edges[1]) // 2
    return None


def overlay_frame(window_id):
    x, y, width, height = geometry(window_id)
    screen = ImageGrab.grab().convert("RGB")
    if (x, y, width, height) != geometry(window_id):
        return None  # The frame crossed a native move. Sample again.
    desktop = screen.getpixel((screen.width - 1, 0))
    if max(desktop) < 64:
        raise RuntimeError("The test desktop must be bright enough to detect a black overlay.")
    frame = screen.crop((x, y, x + width, y + height))
    transparent = sum(
        frame.getpixel(point) == desktop
        for point in ((5, 5), (width - 6, 5), (5, height - 6), (width - 6, height - 6))
    )
    center = frame.crop((width // 4, height // 8, 3 * width // 4, 7 * height // 8))
    avatar = sum(pixel != desktop for pixel in center.getdata()) > 300
    return transparent >= 3, avatar


def sample(window_id, phase):
    frame = wait_for(f"a stable {phase} frame", lambda: overlay_frame(window_id), timeout=3)
    if frame != (True, True):
        transparent, avatar = frame
        raise RuntimeError(
            f"Invalid {phase} frame: transparent corners={transparent}, avatar pixels={avatar}."
        )


def exercise():
    wizard = wait_for("the setup window", lambda: window("Lynn"))
    position = None
    positioned_at = time.monotonic()

    def settled_preview():
        nonlocal position, positioned_at
        current = preview_button(wizard)
        if current != position:
            # The keyring lookup can change the layout after the first paint.
            position = current
            positioned_at = time.monotonic()
        if current and time.monotonic() - positioned_at >= 0.5:
            return current
        return None

    preview_x, preview_y = wait_for("the setup Preview button to settle", settled_preview)
    xdotool("windowfocus", wizard, "mousemove", preview_x, preview_y, "click", 1)
    overlay = wait_for("Lynn’s signed-out overlay", lambda: window("Lynn companion"))
    wait_for("the first transparent avatar frame", lambda: overlay_frame(overlay) == (True, True))
    for _ in range(8):
        time.sleep(0.12)
        sample(overlay, "idle")

    x, y, width, height = geometry(overlay)
    screen_width, screen_height = ImageGrab.grab().size
    start_x, start_y = x + width // 2, y + height // 2
    end_x, end_y = screen_width // 2, screen_height // 2
    xdotool("mousemove", "--sync", start_x, start_y)
    # The native hit test has to make the overlay interactive before the click.
    time.sleep(0.15)
    xdotool("mousedown", 1)
    try:
        time.sleep(0.5)
        sample(overlay, "held")
        for step in range(1, 17):
            xdotool("mousemove", round(start_x + (end_x - start_x) * step / 16),
                    round(start_y + (end_y - start_y) * step / 16))
            time.sleep(0.05)
            sample(overlay, "drag")
        moved_x, moved_y, _, _ = geometry(overlay)
        if abs(moved_x - x) + abs(moved_y - y) < 50:
            raise RuntimeError("The native overlay did not follow the drag.")
    finally:
        xdotool("mouseup", 1)

    for _ in range(12):
        sample(overlay, "release")
        time.sleep(0.05)
    xdotool("windowunmap", overlay)
    time.sleep(0.2)
    xdotool("windowmap", overlay)
    wait_for("the overlay to remap", lambda: window("Lynn companion") == overlay)
    wait_for("the remapped avatar to paint", lambda: overlay_frame(overlay) == (True, True))
    print("The packaged avatar stayed visible and transparent through drag, release, and remap.")


def stop(process):
    if process.poll() is None:
        process.terminate()
        with contextlib.suppress(subprocess.TimeoutExpired):
            process.wait(timeout=3)
        if process.poll() is None:
            process.kill()
            process.wait()


if __name__ == "__main__":
    subprocess.run(["xsetroot", "-solid", "#52789b"], check=True)
    with tempfile.TemporaryFile(mode="w+") as log:
        compositor = subprocess.Popen(["xcompmgr", "-n"], stdout=log, stderr=log)
        app = subprocess.Popen(sys.argv[1:], stdout=log, stderr=log)
        try:
            exercise()
        except Exception:
            log.seek(0)
            print(log.read(), file=sys.stderr)
            raise
        finally:
            stop(app)
            stop(compositor)
