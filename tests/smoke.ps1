param([Parameter(Mandatory = $true)][string]$Executable)
$ErrorActionPreference = 'Stop'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class RustyTestWindow {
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
    $address = [RustyTestWindow]::GetDlgItem($window, 101)
    if ($address -eq [IntPtr]::Zero) { throw 'Address input not found' }
    $null = [RustyTestWindow]::SetText($address, 0x000C, [IntPtr]::Zero, 'http://127.0.0.1:18542/next.html')
    Send-WindowMessage $window 0x0111 1004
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
    Stop-Rusty $rusty
    Write-Host 'Rusty smoke: WebView2, JavaScript, CSS, localStorage, address bar, Back/Forward, live tabs, bookmark and session restore verified.'
}
finally {
    if ($null -ne $rusty -and -not $rusty.HasExited) { Stop-Process -Id $rusty.Id -Force }
    if ($null -ne $fixtureProcess -and -not $fixtureProcess.HasExited) { Stop-Process -Id $fixtureProcess.Id -Force }
    Remove-Item Env:RUSTY_PROFILE_DIR -ErrorAction SilentlyContinue
}
