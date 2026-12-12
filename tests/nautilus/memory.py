"""Measure resident memory and document retention for the same navigation trace."""
import argparse
import ctypes
import os
from pathlib import Path
import statistics
import time

from web import browser, fixture


def resident_mib(pid):
    if os.name == "nt":
        from ctypes import wintypes
        class Counters(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
                (name, ctypes.c_size_t) for name in
                ("peak_ws", "working_set", "paged_peak", "paged", "nonpaged_peak",
                 "nonpaged", "pagefile", "peak_pagefile")]
        kernel, psapi = ctypes.windll.kernel32, ctypes.windll.psapi
        kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel.OpenProcess.restype = wintypes.HANDLE
        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
        handle = kernel.OpenProcess(0x0400 | 0x0010, False, pid)
        if not handle:
            raise OSError("OpenProcess failed")
        try:
            counters = Counters()
            counters.cb = ctypes.sizeof(counters)
            if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
                raise OSError("GetProcessMemoryInfo failed")
            size = counters.working_set
        finally:
            kernel.CloseHandle(handle)
    else:
        pages = int(Path(f"/proc/{pid}/statm").read_text().split()[1])
        size = pages * os.sysconf("SC_PAGE_SIZE")
    return size / (1024 * 1024)


def measure(exe, base, mode, depth, upstream):
    args = ["--pref", f"session_history_max_length={depth}"] if upstream else ["--mode", mode]
    with browser(exe, args) as s:
        s.go(base + "/history.html?0")
        for i in range(1, 10):
            # Measure history retention independently of pointer hit testing.
            # A cold GPU can still be painting the previous frame at load end.
            s.js("document.getElementById('next').click()")
            s.wait(f"document.title === 'Page {i}' && window.retained?.byteLength === 8388608")
        samples = []
        for _ in range(3):
            time.sleep(.5)
            samples.append(resident_mib(s.pid))
        for i in range(8, -1, -1):
            s.call("POST", "/back", {})
            s.wait(f"document.title === 'Page {i}'")
        reloads = s.js("return Object.keys(sessionStorage).filter(k => Number(sessionStorage[k]) > 1).length")
        print(f"MEMORY {mode}: {statistics.median(samples):.1f} MiB RSS, {reloads}/9 documents reloaded on Back", flush=True)
        return reloads


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--upstream", action="store_true")
    args = parser.parse_args()
    with fixture() as base:
        counts = [measure(args.binary.resolve(), base, mode, depth, args.upstream)
                  for mode, depth in [("ultra", 0), ("eco", 1), ("balanced", 3), ("speed", 10)]]
    if not counts[0] >= counts[1] > counts[2] > counts[3]:
        raise AssertionError(f"Expected declining reload counts across modes, got {counts}")
