param(
    [Parameter(Mandatory = $true)]
    [string] $Installer
)
$ErrorActionPreference = 'Stop'
$installDir = Join-Path $env:RUNNER_TEMP 'lynn-native-install'
if (Test-Path $installDir) { throw "Unexpected existing test installation at $installDir" }

$installerPath = (Resolve-Path $Installer).Path
$process = Start-Process -FilePath $installerPath -ArgumentList "/S /D=$installDir" -Wait -PassThru
if ($process.ExitCode -ne 0) { throw "Lynn setup returned exit code $($process.ExitCode)." }

$app = Get-ChildItem $installDir -Filter 'lynn-desktop.exe' -File -Recurse | Select-Object -First 1
$uninstaller = Get-ChildItem $installDir -Filter 'uninstall.exe' -File -Recurse | Select-Object -First 1
if (-not $app -or -not $uninstaller) { throw 'The installed executable or uninstaller is missing.' }
python scripts/verify-branding.py windows $app.FullName $uninstaller.FullName
if ($LASTEXITCODE -ne 0) { throw 'Installed application or uninstaller icon validation failed.' }

$instance = Start-Process -FilePath $app.FullName -PassThru
try {
    $deadline = (Get-Date).AddSeconds(40)
    do {
        Start-Sleep -Milliseconds 250
        $instance.Refresh()
        if ($instance.HasExited) { throw "The installed application exited with code $($instance.ExitCode)." }
    } while ($instance.MainWindowHandle -eq 0 -and (Get-Date) -lt $deadline)

    if ($instance.MainWindowHandle -eq 0) { throw 'The installed application did not create a visible setup window.' }
    if ($instance.MainWindowTitle -notmatch 'Lynn') { throw "Unexpected window title: $($instance.MainWindowTitle)" }
    Write-Host "Native Windows install and setup window verified: $($instance.MainWindowTitle)"
} finally {
    if (-not $instance.HasExited) {
        [void] $instance.CloseMainWindow()
        if (-not $instance.WaitForExit(5000)) { Stop-Process -Id $instance.Id -Force }
    }
}
