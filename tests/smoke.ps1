param([Parameter(Mandatory = $true)][string]$Executable)
$ErrorActionPreference = 'Stop'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class RustyTestWindow {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")]
    public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")]
    private static extern IntPtr GetDC(IntPtr hwnd);
    [DllImport("user32.dll")]
    private static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
    [DllImport("gdi32.dll")]
    private static extern uint GetPixel(IntPtr dc, int x, int y);
    public static uint SampleColor(IntPtr hwnd, int dx, int dy) {
        Rect rect;
        if (!GetWindowRect(hwnd, out rect)) return 0xffffffff;
        IntPtr dc = GetDC(IntPtr.Zero);
        if (dc == IntPtr.Zero) return 0xffffffff;
        uint color = GetPixel(dc, rect.Left + dx, rect.Top + dy);
        ReleaseDC(IntPtr.Zero, dc);
        return color;
    }
    public static int SampleBrightness(IntPtr hwnd, int dx, int dy) {
        uint color = SampleColor(hwnd, dx, dy);
        if (color == 0xffffffff) return -1;
        return (int)(((color & 255) + ((color >> 8) & 255) + ((color >> 16) & 255)) / 3);
    }
    public static int CountColors(IntPtr hwnd, int x, int y, int width, int height) {
        Rect rect;
        if (!GetWindowRect(hwnd, out rect)) return 0;
        IntPtr dc = GetDC(IntPtr.Zero);
        if (dc == IntPtr.Zero) return 0;
        var colors = new System.Collections.Generic.HashSet<uint>();
        for (int dy = y; dy < y + height; dy++) {
            for (int dx = x; dx < x + width; dx++) {
                uint color = GetPixel(dc, rect.Left + dx, rect.Top + dy);
                if (color != 0xffffffff) colors.Add(color);
            }
        }
        ReleaseDC(IntPtr.Zero, dc);
        return colors.Count;
    }
    [DllImport("user32.dll")]
    public static extern IntPtr GetDlgItem(IntPtr parent, int id);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")]
    public static extern IntPtr SetText(IntPtr hwnd, uint msg, IntPtr wParam, string text);
    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam);
}
"@

function Send-WindowMessage($Window, [uint32]$Message, [int]$Argument = 0) {
    if (-not [RustyTestWindow]::PostMessage($Window, $Message, [IntPtr]$Argument, [IntPtr]::Zero)) {
        throw "PostMessage failed for message $Message"
    }
}

function Wait-PageBrightness($Window, [bool]$Dark, [int]$X = 310, [int]$Y = 265) {
    for ($i = 0; $i -lt 40; $i++) {
        $brightness = [RustyTestWindow]::SampleBrightness($Window, $X, $Y)
        if ($brightness -ge 0 -and (($Dark -and $brightness -lt 110) -or (-not $Dark -and $brightness -gt 220))) {
            return
        }
        Start-Sleep -Milliseconds 200
    }
    throw "Unexpected brightness $brightness at ($X, $Y), expected dark=$Dark"
}

