"""Black-box checks against the Servo instance inside the supplied browser."""
import argparse
import contextlib
import functools
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import threading
import time
from urllib import error, request

ELEMENT = "element-6066-11e4-a52e-4f735466cecf"
ENTER = "\ue007"
CTRL = "\ue009"
RESET = "\ue000"


class Session:
    def __init__(self, base):
        self.base = base
        self.id = ""

    def call(self, method, path, body=None, timeout=35):
        data = json.dumps(body).encode() if body is not None else None
        req = request.Request(self.base + self.id + path, data=data, method=method,
                              headers={"Content-Type": "application/json"})
        try:
            with request.urlopen(req, timeout=timeout) as response:
                return json.load(response)["value"]
        except error.HTTPError as ex:
            raise RuntimeError(ex.read().decode(errors="replace")[:2000]) from ex

    def go(self, url):
        self.call("POST", "/url", {"url": url})

    def js(self, script, *args):
        return self.call("POST", "/execute/sync", {"script": script, "args": args})

    def wait(self, script, timeout=12):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            value = self.js("return " + script)
            if value:
                return value
            time.sleep(.15)
        raise AssertionError(f"{self.js('return location.href')} timed out waiting for {script}")

    def element(self, selector):
        return self.call("POST", "/element", {"using": "css selector", "value": selector})[ELEMENT]

    def click(self, selector):
        self.call("POST", "/element/" + self.element(selector) + "/click", {})

    def type(self, selector, text):
        self.call("POST", "/element/" + self.element(selector) + "/value", {"text": text})

    def double_click(self, selector):
        origin = {ELEMENT: self.element(selector)}
        actions = [{"type": "pointerMove", "origin": origin, "x": 0, "y": 0}]
        for _ in range(2):
            actions.extend([{"type": "pointerDown", "button": 0}, {"type": "pointerUp", "button": 0}])
        self.call("POST", "/actions", {"actions": [{"type": "pointer", "id": "mouse",
                  "parameters": {"pointerType": "mouse"}, "actions": actions}]})


@contextlib.contextmanager
def browser(exe, args, *, headless=True, profile=None):
    with (tempfile.TemporaryDirectory() if profile is None else contextlib.nullcontext(profile)) as profile:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        session = Session(f"http://127.0.0.1:{port}")
        proc = subprocess.Popen([str(exe), *(["--headless"] if headless else []), f"--webdriver={port}",
                                 f"--config-dir={profile}", *args])
        try:
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError(f"Browser exited with {proc.returncode}")
                try:
                    if session.call("GET", "/status", timeout=1)["ready"]:
                        break
                except (OSError, RuntimeError):
                    pass
                time.sleep(.1)
            else:
                raise TimeoutError("Servo WebDriver startup")
            info = session.call("POST", "/session", {"capabilities": {"alwaysMatch": {}}})
            assert info["capabilities"]["browserName"] == "servo", info
            session.id = "/session/" + info["sessionId"]
            session.call("POST", "/timeouts", {"pageLoad": 25000, "script": 15000})
            session.pid = proc.pid
            yield session
        finally:
            if session.id and proc.poll() is None:
                with contextlib.suppress(Exception):
                    session.call("DELETE", "", timeout=3)
            if proc.poll() is None:
                proc.terminate()
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=10)


@contextlib.contextmanager
def fixture():
    root = Path(__file__).parent / "fixture"
    server = ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(
        SimpleHTTPRequestHandler, directory=root))
    with server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield f"http://127.0.0.1:{server.server_port}"
        finally:
            server.shutdown()


def local_app(s, base):
    s.go(base + "/")
    s.wait("document.body.dataset.ready === 'yes'")
    assert s.js("return document.querySelector('#name').matches(':required:invalid')")
    s.type("#name", "Nautilus 42")
    s.click("form button")
    s.wait("document.querySelector('output').textContent === 'Nautilus 42 / 42'")
    s.click("#options")
    s.wait("document.querySelector('#panel').matches(':popover-open')")
    s.click("#hide")
    s.wait("!document.querySelector('#panel').matches(':popover-open')")
    s.click("#confirm")
    s.wait("document.querySelector('dialog').matches(':modal')")
    s.click("#accept")
    s.wait("!document.querySelector('dialog').open && document.querySelector('dialog').returnValue === 'accepted'")
    assert s.js("return getComputedStyle(document.querySelector('form')).display") == "grid"
    s.call("POST", "/refresh", {})
    s.wait("document.querySelector('output').textContent === 'Nautilus 42 / 42'")
    s.click("#details")
    s.wait("location.pathname === '/details.html' && document.title === 'Details'")
    s.call("POST", "/back", {})
    s.wait("document.querySelector('output')?.textContent === 'Nautilus 42 / 42'")
    print("PASS local form, popover, modal dialog, CSS Grid, fetch, WebAssembly, ES module, worker, IndexedDB, refresh and Back", flush=True)


