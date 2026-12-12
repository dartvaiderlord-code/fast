"""Compare Windows process CPU time and wheel samples in two unpacked builds.

Run on the same desktop with a fixed window size. CPU ms/s is summed over
threads, so 1000 means one fully occupied logical CPU. Timings are diagnostic,
not CI thresholds. Servo's DOM scroll events are not hardware frame counts.
"""

import ctypes as ct
import itertools
import json
import subprocess
import sys
import time
from ctypes import wintypes as wt
from pathlib import Path

from motion import pointer, user
from session import send
from web import browser, fixture

WHEEL_NOTCHES = 35

kernel = ct.WinDLL("kernel32", use_last_error=True)
kernel.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
kernel.OpenProcess.restype = wt.HANDLE
kernel.GetProcessTimes.argtypes = [wt.HANDLE] + [ct.POINTER(ct.c_uint64)] * 4
kernel.CloseHandle.argtypes = [wt.HANDLE]
user.ShowWindow.argtypes = [wt.HWND, ct.c_int]


def cpu_ms(handle):
    t = [ct.c_uint64() for _ in range(4)]
    if not kernel.GetProcessTimes(handle, *(ct.byref(v) for v in t)):
        raise ct.WinError(ct.get_last_error())
    return (t[2].value + t[3].value) / 10000


def measure(handle, action=None):
    before = cpu_ms(handle)
    start = time.perf_counter()
    if action:
        action()
    else:
        time.sleep(2.5)
    return round((cpu_ms(handle) - before) / (time.perf_counter() - start), 1)


def scroll():
    for _ in range(WHEEL_NOTCHES):
        user.mouse_event(2048, 0, 0, -120, 0)
        time.sleep(0.08)
    time.sleep(0.5)


def run(exe, mode, url):
    with browser(
        exe, ["--window-size=800x600", "--mode", mode, url], headless=False
    ) as s:
        s.wait("document.title==='Details'")
        move = pointer(s.pid)
        move(320, 300)
        s.js("""
        document.body.style.cssText = 'background:linear-gradient(45deg,#8ee,#eff);height:8000px;overflow-wrap:anywhere';
        document.body.textContent='Sample text. '.repeat(3800);
        window.samples=[];
        window.events=0;
        window.frames=0;
        addEventListener('wheel',()=>events++, {passive:true});
        addEventListener('scroll',()=>samples.push([performance.now(),scrollY]));
        """)
        hwnd = wt.HWND(
            int(
                subprocess.check_output(
                    [
                        "powershell",
                        "-NoProfile",
                        "-Command",
                        f"(Get-Process -Id {s.pid}).MainWindowHandle",
                    ]
                ).decode()
            )
        )
        handle = kernel.OpenProcess(0x1000, False, s.pid)
        if not handle:
            raise ct.WinError(ct.get_last_error())
        try:
            time.sleep(1.0)
            result = {"mode": mode, "idle": measure(handle)}
            send(s, "^l")
            time.sleep(0.5)
            result["address"] = measure(handle)
            send(s, "{ESC}")
            move(300, 335)
            user.mouse_event(2, 0, 0, 0, 0)
            user.mouse_event(4, 0, 0, 0, 0)
            time.sleep(0.6)
            result["wheel"] = measure(handle, scroll)
            n, px, samples = s.js("return [events,scrollY,samples]")
            result.update(events=n, pixels=px, scroll_events=len(samples))
            gaps = sorted(b[0] - a[0] for a, b in itertools.pairwise(samples))
            if gaps:
                result["p95_gap_ms"] = round(gaps[int(len(gaps) * 0.95)], 1)
                result["max_step_px"] = max(
                    b[1] - a[1] for a, b in itertools.pairwise(samples)
                )
            # A busy Windows desktop may coalesce two injected notches into
            # one DOM wheel event. Distance must still match all injected input.
            assert 32 <= n <= WHEEL_NOTCHES and abs(px - 76 * WHEEL_NOTCHES) < 3, (n, px)
            s.js("""
            const tile=document.createElement('div');
            document.body.appendChild(tile);
            tile.style.cssText='position:fixed;top:24px;left:12px;background:#528;width:120px;height:120px';
            requestAnimationFrame(function tick(){
                tile.style.transform='translateX('+(++frames%350)+'px)';
                requestAnimationFrame(tick);
            });
            """)
            time.sleep(1)
            first = s.js("return frames")
            result["animation"] = measure(handle)
            result["raf_hz"] = round((s.js("return frames") - first) / 2.5, 1)
            user.ShowWindow(hwnd, 6)
            time.sleep(0.75)
            result["minimized"] = measure(handle)
            user.ShowWindow(hwnd, 9)
            time.sleep(1)
            after = s.js("return frames")
            s.wait("frames > " + str(after))
            return result
        finally:
            kernel.CloseHandle(handle)


if __name__ == "__main__":
    with fixture() as base:
        for mode in ("eco", "potato"):
            for path in sys.argv[1:]:
                exe = Path(path).resolve()
                data = run(exe, mode, base + "/details.html")
                print("CPU", exe.parent.name, json.dumps(data), flush=True)
