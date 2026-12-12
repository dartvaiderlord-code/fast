"""Exercise both clear stream paths with generated video, independent of YouTube access."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import re
import sys
import threading

from web import browser

BASE = Path(__file__).resolve().parent
MEDIA = (BASE.parents[1] / "browser/files/components/script/dom/site-media.js").read_text(encoding="utf8")
FILES = {"/" + t + ".mp4": (BASE / "fixture" / (t + ".mp4")).read_bytes() for t in ("video", "audio")}


class Clip(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/watch?"):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"<!doctype html><title>MP4</title><body>Local test</body>")
            return
        if self.path == "/manifest.mpd":
            self.send_response(200)
            self.send_header("Content-Type", "application/dash+xml")
            self.end_headers()
            self.wfile.write(self.server.manifest.encode())
            return
        data = FILES.get(self.path)
        if not data:
            self.send_error(404)
            return
        r = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        if r:
            lo, hi = int(r[1]), int(r[2] or len(data)-1)
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {lo}-{hi}/{len(data)}")
            data = data[lo:hi+1]
        else:
            self.send_response(200)
        self.send_header("Content-Type", "video/mp4")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def stream(exe, args):
    with ThreadingHTTPServer(("127.0.0.1", 0), Clip) as http, browser(exe, [*args, "about:blank"]) as s:
        threading.Thread(target=http.serve_forever, daemon=True).start()
        base = f"http://127.0.0.1:{http.server_port}"
        s.go(base + "/watch?v=fixture")
        indexed = []
        for name, data in FILES.items():
            start = data.index(b"sidx") - 4
            end = start + int.from_bytes(data[start:start+4], "big") - 1
            mime = "video/mp4; codecs=avc1" if name == "/video.mp4" else "audio/mp4; codecs=mp4a"
            indexed.append(dict(url=base+name, indexRange=dict(start=start, end=end),
                                initRange=dict(start=0, end=start-1), mimeType=mime, height=108, qualityLabel="108p"))
        http.manifest = '<MPD xmlns="urn:mpeg:dash:schema:mpd:2011"><Period>' + "".join(
            f'<AdaptationSet codecs="{f["mimeType"].split("=")[-1]}"><Representation height="108">'
            f'<BaseURL>{f["url"]}</BaseURL><SegmentBase indexRange="{f["indexRange"]["start"]}-{f["indexRange"]["end"]}"/>'
            f'</Representation></AdaptationSet>' for f in indexed) + '</Period></MPD>'
        s.js("""
          window.ytInitialPlayerResponse = {videoDetails:{videoId:"fixture"}, playabilityStatus:{status:"OK"},
            streamingData:{adaptiveFormats:arguments[0],formats:[arguments[0][0]],dashManifestUrl:location.origin+'/manifest.mpd'}};
        """, indexed)
        # Allow just this fixture's origin inside this isolated document.
        s.js(MEDIA.replace('"https:"', '"http:"').replace('"www.youtube.com"', '"127.0.0.1"')
             .replace('!hostAllowed(url.hostname)', 'url.origin !== location.origin'))
        s.click("#nautilus-play")
        v = "document.querySelector('#nautilus-player video')"
        for index, kind in enumerate(("direct", "DASH", "manifest")):
            if index:
                s.js("""const p = document.querySelector('#nautilus-player select');
                        window.oldSource = document.querySelector('#nautilus-player video').currentSrc;
                        p.selectedIndex=arguments[0]; p.dispatchEvent(new Event("change"));""", index)
            try:
                s.wait(f"{v}.currentSrc !== window.oldSource && {v}.currentSrc.startsWith('{'blob:' if index else 'http:'}') && "
                       f"{v}.videoWidth === 192 && {v}.currentTime >= 1 && !{v}.error")
            except Exception:
                print(ascii(s.js(f"return [{v}.currentTime,{v}.error?.code,document.querySelector('dialog').innerText]")))
                raise
            print("PASS decoded", kind, "MP4 via local player fixture", flush=True)
        http.shutdown()


if __name__ == "__main__":
    stream(Path(sys.argv[1]).resolve(), [])
