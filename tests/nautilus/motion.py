"""Windows native scroll regression tests, using real mouse events on a local page."""
import ctypes as ct
from ctypes import wintypes as wt
from pathlib import Path
import subprocess
import time
import sys
from web import browser, fixture
from compare import snapshot

user = ct.WinDLL('user32',use_last_error=True)
user.SetProcessDPIAware()

def pointer(pid):
    hwnd = wt.HWND(int(subprocess.check_output(['powershell','-NoProfile','-Command',f'(Get-Process -Id {pid}).MainWindowHandle']).decode()))
    user.SetForegroundWindow(hwnd)
    user.SetWindowPos(hwnd, 0,0,0,0,0,1)
    origin = wt.POINT(0,0)
    user.ClientToScreen(hwnd,ct.byref(origin))
    def move(x,y,wait=.2):
        user.SetCursorPos(origin.x+x,origin.y+y)
        time.sleep(wait)
    return move

def mouse(btn,delta=0):
    user.mouse_event(btn,0,0,delta,0)
    time.sleep(.16)

def main(exe):
    with fixture() as base, browser(exe,['--window-size=800x600', base+'/details.html'],headless=False) as s:
        s.wait('document.title === "Details"')
        move = pointer(s.pid)
        print('area',s.js('return [innerWidth,innerHeight,devicePixelRatio]'))
        s.js("""
          document.body.style.cssText = 'background:linear-gradient(45deg,#8ee,#eff);width:3500px;height:6000px';
          document.body.innerText = 'Select this line of test text. '.repeat(2500);
          document.body.style.overflowWrap = 'anywhere';
          window.offsets = [];
          window.buttonEvents = 0;
          document.addEventListener('mousedown', () => buttonEvents++);
          document.addEventListener('mouseup', () => buttonEvents++);
          window.times = [];
          document.addEventListener('wheel', () => {window.tick = performance.now()}, {passive:true});
          document.addEventListener('scroll', () => times.push(Math.round(performance.now()-tick)));
          window.addEventListener('scroll',()=>offsets.push([scrollX,scrollY]));
        """)
        move(400,250)
        mouse(2048,-120)
        time.sleep(.7)
        y,offsets=s.js('return [scrollY,offsets]')
        print('Wheel',y, offsets, 'sample times in ms', s.js('return times'), flush=True)
        assert 73 <= y <= 78 and len(offsets) >= 3
        s.js('window.offsets=[]')
        for _ in range(4):
            user.mouse_event(2048,0,0,-120,0)
            time.sleep(.045)
        time.sleep(.6)
        y,offsets=s.js('return [scrollY,offsets]')
        print('Continuous',y,len(offsets),offsets[:22],flush=True)
        assert 370<=y<=385
        for delta in (-120,120):
            user.mouse_event(2048,0,0,delta,0)
            time.sleep(.045)
        time.sleep(.6)
        end = s.js('return scrollY')
        print('Direction', end, flush=True)
        assert 300 <= end <= 382
        s.js('window.scrollTo(0,0);')
        time.sleep(.4)
        s.js('window.addEventListener("wheel",e=>e.preventDefault(),{passive:false,once:true})')
        mouse(2048,-120)
        time.sleep(.7)
        print('Cancelled wheel',s.js('return scrollY'),flush=True)
        assert s.js('return scrollY') == 0
        # A wheel event against the upper boundary must not stall the next step.
        mouse(2048,120)
        time.sleep(.35)
        mouse(2048,-120)
        time.sleep(.5)
        assert s.js('return Math.abs(scrollY - 76) < 2')
        s.js('window.scrollTo(0,0)')
        time.sleep(.4)
        move(795,99)
        snapshot(s.pid,'hover')
        mouse(2)
        for i in range(1,13): move(795-i*7,99+i*12,.05)
        mouse(4)
        time.sleep(.5)
        print('Vertical drag',s.js('return [scrollX,scrollY]'),flush=True)
        move(60,595)
        mouse(2)
        for i in range(1,13): move(60+i*12,595-i*7,.05)
        mouse(4)
        time.sleep(.5)
        print('Horizontal drag',s.js('return [scrollX,scrollY]'),flush=True)
        assert s.js('return scrollX > 100 && scrollY > 100')
        move(400,260)
        snapshot(s.pid,'drag')
        audit = s.js("return [buttonEvents, getSelection().toString().length]")
        print("DOM buttons, selection length", audit, flush=True)
        assert audit == [0,0], audit
        mouse(2)
        mouse(4)
        assert s.js('return buttonEvents === 2')
        print("PASS wheel steps, reversal, preventDefault, boundary, both drag axes without DOM input or selection",flush=True)


def check_high_limit(exe):
    # A slow GPU must not turn a single 152 ms notch into 70 display frames.
    with fixture() as base, browser(
        exe, ["--window-size=800x600", "servo:newtab#settings"], headless=False
    ) as s:
        s.wait("document.querySelector('#panel')?.open")
        s.js("""
            const fps = document.querySelector('#fps');
            fps.value = '480';
            fps.dispatchEvent(new Event('change'));
        """)
        time.sleep(.4)
        s.go(base + '/details.html')
        s.wait("document.title === 'Details'")
        s.js("""
            document.body.style.height = '5000px';
            document.body.textContent = 'sample '.repeat(4200);
            window.samples = [];
            document.addEventListener('wheel', () => window.start = performance.now(), {passive: true});
            document.addEventListener('scroll', () => samples.push([Math.round(performance.now() - start), scrollY]));
        """)
        pointer(s.pid)(320, 300)
        mouse(2048, -120)
        time.sleep(.9)
        y, steps = s.js("return [scrollY, samples]")
        print("Wheel at 480 FPS", y, steps, flush=True)
        # Servo's Window::ScrollY casts the compositor offset to i32. A
        # fractional sum of 75.99999 is exposed to this page as 75.
        assert y in (75, 76) and len(steps) >= 3 and steps[-1][0] < 500, steps
        print("PASS wheel duration at high FPS limit", flush=True)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
    check_high_limit(Path(sys.argv[1]).resolve())
