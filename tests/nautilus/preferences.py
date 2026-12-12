"""Exercise preferences on the built-in page, then verify behavior on a separate origin."""
import json
from pathlib import Path
import sys
import tempfile
import time

from web import browser, fixture


def check(exe):
    with fixture() as base, tempfile.TemporaryDirectory() as profile:
        path = Path(profile) / 'browser-settings.json'
        with browser(exe, [], profile=profile) as s:
            s.wait("!!document.querySelector('#add')")
            s.click('#customize')
            for language, title in [('en', 'Settings'), ('be', 'Налады'), ('ru', 'Настройки'), ('uk', 'Налаштування')]:
                s.js("""
                    const e = document.getElementById('language');
                    e.value=arguments[0]; e.dispatchEvent(new Event('change'));
                """, language)
                assert s.js("return document.querySelector('#settings').textContent") == title
                assert s.js("return document.documentElement.lang") == language
            s.js("document.getElementById('dark_sites').click()")
            saved = json.loads(path.read_bytes())
            assert saved['language'] == 'uk' and saved['dark_sites']
            print('PASS four languages and web appearance saved', flush=True)
            s.go(base + '/preference.html')
            s.wait("window.initialDark === true")
            result = s.js("""
                const sheet = new CSSStyleSheet();
                sheet.replaceSync('span { color: rgb(12, 34, 56) }');
                const host = document.body.appendChild(document.createElement('div'));
                const shadow = host.attachShadow({mode:'open'});
                shadow.innerHTML='<span>Test</span>';
                shadow.adoptedStyleSheets = [sheet];
                return [
                  getComputedStyle(shadow.querySelector('span')).color === 'rgb(12, 34, 56)',
                  new CompositionEvent('compositionend', {data:'текст'}).data === 'текст',
                  visualViewport.width > 0 && visualViewport.height > 0 && visualViewport.scale > 0,
                  getComputedStyle(document.body).backgroundColor === 'rgb(10, 20, 30)',
                  localStorage.getItem('nautilus.preferences') === null
                ]
            """)
            assert all(result), result
            print('PASS first-script dark media query, dark CSS, adopted sheets, composition events, visual viewport, profile isolation',flush=True)
        with browser(exe, [], profile=profile) as s:
            s.wait("document.documentElement.lang === 'uk' && document.querySelector('#dark_sites').checked")
            s.go(base + '/preference.html')
            s.wait("window.initialDark === true")
            print('PASS language and dark sites survived process restart',flush=True)


def ultra(exe):
    from session import send, handles
    with fixture() as base:
        for protect in (False, True):
            with browser(exe, ['--mode','potato',base+'/details.html'], headless=False) as s:
                s.wait("document.title === 'Details'")
                if protect:
                    s.js("document.body.appendChild(document.createElement('input')).value='unsaved'")
                old = handles(s)
                send(s, '^t')
                time.sleep(1)
                live = handles(s)
                print('Potato live contexts',len(live),'edited input',protect,flush=True)
                assert bool(old & live) == protect and len(live) == 1 + int(protect)
                send(s, '^w')
                live = handles(s)
                assert len(live) == 1
                s.call("POST", "/window", {"handle": next(iter(live))})
                s.wait("document.title === 'Details'")
                if protect:
                    assert s.js("return document.querySelector('input').value") == 'unsaved'
            print('PASS Potato preserved edited form' if protect else 'PASS Potato slept and restored a background tab', flush=True)


if __name__ == '__main__':
    exe = Path(sys.argv[1]).resolve()
    check(exe)
    if sys.platform == 'win32':
        ultra(exe)