function Save-Preview($Window, [string]$Name) {
    try {
        Add-Type -AssemblyName System.Windows.Forms
        Add-Type -AssemblyName System.Drawing
        $rect = New-Object 'RustyTestWindow+Rect'
        if (-not [RustyTestWindow]::GetWindowRect($Window, [ref]$rect)) { return }
        $monitor = [System.Windows.Forms.Screen]::FromHandle($Window).WorkingArea
        $area = [System.Drawing.Rectangle]::Intersect(
            $monitor, [System.Drawing.Rectangle]::FromLTRB($rect.Left, $rect.Top, $rect.Right, $rect.Bottom))
        $bitmap = [System.Drawing.Bitmap]::new($area.Width, $area.Height)
        try {
            $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.CopyFromScreen($area.X, $area.Y, 0, 0, $area.Size)
                $dir = Join-Path $env:RUNNER_TEMP 'rusty-previews'
                New-Item -Path $dir -ItemType Directory -Force | Out-Null
                $bitmap.Save((Join-Path $dir "$Name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
            } finally { $graphics.Dispose() }
        } finally { $bitmap.Dispose() }
    } catch {
        Write-Warning "Could not capture the browser window: $_"
    }
}

function Set-Address($Window, $Text) {
    $address = [RustyTestWindow]::GetDlgItem($Window, 101)
    if ($address -eq [IntPtr]::Zero) { throw 'Address input not found' }
    $null = [RustyTestWindow]::SetText($address, 0x000C, [IntPtr]::Zero, $Text)
    Send-WindowMessage $Window 0x0111 1004
}

function Wait-Title($Process, [string]$Prefix, [switch]$Exact) {
    $deadline = [DateTime]::UtcNow.AddSeconds(45)
    do {
        $Process.Refresh()
        if ($Process.HasExited) { throw "Rusty exited early with code $($Process.ExitCode)" }
        $title = $Process.MainWindowTitle
        if ($title -eq $Prefix -or (-not $Exact -and $title.StartsWith("$Prefix "))) { return }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Expected window title '$Prefix', found '$title'"
}

function Stop-Rusty($Process) {
    Send-WindowMessage $Process.MainWindowHandle 0x0010
    if (-not $Process.WaitForExit(15000)) { throw "Rusty did not close" }
    if ($Process.ExitCode -ne 0) { throw "Rusty exit code $($Process.ExitCode)" }
}

$exe = (Resolve-Path $Executable).Path
$fixture = Join-Path $PSScriptRoot 'fixture'
$env:RUSTY_PROFILE_DIR = Join-Path $env:RUNNER_TEMP ("rusty-smoke-" + [guid]::NewGuid())
$fixtureProcess = $null
$rusty = $null
try {
    $fixtureProcess = Start-Process python -ArgumentList @('-m', 'http.server', '18542', '--bind', '127.0.0.1', '--directory', ('"' + $fixture + '"')) -PassThru -WindowStyle Hidden
    for ($i = 0; $i -lt 35; $i++) {
        try { $null = Invoke-WebRequest 'http://127.0.0.1:18542/' -TimeoutSec 2; break }
        catch {
            if ($i -eq 34) { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    $rusty = Start-Process $exe -ArgumentList 'http://127.0.0.1:18542/' -PassThru
    Wait-Title $rusty 'Rusty Fixture Ready'
    $window = $rusty.MainWindowHandle
    Set-Address $window 'http://127.0.0.1:18542/next.html'
    Wait-Title $rusty 'Rusty Fixture Next'
    Send-WindowMessage $window 0x0111 1000
    Wait-Title $rusty 'Rusty Fixture Ready'
    Send-WindowMessage $window 0x0111 1001
    Wait-Title $rusty 'Rusty Fixture Next'
    Send-WindowMessage $window 0x0111 1014
    Send-WindowMessage $window 0x0111 1006
    Wait-Title $rusty 'Rusty' -Exact
    Send-WindowMessage $window 0x0111 1012
    Wait-Title $rusty 'Rusty Fixture Next'
    Stop-Rusty $rusty

    $profile = Get-Content -Raw -Encoding UTF8 (Join-Path $env:RUSTY_PROFILE_DIR 'profile.json') | ConvertFrom-Json
    $session = $profile.session | ConvertFrom-Json
    if ($session.tabs.Count -ne 2) { throw 'Two tabs were not saved' }
    if ($profile.bookmarks.Count -ne 1 -or $profile.bookmarks[0].url -notlike '*/next.html') { throw 'Bookmark was not saved' }
    $rusty = Start-Process $exe -PassThru
    Wait-Title $rusty 'Rusty Fixture Next'
    $window = $rusty.MainWindowHandle
    $address = [RustyTestWindow]::GetDlgItem($window, 101)
    $firstTab = [RustyTestWindow]::GetDlgItem($window, 300)
    $lastTab = [RustyTestWindow]::GetDlgItem($window, 301)
    $plus = [RustyTestWindow]::GetDlgItem($window, 1006)
    $homeButton = [RustyTestWindow]::GetDlgItem($window, 1003)
    Send-WindowMessage $window 0x0111 1037
    Start-Sleep -Milliseconds 300
    if ([RustyTestWindow]::IsWindowVisible($address)) { throw 'Compact address row remained visible' }
    if ([RustyTestWindow]::GetDlgItem($window, 1009) -ne [IntPtr]::Zero) { throw 'Address button still exists' }
    $plusRect = New-Object 'RustyTestWindow+Rect'
    $firstRect = New-Object 'RustyTestWindow+Rect'
    $lastRect = New-Object 'RustyTestWindow+Rect'
    $homeRect = New-Object 'RustyTestWindow+Rect'
    if (-not [RustyTestWindow]::GetWindowRect($plus, [ref]$plusRect) -or
        -not [RustyTestWindow]::GetWindowRect($firstTab, [ref]$firstRect) -or
        -not [RustyTestWindow]::GetWindowRect($lastTab, [ref]$lastRect) -or
        -not [RustyTestWindow]::GetWindowRect($homeButton, [ref]$homeRect) -or
        $plusRect.Left -lt $lastRect.Right -or $homeRect.Right -gt $firstRect.Left -or
        $plusRect.Top -ne $firstRect.Top -or $homeRect.Top -ne $firstRect.Top) {
        throw 'Expected Home followed by tabs, then Plus on the same row'
    }
    Send-WindowMessage $window 0x0111 1009
    Start-Sleep -Milliseconds 200
    if (-not [RustyTestWindow]::IsWindowVisible($address)) { throw 'Compact address did not reopen' }
    Set-Address $window 'http://127.0.0.1:18542/theme.html'
    Wait-Title $rusty 'Rusty Theme'
    if ([RustyTestWindow]::IsWindowVisible($address)) { throw 'Compact address did not close after navigation' }

    $null = [RustyTestWindow]::SetForegroundWindow($window)
    Wait-PageBrightness $window $false
    Send-WindowMessage $window 0x0111 1033
    Wait-Title $rusty 'Rusty Theme Dark'
    Wait-PageBrightness $window $true
    Wait-PageBrightness $firstTab $true 6 16
    Send-WindowMessage $window 0x0111 1033
    Wait-PageBrightness $window $false
    Wait-PageBrightness $firstTab $false 6 16
    Write-Host 'The same theme setting changed pixels of the browser tab and a page with fixed white CSS.'

    $dpi = [RustyTestWindow]::GetDpiForWindow($firstTab)
    $clickX = ($firstRect.Right - $firstRect.Left) - [int](17 * $dpi / 96)
    $clickY = [int](14 * $dpi / 96)
    $point = [IntPtr](($clickY -shl 16) -bor $clickX)
    foreach ($message in @(0x0200, 0x0201, 0x0202)) {
        if (-not [RustyTestWindow]::PostMessage($firstTab, $message, [IntPtr]::Zero, $point)) {
            throw "Tab hover/click message $message failed"
        }
    }
    Wait-Title $rusty 'Rusty' -Exact
    Save-Preview $window 'Rusty-light'
    Send-WindowMessage $window 0x0111 1033
    $expressTab = [RustyTestWindow]::GetDlgItem($window, 300)
    Wait-PageBrightness $expressTab $true 6 16
    $iconDpi = [RustyTestWindow]::GetDpiForWindow($expressTab)
    $edgeSize = [int](11 * $iconDpi / 96)
    $homeButton = [RustyTestWindow]::GetDlgItem($window, 1003)
    if ([RustyTestWindow]::CountColors($expressTab, 0, 0, $edgeSize, $edgeSize) -lt 4 -or
        [RustyTestWindow]::CountColors($homeButton, 0, 0, [int](31 * $iconDpi / 96), [int](32 * $iconDpi / 96)) -lt 4) {
        throw 'Expected blended edge pixels on the tab and navigation icon'
    }
    $brand = [RustyTestWindow]::GetDlgItem($window, 106)
    $outer = [RustyTestWindow]::SampleColor($brand, [int](3 * $iconDpi / 96), [int](4 * $iconDpi / 96))
    $blue = [RustyTestWindow]::SampleColor($brand, [int](18 * $iconDpi / 96), [int](6 * $iconDpi / 96))
    $cat = [RustyTestWindow]::SampleBrightness($brand, [int](18 * $iconDpi / 96), [int](22 * $iconDpi / 96))
    if ($outer -ne [RustyTestWindow]::SampleColor($window, 310, 420) -or
        ($blue -band 0xff) -gt 45 -or (($blue -shr 16) -band 0xff) -lt 180 -or $cat -lt 220) {
        throw 'The logo must have clear outer corners, a blue badge and a white cat'
    }
    Write-Host 'Verified blended pixels on the tab and Home icon, plus a transparent border on the vector logo.'
    Save-Preview $window 'Rusty-dark'
    Send-WindowMessage $window 0x0111 1033

    Send-WindowMessage $window 0x0111 1010
    Wait-Title $rusty 'Rusty Theme'

    Send-WindowMessage $window 0x0111 1042
    Start-Sleep -Milliseconds 200
    Set-Address $window 'http://127.0.0.1:18542/'
    Stop-Rusty $rusty
    $rusty = Start-Process $exe -PassThru
    Wait-Title $rusty 'Rusty Fixture Ready'
    Send-WindowMessage $rusty.MainWindowHandle 0x0111 1006
    Wait-Title $rusty 'Rusty' -Exact
    Stop-Rusty $rusty
    $rusty = Start-Process $exe -PassThru
    Wait-Title $rusty 'Rusty Fixture Ready'
    $window = $rusty.MainWindowHandle
    for ($i = 0; $i -lt 22; $i++) { Send-WindowMessage $window 0x0111 1006 }
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        $lastTab = [RustyTestWindow]::GetDlgItem($window, 322)
        if ($lastTab -ne [IntPtr]::Zero -and [RustyTestWindow]::IsWindowVisible($lastTab)) { break }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    $plus = [RustyTestWindow]::GetDlgItem($window, 1006)
    $firstTab = [RustyTestWindow]::GetDlgItem($window, 300)
    if (-not [RustyTestWindow]::GetWindowRect($plus, [ref]$plusRect) -or
        -not [RustyTestWindow]::GetWindowRect($lastTab, [ref]$lastRect) -or
        [RustyTestWindow]::IsWindowVisible($firstTab) -or
        -not [RustyTestWindow]::IsWindowVisible($lastTab) -or
        -not [RustyTestWindow]::IsWindowVisible($plus) -or $plusRect.Left -lt $lastRect.Right) {
        throw 'The last tab or Plus disappeared when the strip overflowed'
    }
    Send-WindowMessage $window 0x0111 1038
    Start-Sleep -Milliseconds 300
    if ([RustyTestWindow]::IsWindowVisible($lastTab)) { throw 'The tab strip did not scroll left' }
    Stop-Rusty $rusty
    Write-Host 'Rusty smoke: address and compact layout, tab hover close, independent startup, dark page rendering, JavaScript, CSS, localStorage, navigation, bookmark and session verified.'
}
finally {
    if ($null -ne $rusty -and -not $rusty.HasExited) { Stop-Process -Id $rusty.Id -Force }
    if ($null -ne $fixtureProcess -and -not $fixtureProcess.HasExited) { Stop-Process -Id $fixtureProcess.Id -Force }
    Remove-Item Env:RUSTY_PROFILE_DIR -ErrorAction SilentlyContinue
}
