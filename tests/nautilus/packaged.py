"""Functional checks on a freshly unpacked browser, outside the build environment."""
import argparse
import os
from pathlib import Path
import subprocess

from web import browser, fixture, local_app


def media_and_forms(exe):
    with fixture() as base:
        for mode in ("ultra", "eco", "balanced", "speed"):
            with browser(exe, ["--mode", mode]) as s:
                local_app(s, base)
                s.go(base + "/details.html")
                s.js("""
                    const video = document.createElement("video");
                    video.id = "clip";
                    video.muted = true;
                    video.width = 320;
                    video.src = "https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.webm";
                    const play = document.createElement("button");
                    play.textContent = "Play";
                    play.onclick = () => video.play();
                    document.body.prepend(play, video);
                """)
                s.click("button")
                s.wait("clip.videoWidth > 0 && clip.readyState >= 2 && clip.currentTime >= 0.5", timeout=25)
                s.js("clip.pause(); clip.currentTime = 2.5")
                s.wait("clip.paused && !clip.seeking && Math.abs(clip.currentTime - 2.5) < 0.15")
                print(f"PASS {mode} played, paused and sought within a WebM video", flush=True)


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
            window.testKeys = [];
            field.onkeydown = e => window.testKeys.push([e.key, e.code, e.ctrlKey]);
            const rect = field.getBoundingClientRect();
            return [Math.round((rect.x + rect.width / 2) * devicePixelRatio),
                    Math.round((innerHeight - rect.y - rect.height / 2) * devicePixelRatio)];
        """)
        # Send ordinary Windows keyboard input to the foreground native window.
        commands = """
        $ErrorActionPreference = 'Stop'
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
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  public static void CtrlL() {
    keybd_event(0x11, 0x1d, 0, UIntPtr.Zero);
    System.Threading.Thread.Sleep(120);
    keybd_event(0x4c, 0x26, 0, UIntPtr.Zero);
    keybd_event(0x4c, 0x26, 2, UIntPtr.Zero);
    keybd_event(0x11, 0x1d, 2, UIntPtr.Zero);
  }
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
        [Mouse]::CtrlL()
        Start-Sleep -Milliseconds 400
        Set-Clipboard -Value $env:TEST_BROWSER_URL
        $shell.SendKeys('^v')
        Start-Sleep -Milliseconds 500
        $shell.SendKeys('{ENTER}')
        """
        url = base + "/details.html"
        subprocess.run(["powershell", "-NoProfile", "-Command", commands], check=True,
                       env={**os.environ, "TEST_BROWSER_PID": str(s.pid), "TEST_BROWSER_URL": url,
                            "TEST_FIELD_X": str(x), "TEST_FIELD_Y_FROM_BOTTOM": str(y)},
                       timeout=60)
        try:
            s.wait(f"location.href === '{url}' && document.title === 'Details'")
        except AssertionError:
            page_input = s.js("return [document.title,document.activeElement?.id,sessionStorage.getItem('typed'),window.testKeys]")
            print("Page input after keyboard navigation", ascii(page_input), flush=True)
            raise
        assert s.js("return sessionStorage.getItem('typed')") == "probe", "Page field did not receive keyboard input"
        print("PASS typed into a web form, pressed Ctrl+L, pasted a URL and navigated in the native window", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    scenarios = {"map": map_zoom, "desktop": address_bar, "media": media_and_forms}
    parser.add_argument("scenario", choices=scenarios)
    args = parser.parse_args()
    scenarios[args.scenario](args.binary.resolve())
