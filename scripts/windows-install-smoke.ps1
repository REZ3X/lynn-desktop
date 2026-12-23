param(
    [Parameter(Mandatory = $true)]
    [string] $Installer
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class LynnInstallWindow {
    private delegate bool EnumWindowsCallback(IntPtr window, IntPtr data);
    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsCallback callback, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr window, StringBuilder text, int length);
    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [StructLayout(LayoutKind.Sequential)]
    private struct Point { public int X; public int Y; }
    [DllImport("user32.dll")]
    private static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")]
    private static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("user32.dll")]
    private static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")]
    private static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extraInfo);

    public static bool Click(IntPtr window, int x, int y) {
        var point = new Point { X = x, Y = y };
        // Refuse to send input to anything covering the installed application's window.
        if (GetAncestor(WindowFromPoint(point), 2) != window || !SetCursorPos(x, y)) return false;
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
        return true;
    }

    private static string Title(IntPtr window) {
        var title = new StringBuilder(512);
        GetWindowText(window, title, title.Capacity);
        return title.ToString();
    }

    public static IntPtr FindVisible(uint processId, string title) {
        IntPtr result = IntPtr.Zero;
        EnumWindows((window, data) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != processId || !IsWindowVisible(window) || Title(window) != title) return true;
            result = window;
            return false;
        }, IntPtr.Zero);
        return result;
    }

    public static string[] Describe(uint processId) {
        var windows = new List<string>();
        EnumWindows((window, data) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner == processId) windows.Add(String.Format("visible={0} title={1}", IsWindowVisible(window), Title(window)));
            return true;
        }, IntPtr.Zero);
        return windows.ToArray();
    }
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
        $window = [LynnInstallWindow]::FindVisible($instance.Id, 'Lynn')
        if ($window -eq [IntPtr]::Zero) { continue }
        try {
            $root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
            $preview = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $previewCondition)
        } catch [System.Windows.Automation.ElementNotAvailableException] {
            # The WebView accessibility tree can be replaced during initial setup.
            $preview = $null
        }
    } while (-not $preview -and (Get-Date) -lt $deadline)

    if (-not $preview) {
        Write-Host 'Windows owned by the installed application:'
        [LynnInstallWindow]::Describe($instance.Id) | Write-Host
        if ($window -ne [IntPtr]::Zero) {
            try {
                $root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
                Write-Host 'Accessible elements in the setup window:'
                $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
                    Select-Object -First 40 | ForEach-Object { Write-Host "$($_.Current.ControlType.ProgrammaticName) $($_.Current.Name)" }
            } catch { Write-Host "Could not inspect the setup accessibility tree: $($_.Exception.Message)" }
        }
        throw 'The installed application did not paint the signed-out setup controls in its visible Lynn window.'
    }
    if ($preview.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) {
        throw 'The signed-out Preview control is not an accessible button.'
    }
    Write-Host "Native Windows install and setup controls verified: $($preview.Current.Name)"
    # Exercise a single actual click once the WebView2 button is enabled and hit-testable.
    [void] [LynnInstallWindow]::SetForegroundWindow($window)
    $preview.SetFocus()
    $scrollPattern = $null
    if ($preview.Current.IsOffscreen -and $preview.TryGetCurrentPattern([System.Windows.Automation.ScrollItemPattern]::Pattern, [ref] $scrollPattern)) {
        $scrollPattern.ScrollIntoView()
    }
    $deadline = (Get-Date).AddSeconds(15)
    $clickable = $false
    do {
        Start-Sleep -Milliseconds 200
        $point = [System.Windows.Point]::new(0.0, 0.0)
        $clickable = $preview.Current.IsEnabled -and -not $preview.Current.IsOffscreen -and $preview.TryGetClickablePoint([ref] $point)
    } while (-not $clickable -and (Get-Date) -lt $deadline)
    if (-not $clickable -or -not [LynnInstallWindow]::Click($window, [int]$point.X, [int]$point.Y)) {
        throw 'The signed-out Preview button is not enabled and clickable in the visible setup window.'
    }
    $deadline = (Get-Date).AddSeconds(30)
    $companionVisible = $false
    do {
        Start-Sleep -Milliseconds 250
        $companion = [LynnInstallWindow]::FindVisible($instance.Id, 'Lynn companion')
        $companionVisible = $companion -ne [IntPtr]::Zero
    } while (-not $companionVisible -and (Get-Date) -lt $deadline)
    if (-not $companionVisible) {
        [LynnInstallWindow]::Describe($instance.Id) | Write-Host
        throw 'The installed application did not open the signed-out companion preview.'
    }
    Write-Host 'Native Windows signed-out companion preview opened.'
} finally {
    if (-not $instance.HasExited) {
        [void] $instance.CloseMainWindow()
        if (-not $instance.WaitForExit(5000)) { Stop-Process -Id $instance.Id -Force }
    }
}
