#!/usr/bin/env bash
set -euo pipefail

# Execute the controlled browser and native window scenario in an actual X11 session.
export QT_ACCESSIBILITY=1 QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 NO_AT_BRIDGE=0 QT_QPA_PLATFORM=xcb
fixture_dir=$(mktemp -d)
export LYNN_TEST_NATIVE_EFFECT="$fixture_dir/applied"
export XDG_DATA_HOME="$fixture_dir/xdg-data"
mkdir -p "$XDG_DATA_HOME/applications"
cat >"$XDG_DATA_HOME/applications/lynn-test-fixture.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Lynn test fixture
Exec=/usr/bin/python3 "$PWD/scripts/native-window-smoke.py" "$LYNN_TEST_NATIVE_EFFECT"
DESKTOP

fixture=
openbox >"$fixture_dir/window-manager.log" 2>&1 &
manager=$!
cleanup() {
  local code=$?
  if (( code != 0 )); then
    cat "$fixture_dir/window-manager.log" "$fixture_dir/fixture.log" 2>/dev/null || true
    xprop -root _NET_SUPPORTING_WM_CHECK _NET_CLIENT_LIST || true
    xdotool search --onlyvisible --name '.*' getwindowname %@ || true
  fi
  if [[ -n "$fixture" ]]; then
    kill "$fixture" 2>/dev/null || true
    wait "$fixture" 2>/dev/null || true
  fi
  kill "$manager" 2>/dev/null || true
  wait "$manager" 2>/dev/null || true
  rm -rf "$fixture_dir"
}
trap cleanup EXIT

# Openbox can take a moment to claim the fresh X display. Launch the test
# application only once EWMH window management is working.
for _ in {1..80}; do
  if xprop -root _NET_SUPPORTING_WM_CHECK | grep -Eq 'window id # 0x[1-9a-f]'; then break; fi
  kill -0 "$manager" || { echo 'Openbox exited before becoming ready.' >&2; exit 1; }
  sleep 0.25
done
xprop -root _NET_SUPPORTING_WM_CHECK | grep -Eq 'window id # 0x[1-9a-f]' || {
  echo 'Openbox did not become ready on the test display.' >&2; exit 1;
}
/usr/bin/python3 -u scripts/native-window-smoke.py "$LYNN_TEST_NATIVE_EFFECT" >"$fixture_dir/fixture.log" 2>&1 &
fixture=$!
for _ in {1..80}; do
  if xdotool search --onlyvisible --name '^Lynn test fixture$' >/dev/null 2>&1; then break; fi
  kill -0 "$fixture" || { echo 'The Qt test application exited before becoming visible.' >&2; exit 1; }
  sleep 0.25
done
xdotool search --onlyvisible --name '^Lynn test fixture$' >/dev/null || {
  echo 'The Qt test application did not become visible on the test display.' >&2; exit 1;
}
cat "$fixture_dir/fixture.log"
cargo test --locked --manifest-path src-tauri/Cargo.toml real_driver_targets_text_keyboard_scroll_and_window_frame -- --ignored --nocapture
cargo test --locked --manifest-path src-tauri/Cargo.toml real_general_browser_reads_fills_and_clicks_approved_tab -- --ignored --nocapture
cargo test --locked --manifest-path src-tauri/Cargo.toml real_agent_loop_uses_browser_observations_and_approved_native_actions -- --ignored --nocapture