def visibility(s, base):
    s.go(base + "/details.html")
    checks = s.js("""
        const parent = document.createElement('div');
        const child = document.createElement('div');
        parent.append(child);
        const result = {detached: !child.checkVisibility()};
        document.body.append(parent);
        result.emptyBox = child.checkVisibility();
        parent.style.display = 'none';
        result.hiddenTree = !child.checkVisibility();
        parent.style.display = 'contents';
        result.contents = !parent.checkVisibility() && child.checkVisibility();
        parent.style.display = 'block';
        parent.style.opacity = '0';
        result.opacity = child.checkVisibility() && !child.checkVisibility({opacityProperty:true})
                         && !child.checkVisibility({checkOpacity:true});
        parent.style.opacity = '1';
        parent.style.visibility = 'hidden';
        result.hidden = child.checkVisibility() && !child.checkVisibility({visibilityProperty:true})
                        && !child.checkVisibility({checkVisibilityCSS:true});
        child.style.visibility = 'visible';
        result.override = child.checkVisibility({visibilityProperty:true});
        return result;
    """)
    assert all(checks.values()), checks
    print("PASS checkVisibility on live CSS changes, inherited styles, hidden and detached elements", flush=True)


def direction(s, base):
    s.go(base + "/details.html")
    checks = s.js("""
        const root = document.createElement('section');
        const style = document.createElement('style');
        style.textContent = '#probe:dir(rtl) { opacity: 0.4 } #probe:dir(ltr) { opacity: 0.8 }';
        document.head.append(style);
        root.innerHTML = '<i id="probe"></i><span dir="auto">123 שלום</span><bdi>abc</bdi>';
        document.body.append(root);
        root.dir = 'rtl';
        const item = root.firstChild;
        const result = {
          selector: CSS.supports('selector(:dir(rtl))'),
          inherits: item.matches(':dir(RTL)') && !item.matches(':dir(ltr)'),
          closest: item.closest('section:dir(rtl)') === root,
          auto: root.querySelector('span:dir(rtl)') === item.nextSibling,
          bdi: root.lastChild.matches(':dir(ltr)'),
          style: getComputedStyle(item).opacity === '0.4',
          invalid: !CSS.supports('selector(:dir(auto))')
        };
        root.dir = 'ltr';
        result.changed = item.matches(':dir(ltr)') && getComputedStyle(item).opacity === '0.8';
        return result;
    """)
    assert all(checks.values()), checks
    print("PASS :dir() in CSS, DOM, inherited and automatic direction, live attribute changes", flush=True)


def home(exe, base):
    with tempfile.TemporaryDirectory() as profile:
        with browser(exe, [], profile=profile) as s:
            s.wait("document.querySelectorAll('#links a').length === 5")
            s.click("#customize")
            s.click("[data-value=dusk]")
            s.js("""
                const select = document.querySelector('#engine');
                select.value = 'ya';
                select.dispatchEvent(new Event('change'));
            """)
            s.type("#title", "Fixture")
            s.type("#url", base + "/details.html")
            s.click("#save")
            s.wait("document.querySelectorAll('#links a').length === 6")
            assert s.js("return localStorage.getItem('nautilus.home.v1')"), s.js("return document.body.innerText")
            s.click("#close")
        with browser(exe, [], profile=profile) as s:
            s.wait("document.documentElement.dataset.theme === 'dusk' && document.querySelector('#engine').value === 'ya'")
            s.click("#links a:nth-child(6)")
            s.wait("location.pathname === '/details.html'")
            assert s.js("return localStorage.getItem('nautilus.home.v1') === null")
            s.go("servo:newtab")
            s.click("#customize")
            s.click("#edit-list div:last-child button:first-child")
            s.js("document.querySelector('#url').value='javascript:alert(1)'")
            s.click("#save")
            s.wait("!!document.querySelector('#message').textContent")
            s.click("#edit-list div:last-child button:last-child")
            s.wait("document.querySelectorAll('#links a').length === 5")
            s.click("#close")
            s.type("#q", base + "/details.html" + ENTER)
            s.wait("location.pathname === '/details.html'")
        print("PASS home appearance, search provider and shortcut persist across restarts, links and address work", flush=True)


def github_repository(s):
    s.go("https://github.com/dartvaiderlord-code/fast/tree/feature/nautilus")
    for path in ("/tree/feature/nautilus/browser", "/blob/feature/nautilus/browser/desktop.patch"):
        selector = f'a[href$="{path}"]'
        s.wait(f"!!document.querySelector({json.dumps(selector)})")
        # GitHub renders separate desktop and narrow-screen links with identical URLs.
        s.js("""
            document.querySelector('a[data-nautilus-click]')?.removeAttribute('data-nautilus-click');
            const link = [...document.querySelectorAll(arguments[0])].find(a => a.getClientRects().length);
            link.scrollIntoView({block:'center'});
            link.setAttribute('data-nautilus-click', 'true');
        """, selector)
        s.wait("""(() => {
            const link = document.querySelector('a[data-nautilus-click]');
            if (!link) return false;
            const r = link.getBoundingClientRect();
            return link.contains(document.elementFromPoint(r.x+r.width/2, r.y+r.height/2));
        })()""")
        s.click("a[data-nautilus-click]")
        s.wait(f"location.pathname.endsWith({json.dumps(path)})")
    s.wait("document.body.innerText.includes('FormMethod::Dialog')")
    print("PASS GitHub repository folder, file navigation and source code display", flush=True)


