"""Interactive Windows checks. Only use a disposable VM and a local HTTP fixture."""

import json
import sys
import tempfile
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import quote

from compare import snapshot
from motion import mouse, pointer
from session import handles, send
from web import browser

token = "nautilus-" + uuid.uuid4().hex[:8]
payload = bytes(range(256)) * 16384
attachment = token + "-тест.bin"
local = token + "-manual.txt"
page = f"""<!doctype html><meta charset="utf-8"><title>Downloads</title>
<style>body {{background:#fff;font:24px sans-serif;min-height:4000px}}
a,input {{font:inherit;display:block;width:540px;padding:9px}}</style>
<input id="q" placeholder="Поиск или адрес сайта">
<a id="http" href="/attachment">Attachment</a>
<a id="named" href="/plain" download="{local}">Save as</a>
<a id="cancel" href="/{token}.zip">Cancel archive</a>
<a id="data" href="data:text/plain,nautilus" download="{token}-data.txt">data</a>
<a id="blob" download="{token}-blob.txt">blob</a>
<script>document.querySelector('#blob').href=URL.createObjectURL(new Blob(['nautilus'],{{type:'text/plain'}}));</script>
""".encode()


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path not in ("/", "/attachment", "/plain", f"/{token}.zip"):
            self.send_error(404)
            return
        content = page if self.path == "/" else payload
        self.send_response(200)
        self.send_header(
            "Content-Type",
            {"/": "text/html", "/plain": "text/plain", "/attachment": "text/plain"}.get(
                self.path, "application/zip"
            ),
        )
        if self.path == "/attachment":
            self.send_header(
                "Content-Disposition",
                "attachment; filename=fallback.bin; filename*=UTF-8''"
                + quote(attachment),
            )
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        try:
            self.wfile.write(content)
        except (ConnectionAbortedError, ConnectionResetError, BrokenPipeError):
            pass


def click(move, x, y):
    move(x, y)
    mouse(2)
    mouse(4)
    time.sleep(0.35)


def hit(s, move, id):
    x, y = s.js(
        "const r=document.getElementById(arguments[0]).getBoundingClientRect(); return [r.left+40,700-innerHeight+r.top+r.height/2]",
        id,
    )
    click(move, round(x), round(y))


def search(exe, base):
    with (
        tempfile.TemporaryDirectory() as directory,
        browser(
            exe,
            ["--mode", "potato", "--window-size=960x700", "servo:newtab"],
            headless=False,
            profile=directory,
        ) as s,
    ):
        s.wait('document.getElementById("q")')
        move = pointer(s.pid)
        hit(s, move, "q")
        snapshot(s.pid, "search-empty")
        send(s, "hello|world")

        def state():
            return s.js(
                'const q=document.getElementById("q");return [q.value,q.selectionStart,q.selectionEnd]'
            )

        assert state() == ["helloworld", 10, 10], state()
        snapshot(s.pid, "search-typed")
        send(s, "^a")
        assert state() == ["helloworld", 0, 10], state()
        send(s, "test")
        assert state() == ["test", 4, 4], state()
        print("PASS home search, keyboard selection and replacement", flush=True)
        s.go(base)
        s.wait('document.title==="Downloads"')
        hit(s, move, "q")
        send(s, "browser|testing")
        assert state() == ["browsertesting", 14, 14], state()
        move(20, 108)
        mouse(2)
        for x in range(25, 160, 9):
            move(x, 108, 0.035)
        mouse(4)
        snapshot(s.pid, "search-drag")
        assert state()[2] > state()[1], state()
        print("PASS external page search and mouse selection", flush=True)
        click(move, 902, 61)
        click(move, 336, 462)
        snapshot(s.pid, "analog")
        assert json.loads((Path(directory) / "browser-settings.json").read_bytes())[
            "analog"
        ]
        send(s, "{ESC}")
        move(710, 330)
        s.js('window.points=[];addEventListener("scroll",()=>points.push(scrollY))')
        mouse(2048, -120)
        time.sleep(0.6)
        points = s.js("return points")
        print("Analog", points, flush=True)
        assert len(points) >= 3 and points == sorted(points) and 73 <= points[-1] <= 78
        mouse(2048, 120)
        time.sleep(0.6)
        assert s.js("return scrollY") < 2
        print("PASS analog wheel", flush=True)


def downloads(exe, base, kind):
    folder = Path.home() / "Downloads"
    file = (
        folder
        / {
            "http": attachment,
            "named": local,
            "cancel": token + ".zip",
            "data": token + "-data.txt",
            "blob": token + "-blob.txt",
        }[kind]
    )
    expected = b"nautilus" if kind in ("blob", "data") else payload
    assert not file.exists()
    with browser(exe, ["--window-size=960x700", base], headless=False) as s:
        s.wait('document.title==="Downloads"')
        move = pointer(s.pid)
        original = handles(s)
        hit(s, move, kind)
        time.sleep(0.9)
        snapshot(s.pid, kind + "-prompt")
        assert not file.exists()
        click(move, 578 if kind == "cancel" else 657, 351)
        for _ in range(20):
            if file.exists():
                break
            time.sleep(0.2)
        snapshot(s.pid, kind + "-result")
        assert handles(s) == original and s.js("return document.title") == "Downloads"
        if kind == "cancel":
            assert not file.exists()
            print("PASS cancelled archive, no output", flush=True)
            return
        assert file.read_bytes() == expected
        assert "ZoneId=3" in Path(str(file) + ":Zone.Identifier").read_text()
        print("PASS", kind, len(expected), "bytes, Internet zone set", flush=True)
        if kind == "http":
            send(s, "{ESC}|^j")
            snapshot(s.pid, "history")
            send(s, "{ESC}")
            hit(s, move, kind)
            time.sleep(0.9)
            snapshot(s.pid, "duplicate-prompt")
            move(658, 316, 0.65)
            assert handles(s) == original, "Ctrl remained active on next link"
            click(move, 662, 316)
            second = file.with_stem(file.stem + " (1)")
            for _ in range(30):
                if second.exists():
                    break
                time.sleep(0.2)
            snapshot(s.pid, "duplicate-saved")
            assert file.read_bytes() == second.read_bytes() == expected
            second.unlink()
            print("PASS Ctrl+J and duplicate", flush=True)
        file.unlink()


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as srv:
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{srv.server_port}/"
        failures = []
        for kind in sys.argv[2:] or [
            "search",
            "http",
            "named",
            "cancel",
            "data",
            "blob",
        ]:
            try:
                if kind == "search":
                    search(exe, url)
                else:
                    downloads(exe, url, kind)
            except (AssertionError, OSError, RuntimeError, ValueError):
                import traceback

                failures.append(kind)
                traceback.print_exc()
        srv.shutdown()
        assert not failures, failures
