#!/usr/bin/env bash
set -euo pipefail

# Execute the controlled browser and native window scenario in an actual X11 session.
export QT_ACCESSIBILITY=1 QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 NO_AT_BRIDGE=0
fixture_dir=$(mktemp -d)
export LYNN_TEST_NATIVE_EFFECT="$fixture_dir/applied"
python3 scripts/native-window-smoke.py "$LYNN_TEST_NATIVE_EFFECT" &
fixture=$!
trap 'kill "$fixture" 2>/dev/null || true; wait "$fixture" 2>/dev/null || true; rm -rf "$fixture_dir"' EXIT
for _ in {1..40}; do
  if xdotool search --onlyvisible --name '^Lynn test fixture$' >/dev/null 2>&1; then
    break
  fi
  sleep 0.25
done
xdotool search --onlyvisible --name '^Lynn test fixture$' >/dev/null
cargo test --locked --manifest-path src-tauri/Cargo.toml real_agent_loop_uses_browser_observations_and_approved_native_actions -- --ignored --nocapture