def todomvc(s, url, persist):
    s.go(url)
    s.wait("!!document.querySelector('.new-todo')")
    s.type(".new-todo", "Exercise Nautilus" + ENTER)
    s.wait("document.querySelector('.todo-list li label')?.textContent === 'Exercise Nautilus'")
    s.double_click(".todo-list li label")
    s.wait("!!document.querySelector('.todo-list li input:not([type=checkbox])')")
    s.type(".todo-list li input:not([type=checkbox])", CTRL + "a" + RESET + "Edited in Nautilus" + ENTER)
    s.wait("document.querySelector('.todo-list li label')?.textContent === 'Edited in Nautilus'")
    s.click(".todo-list .toggle")
    s.wait("document.querySelector('.todo-list .toggle').checked")
    if persist:
        s.call("POST", "/refresh", {})
        s.wait("document.querySelector('.todo-list .toggle')?.checked && document.querySelector('.todo-list li label')?.textContent === 'Edited in Nautilus'")
    s.click("a[href='#/completed']")
    s.wait("location.hash === '#/completed' && document.querySelectorAll('.todo-list li').length === 1")
    s.click(".clear-completed")
    s.wait("document.querySelectorAll('.todo-list li').length === 0")
    print(f"PASS {url}: created, edited, completed, filtered and deleted a task; reload tested={persist}", flush=True)


def wikipedia(s):
    s.go("https://www.wikipedia.org/")
    s.wait("!!document.querySelector('#searchInput')")
    s.js("document.querySelector('#searchLanguage').value='en'")
    s.type("#searchInput", "Nautilus" + ENTER)
    s.wait("location.hostname.endsWith('wikipedia.org') && location.pathname.startsWith('/wiki/') && !!document.querySelector('#firstHeading')")
    title = s.js("return document.querySelector('#firstHeading').textContent.trim()")
    assert "nautilus" in title.lower(), title
    link = "#mw-content-text a[href$='/Nautilus_(disambiguation)']"
    # Place the article link clear of Wikipedia's sticky toolbar before clicking.
    s.js("document.querySelector(arguments[0]).scrollIntoView({block:'center'})", link)
    s.wait("(() => {const a=document.querySelector(" + json.dumps(link) +
           "); if(!a)return false; const r=a.getClientRects()[0]; if(!r)return false; "
           "return a.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));})()")
    target = s.js("return document.querySelector(arguments[0]).href.split('#')[0]", link)
    s.click(link)
    s.wait("location.href.split('#')[0] === " + json.dumps(target) + " && !!document.querySelector('#firstHeading')")
    assert 'disambiguation' in s.js("return document.querySelector('#firstHeading').textContent.toLowerCase()")
    print(f"PASS public Wikipedia: searched for Nautilus, opened {title!r}, followed an article link", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--upstream", action="store_true", help="Run site probes on the unmodified upstream runtime")
    parser.add_argument("--public-only", action="store_true")
    options = parser.parse_args()
    exe = options.binary.resolve()
    failures = []
    with fixture() as base:
        args = []
        if options.upstream:
            for pref in ("dom_indexeddb_enabled", "dom_intersection_observer_enabled",
                         "dom_fontface_enabled", "layout_css_container_queries_enabled"):
                args.extend(["--pref", f"{pref}=true"])
        with browser(exe, args) as s:
            if not options.upstream:
                s.wait("document.title === 'Наутилус' && !!document.querySelector('form[role=search]')")
                if not options.public_only:
                    direction(s, base)
            for name, run in [("fixture", lambda: local_app(s, base)),
                              ("visibility", lambda: visibility(s, base)),
                              ("React", lambda: todomvc(s, "https://todomvc.com/examples/react/dist/", False)),
                              ("TodoMVC persistence", lambda: todomvc(s, "https://demo.playwright.dev/todomvc/", True)),
                              ("GitHub", lambda: github_repository(s)),
                              ("Wikipedia", lambda: wikipedia(s))]:
                if options.public_only and name in ("fixture", "visibility"):
                    continue
                try:
                    run()
                except Exception as exc:
                    failures.append(f"{name}: {exc}")
                    print("FAIL", failures[-1], flush=True)
        if not options.upstream and not options.public_only:
            home(exe, base)
    if not options.upstream:
        for mode, depth in [("eco", 1), ("balanced", 3), ("speed", 10)]:
            with browser(exe, ["--mode", mode, "servo:config"]) as s:
                actual = s.js("return navigator.servo.getIntPreference('session_history_max_length')")
                assert actual == depth, (mode, actual)
                print(f"PASS {mode}: engine reports BFCache depth {actual}", flush=True)
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
