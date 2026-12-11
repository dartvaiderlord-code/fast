"""Functional checks on a freshly unpacked browser, outside the build environment."""
import argparse
import os
from pathlib import Path
import subprocess

from web import browser, fixture


def map_zoom(exe):
    with browser(exe, []) as s:
        s.go("https://www.openstreetmap.org/#map=10/60.17/24.94")
        s.wait("location.hash.startsWith('#map=10/') && document.querySelectorAll('.leaflet-tile-loaded').length > 0")
        s.click("[aria-label='Zoom In']")
        s.wait("location.hash.startsWith('#map=11/') && document.querySelectorAll('.leaflet-tile-loaded').length > 0")
        print("PASS OpenStreetMap rendered map tiles and changed zoom after a click", flush=True)


def address_bar(exe):
    with fixture() as base, browser(exe, [], headless=False) as s:
        s.wait("document.title === 'Наутилус'")
        s.go(base + "/")
        s.wait("document.body.dataset.ready === 'yes'")
        # A real click must give the page (and not the native toolbar) keyboard focus.
        x, y = s.js("""
            const field = document.querySelector('#name');
            field.oninput = () => sessionStorage.setItem('typed', field.value);
            const rect = field.getBoundingClientRect();
            return [Math.round((rect.x + rect.width / 2) * devicePixelRatio),
                    Math.round((innerHeight - rect.y - rect.height / 2) * devicePixelRatio)];
        """)
        # Send ordinary Windows keyboard input to the foreground native window.
        commands = """
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName UIAutomationClient
        Add-Type @'
using System;
using System.Runtime.InteropServices;
public class Mouse {
  public struct Rect { public int Left, Top, Right, Bottom; }
  public struct Point { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref Point p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
}
'@
        $shell = New-Object -ComObject WScript.Shell
        $p = Get-Process -Id $env:TEST_BROWSER_PID
        Write-Host "Window title $($p.MainWindowTitle), process $($p.Id), handle $($p.MainWindowHandle)"
        if (-not $shell.AppActivate([int]$env:TEST_BROWSER_PID)) { throw 'Cannot focus browser window' }
        Start-Sleep -Milliseconds 500
        $rect = New-Object Mouse+Rect
        $point = New-Object Mouse+Point
        if (-not [Mouse]::GetClientRect($p.MainWindowHandle,[ref]$rect)) { throw 'Cannot get client area' }
        $point.X = [int]$env:TEST_FIELD_X
        $point.Y = $rect.Bottom - [int]$env:TEST_FIELD_Y_FROM_BOTTOM
        if (-not [Mouse]::ClientToScreen($p.MainWindowHandle,[ref]$point)) { throw 'Cannot locate field' }
        [void][Mouse]::SetCursorPos($point.X,$point.Y)
        [Mouse]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
        [Mouse]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
        Start-Sleep -Milliseconds 200
        $shell.SendKeys('probe')
        Start-Sleep -Milliseconds 300
        $shell.SendKeys('^l')
        Start-Sleep -Milliseconds 400
        $focus = [Windows.Automation.AutomationElement]::FocusedElement
        Write-Host "Focused control $($focus.Current.ControlType.ProgrammaticName) of process $($focus.Current.ProcessId)"
        Set-Clipboard -Value $env:TEST_BROWSER_URL
        $shell.SendKeys('^v')
        Start-Sleep -Milliseconds 500
        $shell.SendKeys('{ENTER}')
        """
        url = base + "/details.html"
        subprocess.run(["powershell", "-NoProfile", "-Command", commands], check=True,
                       env={**os.environ, "TEST_BROWSER_PID": str(s.pid), "TEST_BROWSER_URL": url,
                            "TEST_FIELD_X": str(x), "TEST_FIELD_Y_FROM_BOTTOM": str(y)},
                       timeout=20)
        try:
            s.wait(f"location.href === '{url}' && document.title === 'Details'")
        except AssertionError:
            page_input = s.js("return [document.title,document.activeElement?.id,sessionStorage.getItem('typed')]")
            print("Page input after keyboard navigation", ascii(page_input), flush=True)
            raise
        assert s.js("return sessionStorage.getItem('typed')") == "probe", "Page field did not receive keyboard input"
        print("PASS typed into a web form, pressed Ctrl+L, pasted a URL and navigated in the native window", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("scenario", choices=["map", "desktop"])
    args = parser.parse_args()
    (map_zoom if args.scenario == "map" else address_bar)(args.binary.resolve())
