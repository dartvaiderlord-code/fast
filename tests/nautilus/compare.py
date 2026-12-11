"""Side-by-side Windows working sets and user-visible regressions on public sites."""
import argparse
import os
from pathlib import Path
from statistics import median
import subprocess
import time

from memory import resident_mib
from web import browser


def snapshot(pid, name):
    # Capture only the client area of the fresh automated browser profile.
    commands = r"""
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName System.Drawing
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public class Window {
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, int flags);
}
'@
    $handle = (Get-Process -Id $env:TEST_BROWSER_PID).MainWindowHandle
    $rect = New-Object Window+Rect
    if (-not [Window]::GetClientRect($handle, [ref]$rect)) { throw 'Cannot locate client area' }
    $bmp = New-Object Drawing.Bitmap $rect.Right, $rect.Bottom
    $g = [Drawing.Graphics]::FromImage($bmp)
    $dc = $g.GetHdc()
    try { [void][Window]::PrintWindow($handle, $dc, 3) } finally { $g.ReleaseHdc($dc) }
    $g.Dispose()
    $bmp.Save($env:TEST_DESTINATION, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    """
    path = Path("screens") / (name + ".png")
    path.parent.mkdir(exist_ok=True)
    subprocess.run(["powershell", "-NoProfile", "-Command", commands], timeout=20,
                   env={**os.environ, "TEST_BROWSER_PID": str(pid), "TEST_DESTINATION": str(path.resolve())})


def measure(s):
    time.sleep(2)
    samples = []
    for _ in range(5):
        samples.append(resident_mib(s.pid))
        time.sleep(.35)
    return median(samples)


def trace(exe, label):
    with browser(exe, ["--mode", "balanced", "--window-size=1024x740"], headless=False) as s:
        s.wait("document.title === 'Наутилус'")
        start = measure(s)
        s.go("https://ru.wikipedia.org/")
        s.wait("!!document.querySelector('.mw-logo') && !!document.querySelector('#vector-main-menu-dropdown-checkbox')")
        wiki = measure(s)
        print(f"MEMORY {label} balanced, client 1024x740: home {start:.1f} MiB RSS, ru.wikipedia {wiki:.1f} MiB RSS", flush=True)
        if label == "current":
            snapshot(s.pid, "wikipedia")
            icon = s.js("""
                const el = document.querySelector('#vector-main-menu-dropdown-label .vector-icon');
                return el && getComputedStyle(el).backgroundImage;
            """)
            assert icon and icon != "none", icon
            s.click("#vector-main-menu-dropdown-checkbox")
            s.wait("document.querySelector('#vector-main-menu-dropdown-checkbox').checked")
            s.wait("document.querySelector('#vector-main-menu-dropdown .vector-dropdown-content').getBoundingClientRect().height > 0")
            print("PASS Russian Wikipedia menu icon and menu opening", flush=True)
            s.go('servo:newtab')
            s.wait("!!document.querySelector('#add')")
            time.sleep(.7)
            snapshot(s.pid, "start")
        return start, wiki


def steam(exe):
    with browser(exe, ["--window-size=1360x800"]) as s:
        s.go("https://store.steampowered.com/app/795420/The_Darkside_Detective_A_Fumble_in_the_Dark/")
        s.wait("document.title.includes('Darkside Detective') && document.querySelectorAll('.carousel__slide').length > 1", timeout=25)
        time.sleep(4)
        assert s.js("return !/not a valid selector|Error Reference: Store_|Something went wrong while displaying/.test(document.body.innerText)")
        print("PASS Steam Darkside Detective game page rendered carousel without Store error", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("previous", type=Path)
    parser.add_argument("current", type=Path)
    args = parser.parse_args()
    old = trace(args.previous.resolve(), "0.9.0")
    current = trace(args.current.resolve(), "current")
    for name, a, b in zip(("home", "wiki"), old, current):
        print(f"MEMORY {name} change {(b/a-1)*100:+.1f}%", flush=True)
    steam(args.current.resolve())
