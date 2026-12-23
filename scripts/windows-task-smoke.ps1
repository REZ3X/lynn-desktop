$ErrorActionPreference = 'Stop'
$env:LYNN_TEST_CUA_DRIVER = (Resolve-Path 'src-tauri/bundle-input/cua-driver/cua-driver.exe').Path
$fixtureDir = Join-Path $env:RUNNER_TEMP "lynn-native-fixture"
New-Item -ItemType Directory -Path $fixtureDir -Force | Out-Null
$env:LYNN_TEST_NATIVE_EFFECT = Join-Path $fixtureDir 'applied'
$fixture = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile', '-STA', '-File', (Resolve-Path 'scripts/native-window-smoke.ps1').Path, '-Effect', $env:LYNN_TEST_NATIVE_EFFECT) -PassThru
try {
    Start-Sleep -Seconds 3
    if ($fixture.HasExited) { throw 'Native Windows fixture exited before testing.' }
    cargo test --locked --manifest-path src-tauri/Cargo.toml real_driver_targets_text_keyboard_scroll_and_window_frame -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'The native Windows input fixture failed.' }
    cargo test --locked --manifest-path src-tauri/Cargo.toml real_driver_inspects_and_clicks_an_approved_window -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'The native Windows window-scope fixture failed.' }
    cargo test --locked --manifest-path src-tauri/Cargo.toml real_general_browser_reads_fills_and_clicks_approved_tab -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'The Windows browser fixture failed.' }
} finally {
    if (-not $fixture.HasExited) { Stop-Process -Id $fixture.Id -Force }
}
