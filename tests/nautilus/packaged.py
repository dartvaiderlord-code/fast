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
        # Send ordinary Windows keyboard input to the foreground native window.
        commands = """
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName UIAutomationClient
        $shell = New-Object -ComObject WScript.Shell
        $p = Get-Process -Id $env:TEST_BROWSER_PID
        Write-Host "Window title $($p.MainWindowTitle), process $($p.Id), handle $($p.MainWindowHandle)"
        if (-not $shell.AppActivate([int]$env:TEST_BROWSER_PID)) { throw 'Cannot focus browser window' }
        Start-Sleep -Milliseconds 500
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
                       env={**os.environ, "TEST_BROWSER_PID": str(s.pid), "TEST_BROWSER_URL": url},
                       timeout=20)
        try:
            s.wait(f"location.href === '{url}' && document.title === 'Details'")
        except AssertionError:
            page_input = s.js("return [document.title,document.activeElement?.id,document.querySelector('#q')?.value]")
            print("Page input after keyboard navigation", ascii(page_input), flush=True)
            raise
        print("PASS Ctrl+L, pasting the URL and Enter navigated in the native window", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("scenario", choices=["map", "desktop"])
    args = parser.parse_args()
    (map_zoom if args.scenario == "map" else address_bar)(args.binary.resolve())
