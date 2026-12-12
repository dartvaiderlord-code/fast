"""Windows smoke tests for native commands and profile lifetime."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from compare import snapshot
from web import browser, fixture


def send(s, keys):
    script = r"""
    $shell = New-Object -ComObject WScript.Shell
    $target = Get-Process -Id $env:TEST_PID
    if ($env:TEST_KEYS -in '^t','^w') {
        # AppActivate can return before a newly created window is ready.
        # Never repeat a shortcut to compensate for the desktop losing focus.
        Add-Type -Name Native -Namespace Test -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern System.IntPtr GetForegroundWindow();
'@
        $stable = 0
        for ($i=0; $i -lt 35 -and $stable -lt 4; $i++) {
            $target.Refresh()
            if ($target.MainWindowHandle -ne [IntPtr]::Zero -and
                [Test.Native]::GetForegroundWindow() -eq $target.MainWindowHandle) {
                $stable++
            } else {
                $stable = 0
                $null = $shell.AppActivate($target.Id)
            }
            Start-Sleep -Milliseconds 100
        }
        if ($stable -lt 4) { throw "Browser did not acquire keyboard focus" }
    } else {
        if (-not $shell.AppActivate($target.Id)) { throw "Cannot activate browser" }
        Start-Sleep -Milliseconds 300
    }
    foreach ($keys in $env:TEST_KEYS.Split('|')) {
        $shell.SendKeys($keys)
        Start-Sleep -Milliseconds 550
    }
    """
    subprocess.run(["powershell", "-NoProfile", "-Command", script], timeout=20, check=True,
                   env={**os.environ, "TEST_PID": str(s.pid), "TEST_KEYS": keys})


def handles(s):
    return set(s.call("GET", "/window/handles"))


def check(exe):
    with fixture() as base, tempfile.TemporaryDirectory() as directory:
        profile = Path(directory)
        home, start = base + "/", base + "/details.html"
        args = ["--window-size=900x700", "--mode", "eco"]
        with browser(exe, [*args, "servo:newtab#settings"], profile=directory, headless=False) as s:
            s.wait("document.getElementById('panel')?.open")
            s.js("""
                const el = id => document.getElementById(id);
                el('engine').value='google';
                el('engine').dispatchEvent(new Event('change'));
                el('fps').value='480';
                el('fps').dispatchEvent(new Event('change'));
                el('smooth').click();
                el('restore').click();
                el('pages').open=true;
                el('home').value=arguments[0];
                el('startup').value=arguments[1];
                el('save-pages').click();
            """, home, start)
            snapshot(s.pid, "settings")
            opts = json.loads((profile/"browser-settings.json").read_bytes())
            assert opts["fps"] == 480, opts
            assert (opts["engine"], opts["restore"], opts["smooth"], opts["home"], opts["startup"]) == (
                "google", True, False, home, start), opts
            print("PASS settings reached the native browser profile", flush=True)
        with browser(exe, args, profile=directory, headless=False) as s:
            s.wait(f"location.href === '{start}'")
            assert len(handles(s)) == 1
            print("PASS startup page after restart", flush=True)
            s.js("localStorage.setItem('nautilus.home.v1', JSON.stringify({engine:'ddg'}))")
            stored = json.loads((profile/"browser-settings.json").read_bytes())
            assert stored["engine"] == "google" and stored["fps"] == 480
            print("PASS 480 FPS setting survived restart", flush=True)
            first = handles(s)
            send(s, "^t")
            print("After first Ctrl+T", handles(s),flush=True)
            send(s, "^t")
            time.sleep(1)
            live = handles(s)
            snapshot(s.pid, "sleeping")
            print("Eco handles before/after", first, live, flush=True)
            assert len(live) == 2 and not (first & live), "oldest page not unloaded"
            print("PASS Eco discarded the oldest document and retained two tabs", flush=True)
            send(s, "^w")
            send(s, "^w")
            current = handles(s)
            assert len(current) == 1
            s.call("POST", "/window", {"handle": next(iter(current))})
            s.wait(f"location.href === '{start}'")
            send(s, "^w")
            last = handles(s)
            assert len(last) == 1 and last != current
            s.call("POST", "/window", {"handle": next(iter(last))})
            s.wait("location.href === 'servo:newtab'")
            print("PASS wake on selection and Ctrl+W on the last tab", flush=True)
            s.go(home)
            send(s, "%{F4}")
            time.sleep(.7)
        saved = json.loads((profile/"last-session.json").read_bytes())
        assert saved == [0, [home]], saved
        with browser(exe, args, profile=directory, headless=False) as s:
            s.wait(f"location.href === '{home}'")
            print("PASS closed window and restored session before startup URL", flush=True)
            send(s, "^l|nautilus test|{ENTER}")
            s.wait("location.hostname.includes('google.') && location.search.includes('nautilus')",timeout=20)
            print("PASS address bar used Google selected on the home page", flush=True)


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve())
