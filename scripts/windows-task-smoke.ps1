$ErrorActionPreference = 'Stop'
$env:LYNN_TEST_CUA_DRIVER = (Resolve-Path 'src-tauri/bundle-input/cua-driver/cua-driver.exe').Path
$fixtureDir = Join-Path $env:RUNNER_TEMP "lynn-native-fixture"
New-Item -ItemType Directory -Path $fixtureDir -Force | Out-Null
$env:LYNN_TEST_NATIVE_EFFECT = Join-Path $fixtureDir 'applied'
$ready = [System.IO.Path]::ChangeExtension($env:LYNN_TEST_NATIVE_EFFECT, 'ready')
$fixtureStdout = Join-Path $fixtureDir 'stdout.log'
$fixtureStderr = Join-Path $fixtureDir 'stderr.log'
$fixture = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile', '-STA', '-File', (Resolve-Path 'scripts/native-window-smoke.ps1').Path, '-Effect', $env:LYNN_TEST_NATIVE_EFFECT) -RedirectStandardOutput $fixtureStdout -RedirectStandardError $fixtureStderr -PassThru
try {
    $deadline = (Get-Date).AddSeconds(30)
    do {
        Start-Sleep -Milliseconds 100
        $fixture.Refresh()
        if ($fixture.HasExited) { throw 'Native Windows fixture exited before testing.' }
    } while (-not (Test-Path $ready) -and (Get-Date) -lt $deadline)
    if (-not (Test-Path $ready)) { throw 'Both native fixture windows did not become visible.' }
    cargo test --locked --manifest-path src-tauri/Cargo.toml real_driver_targets_text_keyboard_scroll_and_window_frame -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'The native Windows input fixture failed.' }
    cargo test --locked --manifest-path src-tauri/Cargo.toml real_driver_inspects_and_clicks_an_approved_window -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'The native Windows window-scope fixture failed.' }
    cargo test --locked --manifest-path src-tauri/Cargo.toml real_general_browser_reads_fills_and_clicks_approved_tab -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'The Windows browser fixture failed.' }
} catch {
    Get-Content $fixtureStdout, $fixtureStderr -ErrorAction SilentlyContinue | Write-Host
    throw
} finally {
    if (-not $fixture.HasExited) { Stop-Process -Id $fixture.Id -Force }
}
