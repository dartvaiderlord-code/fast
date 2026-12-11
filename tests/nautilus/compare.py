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


def controls(exe):
    """Use the real Windows pointer and the actual native UI, including the lab switch."""
    def click(pid, x, y):
        command = r"""
        $ErrorActionPreference = 'Stop'
        Add-Type @'
using System;
using System.Runtime.InteropServices;
public class Native {
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
    public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref Point p);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
}
'@
        $p = Get-Process -Id $env:TEST_BROWSER_PID
        $shell = New-Object -ComObject WScript.Shell
        if (-not $shell.AppActivate([int]$env:TEST_BROWSER_PID)) { throw 'Cannot focus browser' }
        # GitHub's desktop may be just 1024px wide and place the window partly off screen.
        [void][Native]::SetWindowPos($p.MainWindowHandle,[IntPtr]::Zero,0,0,0,0,1)
        Start-Sleep -Milliseconds 300
        $point = New-Object Native+Point
        $point.X = [int]$env:TEST_X
        $point.Y = [int]$env:TEST_Y
        if (-not [Native]::ClientToScreen($p.MainWindowHandle,[ref]$point)) { throw 'Cannot locate control' }
        [void][Native]::SetCursorPos($point.X,$point.Y)
        Start-Sleep -Milliseconds 250
        [Native]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [Native]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
        """
        subprocess.run(["powershell", "-NoProfile", "-Command", command], check=True, timeout=20,
                       env={**os.environ, "TEST_BROWSER_PID": str(pid), "TEST_X": str(x), "TEST_Y": str(y)})
        time.sleep(.65)

    with browser(exe, ["--window-size=800x600", "servo:config"], headless=False) as s:
        pref = "navigator.servo.getBoolPreference('dom_sanitizer_enabled')"
        assert s.js("return " + pref) is False
        time.sleep(1)
        width, ratio = s.js("return [innerWidth,devicePixelRatio]")
        print("Native window logical width and scale", width, ratio, flush=True)
        def press(x, y):
            click(s.pid, round(x * ratio), round(y * ratio))

        press(width - 24, 61)
        snapshot(s.pid, 'laboratory')
        s.wait(pref)
        press(width - 24, 61)
        s.wait("!" + pref)
        print("PASS native laboratory toggle enabled experimental APIs and switched them back off", flush=True)
        press(123, 61)
        s.wait("location.href === 'servo:newtab' && !!document.querySelector('#add')")
        print("PASS native Home opened the editable start page", flush=True)
        assert len(s.call("GET", "/window/handles")) == 1
        press(238, 20)
        assert len(s.call("GET", "/window/handles")) == 2, "new tab"
        press(419, 20)
        assert len(s.call("GET", "/window/handles")) == 1, "close tab"
        print("PASS native + and close controls", flush=True)


def steam(exe):
    with browser(exe, ["--window-size=1360x800"]) as s:
        s.go("https://store.steampowered.com/app/795420/The_Darkside_Detective_A_Fumble_in_the_Dark/")
        s.wait("document.title.includes('Darkside Detective') && document.querySelectorAll('.carousel__slide').length > 1", timeout=25)
        time.sleep(4)
        assert s.js("return !/not a valid selector|Error Reference: Store_|Something went wrong while displaying/.test(document.body.innerText)")
        s.js("""
            const next = document.querySelector('.carousel__next-button:not(:disabled)');
            const slide = next.closest('.carousel').querySelector('.carousel__slide--visible');
            slide.dataset.wasVisible = '1';
            next.dataset.next = '1';
            next.scrollIntoView({block: 'center'});
        """)
        time.sleep(1)
        s.click('[data-next="1"]')
        s.wait("document.querySelector('[data-was-visible]')?.classList.contains('carousel__slide--hidden')")
        assert s.js("return !/not a valid selector|Error Reference: Store_/.test(document.body.innerText)")
        print("PASS Steam Darkside Detective game page advanced recommendations without Store error", flush=True)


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
    controls(args.current.resolve())
