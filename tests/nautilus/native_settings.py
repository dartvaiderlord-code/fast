"""Windows smoke test using synthetic data in a disposable profile on a loopback page."""
from pathlib import Path
import json
import sys
import tempfile
import time

from compare import snapshot
from motion import pointer, mouse
from session import handles, send
from web import browser, fixture


def check(exe):
    with fixture() as base, tempfile.TemporaryDirectory() as profile:
        args = ['--window-size=960x700', base + '/details.html']
        sealed = Path(profile) / 'passwords.dpapi'
        config = Path(profile) / 'browser-settings.json'
        with browser(exe, args, headless=False, profile=profile) as s:
            s.wait("document.title === 'Details'")
            s.js("""
                window.keys = 0;
                window.addEventListener('keydown', () => keys++);
                window.presses = 0;
                window.addEventListener('mousedown', () => presses++);
            """)
            move = pointer(s.pid)
            before = handles(s)

            def click(x, y):
                move(x, y)
                mouse(2)
                mouse(4)
                time.sleep(.22)

            click(902, 61)
            assert handles(s) == before
            snapshot(s.pid, 'native-settings')
            click(349, 384)
            snapshot(s.pid, 'native-dark-sites')
            assert config.exists() and json.loads(config.read_bytes())['dark_sites']
            s.wait("matchMedia('(prefers-color-scheme: dark)').matches")
            send(s, '{ESC}')
            assert handles(s) == before and s.js("return document.title") == 'Details'
            print('PASS native settings changed an existing site in place without opening a tab', flush=True)
            click(902, 61)
            click(370, 214)
            snapshot(s.pid, 'vault-empty')
            click(361, 325)
            # These are public synthetic fixtures. The test page must receive none of them.
            send(s, 'example.org|{TAB}|demo13|{TAB}|sampleword13')
            click(313, 460)
            snapshot(s.pid, 'vault-saved')
            assert sealed.exists(), 'No protected file created'
            data = sealed.read_bytes()
            assert len(data) > 48 and all(x not in data for x in (b'sampleword13', b'demo13', b'example.org'))
            assert s.js('return keys === 0 && presses === 0')
            assert handles(s) == before
            print('PASS Windows protected the test record; page received no keys or clicks',flush=True)
        with browser(exe, args, headless=False, profile=profile) as s:
            s.wait("document.title === 'Details'")
            move = pointer(s.pid)
            click(902, 61)
            click(370, 214)
            snapshot(s.pid, 'vault-reopened')
            assert sealed.read_bytes() == data
            print('PASS opened the test profile again', flush=True)


if __name__ == '__main__':
    check(Path(sys.argv[1]).resolve())
