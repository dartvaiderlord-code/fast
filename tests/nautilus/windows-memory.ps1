# Run on a clean Windows test machine, without WebDriver. Compare resident
# private pages, including WebView2 child processes, without counting shared DLLs twice.
param(
    [Parameter(Mandatory)][string]$Rusty,
    [Parameter(Mandatory)][string]$Previous,
    [Parameter(Mandatory)][string]$Current
)
$ErrorActionPreference = 'Stop'
$wiki = 'https://ru.wikipedia.org/'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class BenchWindow {
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int height, bool redraw);
    public static void Resize(IntPtr h) {
        Rect client, outer;
        if (!GetClientRect(h, out client) || !GetWindowRect(h, out outer)) throw new Exception("Cannot read window bounds");
        int w = outer.Right - outer.Left - client.Right + 1024;
        int height = outer.Bottom - outer.Top - client.Bottom + 740;
        if (!MoveWindow(h,0,0,w,height,true) || !GetClientRect(h, out client) || client.Right != 1024 || client.Bottom != 740)
            throw new Exception("Cannot set 1024 x 740 client area");
    }
}
'@

function Measure-Browser([string]$Exe, [string]$Label, [string]$Mode) {
    $launch = @($wiki)
    if ($Mode) {
        $profileDir = Join-Path $env:RUNNER_TEMP ([Guid]::NewGuid().ToString())
        New-Item -Type Directory -Path $profileDir | Out-Null
        $launch = @('--mode', $Mode, "--config-dir=$profileDir", $wiki)
    }
    $app = Start-Process -FilePath $Exe -ArgumentList $launch -PassThru
    try {
        for ($i = 0; $i -lt 100; $i++) {
            Start-Sleep -Milliseconds 400
            $app.Refresh()
            if ($app.HasExited) { throw "$Label exited early" }
            if ($app.MainWindowTitle -match 'Википеди') { break }
        }
        if ($app.MainWindowTitle -notmatch 'Википеди') { throw "$Label failed to load Wikipedia ($($app.MainWindowTitle))" }
        [BenchWindow]::Resize($app.MainWindowHandle)
        Start-Sleep -Seconds 7
        $samples = foreach ($i in 1..5) {
            $tree = @($app.Id)
            $processes = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId
            $parents = $tree
            while ($parents.Count) {
                $parents = @($processes | Where-Object { $_.ParentProcessId -in $parents -and $_.ProcessId -notin $tree } |
                    Select-Object -ExpandProperty ProcessId)
                $tree += $parents
            }
            $counters = @(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $_.IDProcess -in $tree })
            if ($app.Id -notin $counters.IDProcess -or (!$Mode -and $counters.Count -lt 3)) { throw "Missing process counters for $Label" }
            [Math]::Round(($counters | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB, 1)
            Start-Sleep -Seconds 1
        }
        $median = ($samples | Sort-Object)[2]
        Write-Host "MEMORY $Label | client=1024x740 | private working set MiB=$median | processes=$($counters.Count) | samples=$($samples -join ', ')"
    } finally {
        if (!$app.HasExited) {
            [void]$app.CloseMainWindow()
            if (!$app.WaitForExit(5000)) { Stop-Process -Id $app.Id -Force }
        }
    }
}

Measure-Browser $Rusty 'Rusty 0.4.0' ''
Measure-Browser $Previous 'Nautilus 0.9.0' 'balanced'
Measure-Browser $Current 'Nautilus current' 'balanced'
Measure-Browser $Current 'Nautilus current eco' 'eco'
Measure-Browser $Current 'Nautilus current speed' 'speed'
