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
    public static int SampleBrightness(IntPtr hwnd, int dx, int dy) {
        Rect rect;
        if (!GetWindowRect(hwnd, out rect)) return -1;
        IntPtr dc = GetDC(IntPtr.Zero);
        if (dc == IntPtr.Zero) return -1;
        uint color = GetPixel(dc, rect.Left + dx, rect.Top + dy);
        ReleaseDC(IntPtr.Zero, dc);
        if (color == 0xffffffff) return -1;
        return (int)(((color & 255) + ((color >> 8) & 255) + ((color >> 16) & 255)) / 3);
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

function Wait-PageBrightness($Window, [bool]$Dark) {
    for ($i = 0; $i -lt 40; $i++) {
        $brightness = [RustyTestWindow]::SampleBrightness($Window, 310, 265)
        if ($brightness -ge 0 -and (($Dark -and $brightness -lt 110) -or (-not $Dark -and $brightness -gt 220))) {
            return
        }
        Start-Sleep -Milliseconds 200
    }
    throw "Unexpected page brightness $brightness (dark=$Dark)"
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
    $tabs = [RustyTestWindow]::GetDlgItem($window, 100)
    $plus = [RustyTestWindow]::GetDlgItem($window, 1006)
    Send-WindowMessage $window 0x0111 1037
    Start-Sleep -Milliseconds 300
    if ([RustyTestWindow]::IsWindowVisible($address)) { throw 'Compact address row remained visible' }
    $plusRect = New-Object 'RustyTestWindow+Rect'
    $tabRect = New-Object 'RustyTestWindow+Rect'
    $menuRect = New-Object 'RustyTestWindow+Rect'
    $menu = [RustyTestWindow]::GetDlgItem($window, 1005)
    if (-not [RustyTestWindow]::GetWindowRect($plus, [ref]$plusRect) -or
        -not [RustyTestWindow]::GetWindowRect($tabs, [ref]$tabRect) -or
        -not [RustyTestWindow]::GetWindowRect($menu, [ref]$menuRect) -or
        $plusRect.Right -gt $tabRect.Left -or $menuRect.Top -ge $tabRect.Bottom) {
        throw 'Plus or compact controls are outside the tab row'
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
    Send-WindowMessage $window 0x0111 1033
    Wait-PageBrightness $window $false
    Write-Host 'Dark mode changed the actual pixels of a page with fixed white CSS and switched back.'

    $dpi = [RustyTestWindow]::GetDpiForWindow($tabs)
    $clickX = [int](133 * $dpi / 96)
    $clickY = [int](14 * $dpi / 96)
    $point = [IntPtr](($clickY -shl 16) -bor $clickX)
    foreach ($message in @(0x0200, 0x0201, 0x0202)) {
        if (-not [RustyTestWindow]::PostMessage($tabs, $message, [IntPtr]::Zero, $point)) {
            throw "Tab hover/click message $message failed"
        }
    }
    Wait-Title $rusty 'Rusty' -Exact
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
    Write-Host 'Rusty smoke: address and compact layout, tab hover close, independent startup, dark page rendering, JavaScript, CSS, localStorage, navigation, bookmark and session verified.'
}
finally {
    if ($null -ne $rusty -and -not $rusty.HasExited) { Stop-Process -Id $rusty.Id -Force }
    if ($null -ne $fixtureProcess -and -not $fixtureProcess.HasExited) { Stop-Process -Id $fixtureProcess.Id -Force }
    Remove-Item Env:RUSTY_PROFILE_DIR -ErrorAction SilentlyContinue
}
