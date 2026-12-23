param(
    [Parameter(Mandatory = $true)]
    [string] $Installer
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;

public static class LynnInstallWindow {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindow(string className, string windowName);
    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
}
'@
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
    $deadline = (Get-Date).AddSeconds(60)
    $preview = $null
    $previewCondition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty,
        'Preview Lynn on desktop'
    )
    do {
        Start-Sleep -Milliseconds 250
        $instance.Refresh()
        if ($instance.HasExited) { throw "The installed application exited with code $($instance.ExitCode)." }
        $window = [LynnInstallWindow]::FindWindow($null, 'Lynn')
        if ($window -eq [IntPtr]::Zero -or -not [LynnInstallWindow]::IsWindowVisible($window)) { continue }
        [uint32] $windowProcess = 0
        [void] [LynnInstallWindow]::GetWindowThreadProcessId($window, [ref] $windowProcess)
        if ($windowProcess -ne $instance.Id) { continue }
        try {
            $root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
            $preview = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $previewCondition)
        } catch [System.Windows.Automation.ElementNotAvailableException] {
            # The WebView accessibility tree can be replaced during initial setup.
            $preview = $null
        }
    } while (-not $preview -and (Get-Date) -lt $deadline)

    if (-not $preview) { throw 'The installed application did not paint the signed-out setup controls in its visible Lynn window.' }
    if ($preview.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) {
        throw 'The signed-out Preview control is not an accessible button.'
    }
    Write-Host "Native Windows install and setup controls verified: $($preview.Current.Name)"
    $preview.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    $deadline = (Get-Date).AddSeconds(30)
    $companionVisible = $false
    do {
        Start-Sleep -Milliseconds 250
        $companion = [LynnInstallWindow]::FindWindow($null, 'Lynn companion')
        if ($companion -eq [IntPtr]::Zero -or -not [LynnInstallWindow]::IsWindowVisible($companion)) { continue }
        [uint32] $companionProcess = 0
        [void] [LynnInstallWindow]::GetWindowThreadProcessId($companion, [ref] $companionProcess)
        $companionVisible = $companionProcess -eq $instance.Id
    } while (-not $companionVisible -and (Get-Date) -lt $deadline)
    if (-not $companionVisible) { throw 'The installed application did not open the signed-out companion preview.' }
    Write-Host 'Native Windows signed-out companion preview opened.'
} finally {
    if (-not $instance.HasExited) {
        [void] $instance.CloseMainWindow()
        if (-not $instance.WaitForExit(5000)) { Stop-Process -Id $instance.Id -Force }
    }
}
