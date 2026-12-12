"""Interactive media checks for the retail browser. No credentials or external player."""
import argparse
import base64
from pathlib import Path
import time

from web import browser


def capture(s, name):
    Path(name + ".png").write_bytes(base64.b64decode(s.call("GET", "/screenshot")))


def steam(exe, args):
    with browser(exe, [*args, "about:blank"]) as s:
        s.go("https://store.steampowered.com/app/1435790/Escape_Simulator/")
        s.wait("!!document.querySelector('#nautilus-play')")
        s.click("#nautilus-play")
        player = "document.querySelector('#nautilus-player video')"
        try:
            s.wait(f"""(() => {{
                let v = {player};
                if (!v || v.videoWidth <= 0 || v.currentTime < 0.6 || v.paused || v.error) return false;
                document.querySelector('#nautilus-player div:last-child button:first-child').click();
                return true;
            }})()""", timeout=45)
            print("PASS Steam decoded trailer", s.js(f"return [{player}.videoWidth,{player}.videoHeight,{player}.currentTime]"), flush=True)
            s.wait(f"{player}.paused")
            capture(s, "trailer")
            s.js("let seek=document.querySelector('#nautilus-player input'); window.previousClip=document.querySelector('#nautilus-player video').currentSrc; seek.value='21'; seek.dispatchEvent(new Event('change'))")
            s.wait(f"{player}.currentSrc !== window.previousClip && {player}.readyState >= 2 && !{player}.error && {player}.paused && Math.abs(document.querySelector('#nautilus-player input').value - 21) < 0.5",timeout=35)
            s.js("document.querySelector('#nautilus-player div:last-child button:first-child').click()")
            s.wait(f"!{player}.paused && !{player}.error && document.querySelector('#nautilus-player input').value > 21.5", timeout=30)
            s.js("document.querySelector('#nautilus-player div:first-child button').click()")
            s.wait("!document.querySelector('#nautilus-player')")
            print("PASS Steam pause, seek across fragments, continue and close",flush=True)
        except Exception:
            print("Player state", ascii(s.js(f"let v={player};return [v?.readyState,v?.currentTime,v?.error?.code,v?.paused,document.querySelector('#nautilus-player input')?.value,document.querySelector('#nautilus-player')?.innerText?.slice(-200)]")), flush=True)
            capture(s, "trailer-error")
            raise


def youtube(exe, args):
    with browser(exe, [*args, "about:blank"]) as s:
        s.go("https://www.youtube.com/watch?v=aqz-KE-bpKQ")
        time.sleep(4)
        state = s.js("""
            const r=document.querySelector('#movie_player')?.getPlayerResponse?.() || window.ytInitialPlayerResponse;
            return [r?.playabilityStatus?.status, !!document.querySelector('#nautilus-play'),
                    document.querySelector('#movie_player video')?.currentTime];
        """)
        print("YouTube playability, fallback, position",state,flush=True)
        if state[1]:
            s.click("#nautilus-play")
            s.wait("document.querySelector('#nautilus-player video')?.currentTime > 1", timeout=35)
            print("PASS YouTube fallback decoded a supplied stream",flush=True)
        elif state[2] and state[2] > 0:
            s.wait(f"document.querySelector('#movie_player video').currentTime > {state[2]+0.5}")
            print("PASS YouTube site player progressed",flush=True)
        else:
            print("UNVERIFIED YouTube playback, site status", state[0],flush=True)
        capture(s,"youtube")
        s.js("""
            const btn = document.createElement('button');
            btn.id='mask-probe';
            btn.setAttribute('style','background-color:black;mask-image:url("data:image/svg+xml,%3Csvg%20xmlns=%22http://www.w3.org/2000/svg%22/%3E")');
            document.body.appendChild(btn);
            document.dispatchEvent(new Event('yt-navigate-finish'));
        """)
        s.wait("getComputedStyle(document.getElementById('mask-probe')).backgroundImage.includes('svg+xml')")
        print("PASS inline SVG mask fallback on YouTube",flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("--scripts",type=Path)
    options = parser.parse_args()
    args = [f"--userscripts={options.scripts.resolve()}"] if options.scripts else []
    errors = []
    for test in (steam,youtube):
        try:
            test(options.binary.resolve(),args)
        except Exception as e:
            errors.append(f"{test.__name__}: {e}")
            print("FAIL",ascii(errors[-1]),flush=True)
    if errors:
        raise SystemExit(ascii(errors))
