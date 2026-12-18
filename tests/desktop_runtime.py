#!/usr/bin/env python3
"""Run the actual desktop executable against an isolated local web fixture."""

import argparse
import contextlib
import json
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


# Original synthetic fixture: 36 moving-ball frames at 160×90, 12 fps, H.264 baseline.
MEDIA = Path(__file__).with_name("fixtures") / "playback.mp4"
MEDIA_PAGE = b'''<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Native video playback check</title><video width="160" height="90" muted playsinline></video>
<script>
const video = document.querySelector('video');
const report = event => fetch('/probe/media/' + event);
function frame(_, info) {
    if (info.mediaTime >= 1 && info.presentedFrames > 1) {
        clearTimeout(diagnostics);
        report(`frames/${info.mediaTime}/${info.presentedFrames}`);
    } else {
        video.requestVideoFrameCallback(frame);
    }
}
video.addEventListener('error', () => report('error/' + video.error.code));
const diagnostics = setTimeout(() => report(`status/${video.readyState}/${video.currentTime}/${video.paused}/${document.visibilityState}`), 12000);
video.requestVideoFrameCallback(frame);
video.src = '/playback.mp4';
video.play().catch(error => report('error/' + error.name));
</script>'''


YOUTUBE_URL = "https://www.youtube.com/watch?v=jNQXAC9IVRw"
YOUTUBE_PROBE = Path(__file__).with_name("youtube_probe.js")


NAVIGATIONS = 12


class Fixture(BaseHTTPRequestHandler):
    download = b"Ruzt download check\n"

    def do_GET(self):
        if self.path in ('/first', '/media') and getattr(self.server, 'report_start', False):
            self.server.events.put(self.path[1:] + '-request')
        if self.path.startswith("/probe/"):
            self.server.events.put(self.path.removeprefix("/probe/"))
            self.send_response(204)
            self.end_headers()
            return
        if self.path in ("/media", "/media-loop", "/youtube-probe"):
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            # WebView2 adds unpacked extensions asynchronously after the first navigation.
            if self.path == '/media-loop':
                self.wfile.write(MEDIA_PAGE.replace(b'video.src =', b'''video.addEventListener('ended', () => {
    video.currentTime = 0;
    video.requestVideoFrameCallback(frame);
    video.play().catch(error => report('error/' + error.name));
});
video.src ='''))
            else:
                self.wfile.write(MEDIA_PAGE if self.path == "/media" else
                                 b'<!doctype html><meta http-equiv="refresh" content="1"><title>Waiting for playback observer</title>')
            return
        if self.path == "/playback.mp4":
            self.send_video()
            return
        if self.path in ('/pagead/js/adsbygoogle.js', '/normal.js'):
            self.server.events.put('request' + self.path + '/' + self.headers['Host'].split(':')[0])
            self.send_response(200)
            self.send_header('Content-Type', 'application/javascript')
            self.end_headers()
            self.wfile.write(b'(window.loaded ||= []).push(new URL(document.currentScript.src).hostname);')
            return
        if self.path == '/hang':
            # Leave the provisional navigation waiting for headers. Only a
            # client disconnect counts as cancellation, never a server timeout.
            self.connection.settimeout(20)
            self.server.events.put('waiting/hang')
            with contextlib.suppress(ConnectionResetError):
                if self.connection.recv(1):
                    return
            self.server.events.put('stopped/hang')
            return
        if self.path == '/daily':
            self.server.events.put('request/daily')
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>Daily article</title><main>Quartet</main>
                <p style="margin-top:300vh" id="target">Quartz</p>
                <script>
                const report = event => fetch('/probe/' + event);
                document.onvisibilitychange = () => report('article/' + document.visibilityState);
                onpageshow = () => {
                    let width = innerWidth;
                    report('shown/' + width);
                    onresize = () => {
                        if (width !== innerWidth) report('width/' + (width = innerWidth));
                    };
                };
                new IntersectionObserver(([entry], observer) => {
                    if (entry.isIntersecting) {
                        observer.disconnect();
                        report('visible/quartz');
                    }
                }).observe(document.getElementById('target'));
                </script>''')
            return
        if self.path.startswith('/immediate-'):
            self.server.events.put('request' + self.path)
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>Input check</title><p>Submitted</p>
                <script>onload=()=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
                    if (document.querySelector('p').offsetHeight > 0)
                        fetch('/probe/paint'+location.pathname);
                }))</script>''')
            return
        if self.path in ('/red', '/green'):
            color = 'ae2538' if self.path == '/red' else '16aa45'
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(f'<!doctype html><title>Timing</title><body style="background:#{color}">'.encode())
            return
        if self.path in ('/reading', '/player'):
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><body style="height:4000px"><script>
                const reading = location.pathname === '/reading';
                const loaded = () => fetch('/probe/loaded' + location.pathname);
                if (reading) {
                    onload = loaded;
                    addEventListener('scroll', () => fetch('/probe/scrolled'), {once:true});
                } else {
                    const video = document.createElement('video');
                    video.preload = 'metadata';
                    video.onloadedmetadata = loaded;
                    video.src = '/playback.mp4';
                    document.body.append(video);
                }
                let hidden = false;
                document.addEventListener('visibilitychange', () => {
                    if (document.hidden) hidden = true;
                    else if (hidden) {
                        const retained = reading ? scrollY > 0 : document.querySelector('video').duration > 0;
                        fetch('/probe/live' + location.pathname + '/' + retained);
                    }
                });
            </script>''')
            return
        if self.path == '/draft-check':
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><input autofocus><script>
                const input = document.querySelector('input');
                input.addEventListener('focus', () => requestAnimationFrame(() => requestAnimationFrame(() => {
                    if (document.hasFocus() && document.activeElement === input) fetch('/probe/form-focused');
                })), {once:true});
                input.onkeydown = e => {
                    if (e.key === 'Enter') fetch('/probe/draft-' + input.value);
                };
            </script>''')
            return
        if self.path.startswith('/gallery-'):
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>Photo editor</title><body>
<a id="next" style="display:block;height:80px">Next image</a>
<script>
document.getElementById('next').href = '/gallery-' + (Number(location.pathname.split('-')[1]) + 1);
// A 48 MiB editable raster with four visible canvas layers and a long list.
const pixels = new Uint8ClampedArray(4096 * 3072 * 4);
pixels.fill(187);
for (let i = 0; i < 4; i++) {
    const layer = document.createElement('canvas');
    layer.width = 2048; layer.height = 1536; layer.style.width = '40%';
    layer.getContext('2d').putImageData(new ImageData(pixels.subarray(i * 12582912, (i+1) * 12582912), 2048), 0, 0);
    document.body.append(layer);
}
for (let i = 0; i < 3000; i++) {
    const item = document.createElement('p'); item.textContent = `Photo ${i}`; document.body.append(item);
}
addEventListener('pageshow', event => requestAnimationFrame(() => requestAnimationFrame(() => {
    const canvas = document.querySelector('canvas');
    const value = canvas.getContext('2d').getImageData(0, 0, 1, 1).data[3];
    if (value === pixels[pixels.length - 1] && value === 187 && document.querySelectorAll('p').length === 3000)
        fetch('/probe/editor' + location.pathname + '/' + event.persisted);
})));
</script>''')
            return
        if self.path.startswith('/isolation-'):
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>Storage check</title><body>
            <a href="/isolation-popup" target="_blank" style="display:block;height:120px">Open</a>
            <script>
            const name = location.pathname.slice(11);
            const prior = localStorage.getItem('scope') || 'empty';
            const cookie = document.cookie.includes('scope=regular');
            if (name !== 'return') {
              localStorage.setItem('scope', name);
              document.cookie = 'scope=' + name + '; path=/';
            }
            onload = () => setTimeout(() => fetch(`/probe/scope/${name}/${prior}/${cookie}/${getComputedStyle(document.body).getPropertyValue('--probe').trim() || 'none'}`), 200);
            </script>''')
            return
        if self.path == '/long-page':
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>Full document</title>
                <body style="margin:0;height:2400px;background:#789"><footer style="position:absolute;top:2300px">Bottom</footer>
                <script>onload=()=>fetch('/probe/long-page/'+innerWidth+'/'+innerHeight+'/255')</script>''')
            return
        if self.path == '/article':
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>Article</title><main>News</main>
                <iframe src="http://localhost:PORT/widget"></iframe>
                <iframe src="http://localhost:PORT/pagead/ads?placement=right"></iframe>
                <script>onload=()=>requestAnimationFrame(()=>fetch('/probe/article/'+document.querySelector('main').offsetHeight))</script>'''.replace(b'PORT', str(self.server.server_port).encode()))
            return
        if self.path in ('/widget', '/pagead/ads?placement=right'):
            ad = self.path != '/widget'
            self.server.events.put('ad-frame-request' if ad else 'widget-request')
            self.send_response(200)
            self.send_header('Content-Type','text/html')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><body><canvas width="1920" height="1080"></canvas><script>
                const ctx=document.querySelector('canvas').getContext('2d');
                ctx.fillRect(0,0,1920,1080); const frames=[];
                for(let i=0;i<4;i++) frames.push(ctx.getImageData(0,0,1920,1080));
                </script>''' if ad else b'<!doctype html>Weather')
            return
        if self.path == '/third-party-check':
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><script src="/normal.js"></script>
              <script src="http://127.0.0.1:PORT/normal.js"></script>
              <script>onload=()=>fetch('/probe/third-party/'+window.loaded.join('-'))</script>'''.replace(b'PORT', str(self.server.server_port).encode()))
            return
        if self.path == '/filters':
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>Filter fixture</title>
                <script src="/pagead/js/adsbygoogle.js"></script>
                <script src="http://localhost:PORT/normal.js"></script>
                <script src="http://localhost:PORT/pagead/js/adsbygoogle.js"></script>
                <main>Article</main><script>
                addEventListener('load', () => setTimeout(() => {
                    const ad = document.createElement('div');
                    ad.className = 'ad-banner'; ad.textContent = 'Ad'; document.body.append(ad);
                    const hidden = ['ad-banner', 'sponsor', 'paid'].every(name => {
                        ad.className = name;
                        return getComputedStyle(ad).display === 'none';
                    });
                    const article = document.querySelector('main').offsetHeight > 0;
                    fetch(`/probe/filter/${window.loaded.join('-')}/${hidden}/${article}`);
                }, 800));</script>'''.replace(b'PORT', str(self.server.server_port).encode()))
            return
        if self.path == "/extensions":
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write(b'<!doctype html><title>Extension test</title><script>fetch("/probe/page/" + (window.chrome?.storage ? "exposed" : "isolated"))</script>')
            return
        if self.path == "/spa":
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write(b'''<!doctype html><title>History fixture</title>
<button style="margin: 12px; width: 150px; height: 42px" onclick="history.pushState({}, '', '/spa/detail'); history.replaceState({}, '', '/spa/detail#section')">In-page route</button>''')
            return
        if self.path == "/redirect":
            self.send_response(302)
            self.send_header("Location", "/first")
            self.end_headers()
            return
        if self.path == "/attachment":
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", 'attachment; filename="check.txt"')
            self.send_header("Content-Length", str(len(self.download)))
            self.end_headers()
            self.wfile.write(self.download)
            return
        if self.path.startswith("/favicon"):
            self.send_error(404)
            return
        page = "Second" if self.path == "/second" else "First"
        html = f'''<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Waiting for JavaScript — Ruzt runtime</title><body><h1>{page} — Ruzt runtime</h1>
<a href="/second">Same-tab link</a><br><a href="/second" target="_blank">New-tab link</a><br>
<a href="/attachment">Download file</a>
<canvas id="probe" width="1" height="1" aria-hidden="true"></canvas>
<script>
async function report() {{
    try {{
        const ctx = document.getElementById('probe').getContext('2d');
        ctx.fillStyle = '#369'; ctx.fillRect(0, 0, 1, 1);
        const alpha = ctx.getImageData(0, 0, 1, 1).data[3];
        document.title = `Reporting ${{innerWidth}}x${{innerHeight}}, alpha ${{alpha}} — Ruzt runtime`;
        const response = await fetch(`/probe/${{location.pathname.slice(1)}}/${{innerWidth}}/${{innerHeight}}/${{alpha}}`);
        if (!response.ok) throw new Error('probe returned HTTP ' + response.status);
        document.title = '{page} — Ruzt runtime';
        const step = /^\\/cycle-(\\d+)$/.exec(location.pathname);
        if (step && Number(step[1]) < {NAVIGATIONS}) {{
            requestAnimationFrame(() => requestAnimationFrame(() => location.assign('/cycle-' + (Number(step[1]) + 1))));
        }}
    }} catch (error) {{
        document.title = 'Render probe failed: ' + error.message;
    }}
}}
addEventListener('DOMContentLoaded', report, {{once: true}});
addEventListener('pageshow', event => {{ if (event.persisted) report(); }});
addEventListener('resize', report);
</script>'''.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(html)

    def do_POST(self):
        length = self.headers.get("Content-Length", "0")
        if self.path != "/probe/youtube" or not length.isdecimal() or not 0 < int(length) <= 4096:
            self.send_error(400)
            return
        self.server.events.put("youtube/" + self.rfile.read(int(length)).decode("utf-8", errors="replace"))
        self.send_response(204)
        self.end_headers()

    def do_HEAD(self):
        if self.path == "/playback.mp4":
            self.send_video()
        else:
            self.send_error(404)

    def send_video(self):
        # AVFoundation probes with Range: bytes=0-1 before fetching media.
        clip = MEDIA.read_bytes()
        size = len(clip)
        start, end = 0, size
        request = self.headers.get("Range") if self.command == "GET" else None
        if request is not None:
            bounds = re.fullmatch(r"bytes=([0-9]{0,20})-([0-9]{0,20})", request)
            if bounds:
                first, last = bounds.groups()
                if first:
                    start = int(first)
                    end = min(size, int(last) + 1) if last else size
                elif last:
                    start = max(0, size - int(last))
                else:
                    bounds = None
            if not bounds or start >= end:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{size}")
                self.end_headers()
                return
        self.send_response(206 if request is not None else 200)
        if request is not None:
            self.send_header("Content-Range", f"bytes {start}-{end - 1}/{size}")
        self.send_header("Content-Type", "video/mp4")
        self.send_header("Content-Length", str(end - start))
        self.send_header("Accept-Ranges", "bytes")
        self.end_headers()
        if self.command == "GET":
            self.wfile.write(memoryview(clip)[start:end])

    def log_message(self, fmt, *args):
        print(f"fixture: {fmt % args}", file=sys.stderr)


@contextlib.contextmanager
def web_fixture(*, report_start=False):
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.events = queue.Queue()
        server.report_start = report_start
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        host = "localhost" if sys.platform == "darwin" else "127.0.0.1"
        try:
            yield f"http://{host}:{server.server_port}", server.events
        finally:
            server.shutdown()
            thread.join()


def profile_env(root, start):
    root = Path(root)
    env = os.environ | {
        "HOME": str(root / "home"),
        "USERPROFILE": str(root / "home"),
        "APPDATA": str(root / "config"),
        "LOCALAPPDATA": str(root / "data"),
        "XDG_CONFIG_HOME": str(root / "config"),
        "XDG_CACHE_HOME": str(root / "cache"),
        "XDG_DATA_HOME": str(root / "data"),
        "RUZT_START_URL": start,
        "RUZT_DOWNLOADS_DIR": str(root / "downloads"),
        "RUZT_EXTENSIONS_DIR": str(root / "extensions"),
        "GSETTINGS_BACKEND": "memory",
        "RUZT_UPDATE_CHECK": "0",
    }
    for subdir in ("home", "config", "data", "cache"):
        (root / subdir).mkdir()
    env.pop("RUZT_SYNC_DIR", None)
    # A global WebView2 override would merge tab and trusted chrome profiles.
    env.pop("WEBVIEW2_USER_DATA_FOLDER", None)
    return env


def assert_paint(events, page):
    deadline = time.monotonic() + 20
    while (remaining := deadline - time.monotonic()) > 0:
        try:
            event = events.get(timeout=remaining)
            if event.startswith('media/status/'):
                continue
            name, width, height, alpha = event.split('/')
        except queue.Empty:
            break
        assert not name.startswith("idle-"), f"background tab rendered during restore: {name}"
        if name == page:
            assert int(width) >= 300 and int(height) >= 96 and alpha == "255", (width, height, alpha)
            print(f"{page}: committed and painted at {width}×{height}")
            return
    raise AssertionError(f"page did not render: {page}")


def assert_navigation_cycle(events):
    for step in range(1, NAVIGATIONS + 1):
        assert_paint(events, f"cycle-{step}")
    print(f"Verified {NAVIGATIONS} consecutive document navigations")


def restore_fixture(root, url):
    folder = root / {"darwin": "home/Library/Application Support/Ruzt", "win32": "config/Ruzt"}.get(sys.platform, "config/ruzt")
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "welcome.done").touch()
    spaces = [{"id": 1, "name": "Personal", "color": "#71869b"},
              {"id": 4, "name": "Project Alpha", "color": "#508c98"}]
    tabs = [dict(id=i, url=url + f"/idle-{i}", title=f"Tab {i}", pinned=i == 1, space_id=1) for i in range(1, 100)]
    tabs.append(dict(id=100, url=url + "/cycle-1", title="Active", pinned=False, space_id=4))
    path = folder / "session.json"
    path.write_text(json.dumps(dict(version=1, active_space=4, active_tab=100, spaces=spaces, tabs=tabs)), encoding="utf-8")
    return path, spaces, tabs


def assert_workspace_restored(fixture, url):
    path, spaces, tabs = fixture
    for _ in range(100):
        saved = json.loads(path.read_text(encoding="utf-8"))
        if saved["tabs"][-1]["url"] == url + f"/cycle-{NAVIGATIONS}":
            assert saved["active_space"] == 4 and saved["active_tab"] == 100
            assert saved["spaces"] == spaces and saved["tabs"][:-1] == tabs[:-1]
            assert saved["tabs"][-1]["space_id"] == 4
            print("Restored 100 tabs, active custom workspace and original pins intact")
            return
        time.sleep(0.1)
    raise AssertionError("Final navigation not persisted in restored workspace")


def assert_media(events):
    deadline = time.monotonic() + 20
    status = 'no playback diagnostics received'
    while (remaining := deadline - time.monotonic()) > 0:
        try:
            event = events.get(timeout=remaining)
        except queue.Empty:
            break
        if event.startswith("media/"):
            _, kind, *fields = event.split("/")
            assert kind != "error", f"Native media error: {'/'.join(fields)}"
            if kind == 'status':
                status = event
                continue
            seconds, frames = float(fields[0]), int(fields[1])
            assert seconds >= 1 and frames > 1, (seconds, frames)
            print(f"Native H.264: {seconds:.2f}s, {frames} presented frames")
            return
    raise AssertionError(f"Native H.264 never presented one second of video: {status}")


def assert_youtube_report(events):
    deadline = time.monotonic() + 35
    last = None
    while (remaining := deadline - time.monotonic()) > 0:
        try:
            event = events.get(timeout=remaining)
        except queue.Empty:
            break
        if event.startswith("youtube/"):
            last = json.loads(event.removeprefix("youtube/"))
            assert not last.get("blocked"), "YouTube requires sign-in to confirm this client is not a bot"
            if last.get("passed"):
                print(f"YouTube watch page: {last}")
                return
    raise AssertionError(f"YouTube watch page did not present advancing frames; last sample: {last}")


def install_youtube_probe(root, start):
    extension = root / "extensions" / "youtube-playback"
    extension.mkdir(parents=True)
    matches = ["https://www.youtube.com/*"]
    script = YOUTUBE_PROBE.read_text(encoding="utf-8")
    script += """
if (location.origin === 'https://www.youtube.com' && location.pathname === '/watch') {
    observeYoutube(({title, ...state}) => {
        const sample = 'Ruzt playback: ' + JSON.stringify(state);
        document.title = sample;
        // YouTube can replace its title before Ruzt saves the session.
        if (state.passed || state.blocked) {
            new MutationObserver(() => {
                if (document.title !== sample) document.title = sample;
            }).observe(document.head, {childList: true, subtree: true, characterData: true});
        }
    });
}
"""
    if os.name == "nt":
        matches.append("http://127.0.0.1/*")
        script += f"if (location.href === {json.dumps(start)}) location.replace({json.dumps(YOUTUBE_URL)});\n"
    (extension / "manifest.json").write_text(json.dumps({
        "manifest_version": 3, "name": "YouTube playback probe", "version": "1.0.0",
        "content_scripts": [{"matches": matches, "js": ["observe.js"]}],
    }), encoding="utf-8")
    (extension / "observe.js").write_text(script, encoding="utf-8")


def assert_youtube_session(browser, root):
    config_dir = {
        "darwin": "home/Library/Application Support/Ruzt", "win32": "config/Ruzt",
    }.get(sys.platform, "config/ruzt")
    path = root / config_dir / "session.json"
    prefix = "Ruzt playback: "
    deadline = time.monotonic() + 35
    last = None
    while time.monotonic() < deadline:
        assert browser.poll() is None, f"browser exited: {browser.returncode}"
        if path.is_file():
            title = json.loads(path.read_text(encoding="utf-8"))["tabs"][0]["title"]
            if title.startswith(prefix):
                last = json.loads(title.removeprefix(prefix))
                assert not last.get("blocked"), "YouTube requires sign-in to confirm this client is not a bot"
                if last.get("passed"):
                    print(f"YouTube watch page: {last}")
                    return
        time.sleep(0.25)
    raise AssertionError(f"YouTube watch page did not present advancing frames; last sample: {last}")


def assert_youtube_cdp(port):
    subprocess.run(["node", str(YOUTUBE_PROBE.with_name("youtube_cdp.mjs")), str(port)], check=True, timeout=40)


def assert_saved_address(root, address, *, failed=False, title=None, tab_count=1):
    for _ in range(65):
        paths = list(root.glob("**/session.json"))
        if len(paths) == 1:
            data = json.loads(paths[0].read_text(encoding="utf-8"))
            if len(data["tabs"]) == tab_count:
                tab = next(t for t in data["tabs"] if t['id'] == data['active_tab'])
                if (tab["url"] == address and tab["title"].endswith(" — connection error") == failed
                        and (title is None or tab["title"] == title)):
                    return
        time.sleep(0.1)
    raise AssertionError(f"session did not save {address}")


def linux_processes(browser):
    # GTK may launch sandbox helpers between the app and WebKit.
    pending = [browser.pid]
    while pending:
        proc = Path(f"/proc/{pending.pop()}")
        try:
            name = (proc / "comm").read_text().strip()
            for task in (proc / "task").iterdir():
                pending.extend(map(int, (task / "children").read_text().split()))
            yield proc, name
        except (FileNotFoundError, ProcessLookupError):
            continue


def report_native_memory(browser):
    # WKWebView helpers are launched by the OS, not necessarily descendants.
    if sys.platform == 'darwin':
        rss = int(subprocess.check_output(['ps', '-o', 'rss=', '-p', str(browser.pid)]))
        assert rss > 0
        print(f'RAM macOS app only: RSS {rss / 1024:.1f} MiB (excludes WebKit helpers)')
    elif os.name == 'nt':
        command = f'''
        $ErrorActionPreference = 'Stop'
        $all = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,PrivatePageCount
        $ids = @({browser.pid})
        do {{
            $more = @($all | Where-Object {{ $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids }})
            $ids += @($more | ForEach-Object {{ $_.ProcessId }})
        }} while ($more.Count)
        $tree = @($all | Where-Object {{ $_.ProcessId -in $ids }})
        $total = ($tree | Measure-Object -Property PrivatePageCount -Sum).Sum
        if ($total -le 0) {{ throw 'No private memory sample' }}
        Write-Output ('RAM Windows tree: private bytes {{0:F1}} MiB, {{1}} processes' -f ($total / 1MB), $tree.Count)
        '''
        subprocess.run(['powershell.exe', '-NoProfile', '-NonInteractive', '-Command', command],
                       check=True, timeout=30)


def sample_memory(browser, label):
    time.sleep(2)
    pss = swap = processes = renderers = 0
    for proc, name in linux_processes(browser):
        try:
            lines = (proc / 'smaps_rollup').read_text().splitlines()
        except (FileNotFoundError, ProcessLookupError):
            continue
        processes += 1
        renderers += name.startswith('WebKitWebProces')
        for line in lines:
            if line.startswith('Pss:'):
                pss += int(line.split()[1])
            elif line.startswith('SwapPss:'):
                swap += int(line.split()[1])
    assert browser.poll() is None and pss > 0
    print(f'{label} processes={processes} renderers={renderers} PSS={pss/1024:.1f} MiB SwapPSS={swap/1024:.1f} MiB')


def measure_workspace(exe):
    with smoke_profile() as folder, web_fixture() as (url, events):
        root = Path(folder)
        env = profile_env(root, url)
        env.pop('RUZT_START_URL')
        path, spaces, tabs = restore_fixture(root, url)
        # Saved searches in the visible workspace, not 99 unloaded tabs in another space.
        for tab in tabs[:-1]:
            tab['space_id'] = 4
            tab['url'] += '?filter=' + 'category=landscape&' * 50
        path.write_text(json.dumps(dict(version=1, active_space=4, active_tab=100, spaces=spaces, tabs=tabs)))
        browser = subprocess.Popen([exe], cwd=root, env=env)
        try:
            assert_navigation_cycle(events)
            assert_workspace_restored((path, spaces, tabs), url)
            sample_memory(browser, 'Workspace tabs=100')
        finally:
            browser.terminate()
            browser.wait(timeout=10)

def measure_tab_latency(browser, window, url, xdo):
    # Sample one pixel of the actual Xvfb surface, not the saved tab metadata.
    import ctypes as c
    from statistics import median
    lib = c.CDLL('libX11.so.6')
    ptr, xid = c.c_void_p, c.c_ulong

    def bind(name, result, *args):
        fn = getattr(lib, name)
        fn.restype, fn.argtypes = result, args
        return fn

    display = bind('XOpenDisplay', ptr, c.c_char_p)(None)
    assert display, 'X11 display unavailable'
    root = bind('XDefaultRootWindow', xid, ptr)(display)
    get = bind('XGetImage', ptr, ptr, xid, c.c_int, c.c_int, c.c_uint, c.c_uint, xid, c.c_int)
    pixel = bind('XGetPixel', xid, ptr, c.c_int, c.c_int)
    destroy = bind('XDestroyImage', c.c_int, ptr)
    red, green = 0xae2538, 0x16aa45

    def painted(colors):
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            image = get(display, root, 600, 200, 1, 1, 0xffffffff, 2)
            assert image, 'Cannot sample test surface'
            value = pixel(image, 0, 0)
            destroy(image)
            if value in colors:
                return
            time.sleep(.004)
        raise AssertionError((browser.poll(), hex(value), colors))

    def measure(key, *colors):
        start = time.monotonic()
        xdo('key', '--delay', '1', key)
        painted(colors)
        ms = (time.monotonic() - start) * 1000
        time.sleep(.25)
        return ms

    try:
        xdo('windowmove', window, '0', '0')
        painted([red])
        time.sleep(.5)
        opened, closed, switched = [], [], []
        for _ in range(7):
            opened.append(measure('ctrl+t', 0xfafafa, 0x161616))
            closed.append(measure('ctrl+w', red))
        first_loads = []
        for n in range(5):
            xdo('key', 'ctrl+t', 'sleep', '0.6', 'key', 'ctrl+l', 'sleep', '0.2', 'key', 'ctrl+a', 'type', '--delay', '35', url + '/green')
            first_loads.append(measure('Return', green))
            if n < 4:
                measure('ctrl+w', red)
        time.sleep(.5)
        for _ in range(6):
            switched.extend([measure('ctrl+1', red), measure('ctrl+2', green)])
        for name, values in [('open', opened), ('close', closed), ('switch', switched), ('enter', first_loads)]:
            print(f'Tab latency {name}: n={len(values)} median={median(values):.1f}ms max={max(values):.1f}ms samples={[round(v, 1) for v in values]}')
    finally:
        bind('XCloseDisplay', c.c_int, ptr)(display)

def browser_window(browser):
    cmd = ['xdotool', 'search', '--sync', '--onlyvisible', '--all',
           '--pid', str(browser.pid), '--name', '^Ruzt Browser$']
    deadline = time.monotonic() + 10
    while True:
        try:
            return subprocess.check_output(cmd, text=True, stderr=subprocess.PIPE,
                                           timeout=deadline - time.monotonic()).splitlines()[0]
        except subprocess.CalledProcessError as exc:
            # Transient windows can disappear between XQueryTree and XGetWindowAttributes.
            if 'BadWindow' not in exc.stderr or browser.poll() is not None or time.monotonic() >= deadline:
                raise

def measure_tabs(exe, idle, verify, *, previous=False):
    def xdo(*args):
        return subprocess.check_output(['xdotool', *args], text=True, timeout=10).strip()

    with smoke_profile() as folder, web_fixture() as (url, events):
        root = Path(folder)
        env = profile_env(root, url + ('/red' if idle else '/gallery-1'))
        config = root / 'config/ruzt'
        config.mkdir()
        if idle:
            (config / 'settings.json').write_text(json.dumps({'memory_saver': True}))
        (config / 'adblock-cache.json').write_text(json.dumps({
            'version': 4, 'fetched_at': int(time.time()), 'hosts': [],
            'cosmetic_global': ['.ad-banner'], 'cosmetic_by_host': {},
        }))
        browser = subprocess.Popen([exe], cwd=root, env=env)
        try:
            window = browser_window(browser)
            xdo('windowfocus', '--sync', window)
            if idle:
                measure_tab_latency(browser, window, url, xdo)
                xdo('key', 'ctrl+w', 'sleep', '0.4', 'key', 'ctrl+t', 'sleep', '0.7')
                sample_memory(browser, 'New Tab visible')
                xdo('key', 'ctrl+w', 'sleep', '0.4')
                xdo('key', 'ctrl+l', 'sleep', '0.2', 'key', 'ctrl+a', 'type', url + '/article')
                xdo('key', 'Return')
                requests = set()
                while True:
                    report = events.get(timeout=15)
                    if report.startswith('article/'):
                        assert int(report.split('/')[1]) > 0
                        break
                    requests.add(report)
                assert 'widget-request' in requests, requests
                assert ('ad-frame-request' in requests) == (not (verify or previous)), requests
                sample_memory(browser, 'Active article')
                xdo('key', 'ctrl+l', 'sleep', '0.2', 'key', 'ctrl+a', 'type', url + '/gallery-1')
                xdo('key', 'Return')
            for page in range(1, 5):
                if page > 1:
                    xdo('key', 'ctrl+t', 'sleep', '0.7', 'key', 'ctrl+l', 'sleep', '0.2', 'key', 'ctrl+a', 'type', url + f'/gallery-{page}')
                    xdo('key', 'Return')
                event = events.get(timeout=20)
                assert event.startswith(f'editor/gallery-{page}/'), event
                if page in (1, 4):
                    sample_memory(browser, f'Gallery tabs={page}')
            if idle:
                # Explicit saver can release all three untouched background drawings.
                # Both builds get the same idle interval, without synthetic clocks.
                time.sleep(70)
                sample_memory(browser, 'Gallery idle')
                assert_saved_address(root, url + '/gallery-4', tab_count=4)
                if verify:
                    for page in (3, 1, 2):
                        start = time.monotonic()
                        xdo('key', '--delay', '1', f'ctrl+{page}')
                        assert events.get(timeout=20) == f'editor/gallery-{page}/false'
                        print(f'Tab latency restore {page}: {(time.monotonic()-start)*1000:.1f}ms')
                    xdo('mousemove', '--window', window, '116', '27', 'click', '1')
                    assert_saved_address(root, 'ruzt://newtab', tab_count=4)
                    xdo('sleep', '0.4', 'mousemove', '--window', window, '144', '27', 'click', '1')
                    assert events.get(timeout=20).startswith('editor/gallery-2/')
                    xdo('key', 'ctrl+4')
                    assert_saved_address(root, url + '/gallery-4', tab_count=4)
                    print('Idle graphics tabs repainted; Back and Forward restored')
            for page in (3, 2, 1):
                xdo('key', 'ctrl+w')
                assert_saved_address(root, url + f'/gallery-{page}', tab_count=page)
            sample_memory(browser, 'Gallery recovered')
            if idle and verify:
                xdo('key', 'ctrl+l', 'sleep', '0.2', 'key', 'ctrl+a', 'type', url + '/draft-check')
                xdo('key', 'Return')
                assert events.get(timeout=20) == 'form-focused'
                xdo('key', '--delay', '60', 'u', 'n', 's', 'a', 'v', 'e', 'd')
                xdo('key', 'Return')
                before = events.get(timeout=10)
                assert before == 'draft-unsaved', before
                for page in ('reading', 'player', 'gallery-5'):
                    xdo('key', 'ctrl+t', 'sleep', '0.6', 'key', 'ctrl+l', 'sleep', '0.2', 'key', 'ctrl+a', 'type', url + '/' + page)
                    xdo('key', 'Return')
                    if page == 'gallery-5':
                        assert events.get(timeout=20).startswith('editor/gallery-5/')
                    else:
                        assert events.get(timeout=20) == 'loaded/' + page
                    if page == 'reading':
                        xdo('sleep', '0.4', 'mousemove', '--window', window, '340', '180', 'click', '5')
                        assert events.get(timeout=10) == 'scrolled'
                time.sleep(70)
                for tab, report in [('2', 'live/reading/true'), ('3', 'live/player/true')]:
                    xdo('key', 'ctrl+' + tab)
                    actual = events.get(timeout=10)
                    assert actual == report, actual
                print('Reading position and media document retained')
                xdo('key', 'ctrl+1', 'sleep', '0.6', 'mousemove', '--window', window, '269', '62', 'click', '1', 'key', 'Return')
                after = events.get(timeout=10)
                assert after == before, after
                print('Inactive form retained unsaved input')
        finally:
            browser.terminate()
            browser.wait(timeout=10)

def compare_history_cache(exe):
    def xdo(*args):
        return subprocess.check_output(['xdotool', *args], text=True, timeout=10).strip()

    for saver in (False, True):
        with smoke_profile() as folder, web_fixture() as (url, events):
            root = Path(folder)
            env = profile_env(root, url + '/gallery-1')
            config = root / 'config/ruzt'
            config.mkdir()
            (config / 'settings.json').write_text(json.dumps({'memory_saver': saver}))
            (config / 'adblock-cache.json').write_text(json.dumps({
                'version': 4, 'fetched_at': int(time.time()), 'hosts': [],
                'cosmetic_global': ['.ad-banner'], 'cosmetic_by_host': {},
            }))
            browser = subprocess.Popen([exe], cwd=root, env=env)
            try:
                window = browser_window(browser)
                xdo('windowfocus', '--sync', window)
                for step, page in enumerate((1, 2, 3, 4, 3, 4)):
                    if step in (4, 5):
                        xdo('mousemove', '--window', window, '116' if step == 4 else '144', '27', 'click', '1')
                    elif step:
                        xdo('mousemove', '--window', window, '270', '80', 'click', '1')
                    event = events.get(timeout=20)
                    assert event.startswith(f'editor/gallery-{page}/'), event
                    if saver:
                        assert event.endswith('/false'), event
                    assert_saved_address(root, url + f'/gallery-{page}')
                    sample_memory(browser, f'Editor saver={saver} step={step} {event}')
            finally:
                browser.terminate()
                browser.wait(timeout=10)


def assert_endurance(browser, root, url, events, hours):
    started = time.monotonic()

    def sample(phase):
        ram = swap = processes = 0
        for proc, name in linux_processes(browser):
            try:
                lines = (proc / "smaps_rollup").read_text().splitlines()
            except (FileNotFoundError, ProcessLookupError):
                continue
            fields = {line.split(':')[0]: int(line.split()[1]) for line in lines
                      if line.startswith(("Pss:", "SwapPss:"))}
            print(f"PSS {phase} {name} pid={proc.name} KiB={fields['Pss']}")
            ram += fields['Pss']
            swap += fields['SwapPss']
            processes += 1
        assert browser.poll() is None and processes, browser.returncode
        print(f"RAM {time.monotonic()-started:.1f}s {phase}: {processes} processes, "
              f"PSS {ram/1024:.1f} MiB, SwapPSS {swap/1024:.1f} MiB")
        return processes

    def xdo(*args):
        return subprocess.check_output(["xdotool", *args], text=True, timeout=10).strip()

    window = browser_window(browser)
    xdo("windowfocus", "--sync", window)
    baseline = sample('initial')
    for _ in range(60):
        time.sleep(60)
        sample('idle')
    cycle = 0
    while cycle < 30 or time.monotonic() - started < hours * 3600:
        for tab in range(3):
            page = f"tab-{cycle}-{tab}"
            xdo("key", "ctrl+t", "sleep", "0.5", "key", "ctrl+l", "sleep", "0.2", "key", "ctrl+a", "type", url + '/' + page)
            xdo("key", "Return")
            assert_paint(events, page)
        sample('four-tabs')
        media = '/media-loop' if cycle == 0 else '/media'
        xdo("key", "ctrl+l", "sleep", "0.2", "key", "ctrl+a", "type", url + media)
        xdo("key", "Return")
        assert_media(events)
        sample('video')
        if cycle == 0:
            for _ in range(60):
                assert_media(events)
            sample('sustained')
        for _ in range(3):
            xdo("key", "ctrl+w", "sleep", "0.4")
        assert_saved_address(root, url + '/first')
        xdo("key", "ctrl+r")
        assert_paint(events, 'first')
        time.sleep(5)
        assert sample('closed') <= baseline + 2, f"process accumulation at cycle {cycle+1}"
        cycle += 1
    # Separate transient decode buffers from memory retained after the workload.
    for _ in range(5):
        time.sleep(60)
        assert sample('recovery') <= baseline + 2, 'process accumulation after cooldown'
    print(f'Completed one hour idle, {cycle} tab/video/reload cycles and five minutes recovery')


def daily_startup(exe):
    def xdo(*args):
        return subprocess.check_output(['xdotool', *args], text=True, timeout=12).strip()

    with smoke_profile() as folder, web_fixture() as (url, events):
        root = Path(folder)
        env = profile_env(root, url + '/red')
        config = root / 'config/ruzt'
        config.mkdir()
        (config / 'adblock-cache.json').write_text(json.dumps({
            'version': 4, 'fetched_at': int(time.time()), 'hosts': [],
            'cosmetic_global': ['.ad-banner'], 'cosmetic_by_host': {},
        }))
        path = config / 'session.json'

        @contextlib.contextmanager
        def launch(*args):
            start = time.monotonic()
            browser = subprocess.Popen([exe, *args], cwd=root, env=env)
            try:
                window = browser_window(browser)
                xdo('windowfocus', '--sync', window)
                yield browser, start
                assert browser.poll() is None
            finally:
                browser.terminate()
                browser.wait(timeout=10)

        def submitted(page):
            request = events.get(timeout=12)
            assert request == 'request/' + page, request
            paint = events.get(timeout=12)
            assert paint == 'paint/' + page, paint
            print(f'{page}: request and visible text confirmed')

        with launch() as (browser, start):
            xdo('type', '--delay', '1', url + '/immediate-cold')
            xdo('key', 'Return')
            submitted('immediate-cold')
            print(f'Cold launch through immediate typed navigation: {1000*(time.monotonic()-start):.1f}ms')
            xdo('key', '--delay', '1', 'ctrl+t', 'type', '--delay', '1', url + '/immediate-typed')
            xdo('key', 'Return')
            submitted('immediate-typed')
            xdo('key', '--delay', '1', 'ctrl+l', 'type', '--delay', '2', 'unsent-project')
            xdo('key', 'ctrl+t', 'type', '--delay', '1', 'next-draft')
            xdo('key', 'ctrl+l', 'ctrl+c', 'sleep', '0.2')
            other = subprocess.check_output(['xclip', '-o', '-selection', 'clipboard'], text=True, timeout=5)
            assert other == 'next-draft', other
            xdo('key', 'ctrl+2', 'sleep', '0.2', 'key', 'ctrl+l', 'ctrl+c', 'sleep', '0.2')
            draft = subprocess.check_output(['xclip', '-o', '-selection', 'clipboard'], text=True, timeout=5)
            assert draft == 'unsent-project', draft
            assert draft not in path.read_text()
            xdo('key', 'Escape', 'sleep', '0.1', 'key', 'ctrl+w', 'sleep', '0.3')
            subprocess.run(['xclip', '-selection', 'clipboard'], input=url + '/immediate-paste', text=True, check=True, timeout=5)
            xdo('key', '--delay', '1', 'ctrl+t', 'ctrl+v')
            time.sleep(0.6)
            assert events.empty(), 'Unsubmitted paste made a request'
            xdo('key', 'Return')
            submitted('immediate-paste')
            assert_saved_address(root, url + '/immediate-paste', tab_count=3)
            assert path.stat().st_mode & 0o077 == 0
            print('Immediate typing, per-tab address draft and paste without speculative request passed')
            renderers = {proc for proc, name in linux_processes(browser) if name.startswith('WebKitWebProces')}
            xdo('key', 'ctrl+t', 'type', '--delay', '3', url + '/immediate-recover')
            xdo('key', 'Return')
            submitted('immediate-recover')
            new = {proc for proc, name in linux_processes(browser) if name.startswith('WebKitWebProces')} - renderers
            assert len(new) == 1, new
            # Only the new content renderer of this disposable test instance.
            import signal
            os.kill(int(new.pop().name), signal.SIGKILL)
            assert_saved_address(root, url + '/immediate-recover', title='Page stopped', tab_count=4)
            assert events.empty(), 'Renderer failure automatically replayed a request'
            xdo('key', 'ctrl+r')
            submitted('immediate-recover')
            print('Renderer failure kept the URL; explicit reload recovered')
            # A partial host defaults to HTTPS. A stale suggestion would
            # instead navigate to another tab's matching HTTP fixture URL.
            partial = url.split('://')[1] + '/immediate-'
            xdo('key', 'ctrl+l', 'type', '--delay', '10', partial)
            xdo('sleep', '0.4', 'key', 'Down', 'ctrl+l', 'Return')
            assert_saved_address(root, 'https://' + partial, failed=True, tab_count=4)
            assert events.empty(), 'Ctrl+L submitted a stale HTTP suggestion'

        env.pop('RUZT_START_URL')
        fixture = restore_fixture(root, url)
        with launch():
            assert_navigation_cycle(events)
            assert_workspace_restored(fixture, url)
        with launch():
            assert_paint(events, f'cycle-{NAVIGATIONS}')
            assert_workspace_restored(fixture, url)
        original = path.read_bytes()
        env['RUZT_START_URL'] = url + '/red'
        with launch('--private'):
            xdo('key', 'ctrl+t', 'type', '--delay', '3', url + '/immediate-private')
            xdo('key', 'Return')
            submitted('immediate-private')
            xdo('key', 'ctrl+w', 'sleep', '0.3')
        assert path.read_bytes() == original, 'Private window changed the regular session'
        newer = json.loads(original) | {'version': 2}
        duplicate = json.loads(original)
        duplicate['tabs'][1]['id'] = duplicate['tabs'][0]['id']
        invalid_space = json.loads(original)
        invalid_space['spaces'][0]['name'] = ''
        for broken in [b'{"tabs":[', json.dumps(newer).encode(),
                       json.dumps(duplicate).encode(), json.dumps(invalid_space).encode()]:
            assert broken != original
            path.write_bytes(broken)
            with launch():
                xdo('type', '--delay', '2', url + '/immediate-locked')
                xdo('key', 'Return')
                submitted('immediate-locked')
                xdo('key', 'ctrl+t', 'sleep', '0.3')
            assert path.read_bytes() == broken, 'Overwrote unreadable session'
        print('Restart, private Ctrl+T, truncated, newer and partially invalid session protection passed')


def assert_daily_features(browser, root, url, events):
    def xdo(*args):
        subprocess.run(['xdotool', *args], check=True, timeout=8)

    def navigate(path):
        xdo('key', 'ctrl+l', 'sleep', '0.2', 'key', 'ctrl+a', 'type', url + path)
        xdo('key', 'Return')

    def expect(prefix, *, reject=()):
        deadline = time.monotonic() + 10
        last = None
        while (remaining := deadline - time.monotonic()) > 0:
            try:
                last = events.get(timeout=remaining)
            except queue.Empty:
                break
            assert not last.startswith(reject), f'Unexpected {last} while waiting for {prefix}'
            if last.startswith(prefix):
                return last[len(prefix):]
        raise AssertionError(f'Expected {prefix}, last fixture event: {last}')

    config = root / 'config/ruzt'

    def saved_setting(name, value):
        path = config / 'settings.json'
        for _ in range(60):
            if path.exists() and json.loads(path.read_text())[name] == value:
                return
            time.sleep(0.05)
        raise AssertionError(f'Settings did not save {name}={value}')

    xdo('windowfocus', '--sync', browser_window(browser))
    navigate('/second')
    assert_paint(events, 'second')
    assert_saved_address(root, url + '/second')
    for key, page in [('alt+Left', 'first'), ('alt+Right', 'second')]:
        xdo('key', key)
        assert_paint(events, page)
        assert_saved_address(root, url + '/' + page)

    navigate('/daily')
    expect('request/daily')
    expect('shown/')
    assert_saved_address(root, url + '/daily', title='Daily article')
    navigate('/hang')
    expect('waiting/hang')
    xdo('key', 'Escape')
    expect('stopped/hang')
    xdo('key', 'F5')
    expect('request/daily')
    original = int(expect('shown/'))
    print('Back, Forward, Escape cancellation and F5 reload of last committed page passed')

    for key, zoom in [('ctrl+shift+equal', 110), ('ctrl+minus', 100), ('ctrl+minus', 90), ('ctrl+0', 100)]:
        xdo('key', key)
        width = int(expect('width/'))
        assert abs(width * zoom / 100 - original) <= 2, (key, zoom, width, original)
        saved_setting('zoom', zoom)
    xdo('key', 'ctrl+f')
    assert int(expect('width/')) < original
    xdo('sleep', '0.5', 'type', 'quartz')
    expect('visible/quartz')
    xdo('key', 'Escape')
    assert int(expect('width/')) == original
    print('Page zoom changed the viewport and persisted; Find revealed offscreen text')

    xdo('key', 'ctrl+d')
    assert int(expect('width/')) < original
    assert url not in (config / 'bookmarks.json').read_text(), 'Plaintext bookmark'
    xdo('key', 'Escape')
    assert int(expect('width/')) == original
    xdo('key', 'alt+Left')
    assert_saved_address(root, url + '/second')
    # History has a Clear history disclosure between search and its first result.
    for key, query, tabs, count in [('ctrl+h', 'first', 2, 2), ('ctrl+shift+o', 'daily', 1, 3)]:
        xdo('key', key, 'sleep', '0.3', 'type', query)
        xdo('key', '--delay', '60', *(['Tab'] * tabs), 'Return')
        assert_saved_address(root, url + '/' + query, tab_count=count)
    expect('request/daily')
    expect('shown/')
    print('Opened filtered History and encrypted Bookmarks results in new tabs')

    for key, page in [('ctrl+Tab', 'second'), ('ctrl+shift+Tab', 'daily'), ('ctrl+shift+Tab', 'first')]:
        xdo('key', key)
        expect('article/visible' if page == 'daily' else 'article/hidden')
        assert_saved_address(root, url + '/' + page, tab_count=3)
    # Closing the middle tab must reveal the existing article, not reload it.
    xdo('key', 'ctrl+w')
    expect('article/visible', reject='request/daily')
    assert_saved_address(root, url + '/daily', tab_count=2)
    xdo('key', 'ctrl+l', 'type', '--delay', '1', url + '/immediate-after-close')
    xdo('key', 'Return')
    expect('request/immediate-after-close')
    expect('paint/immediate-after-close')
    assert_saved_address(root, url + '/immediate-after-close', tab_count=2)
    xdo('key', 'ctrl+1')
    assert_saved_address(root, url + '/second', tab_count=2)
    print('Closing the middle tab restored the article; Enter navigated only the revealed tab')
    xdo('key', 'ctrl+comma', 'sleep', '0.3', 'type', 'memory saver')
    xdo('key', '--delay', '60', 'Return', 'space')
    saved_setting('memory_saver', True)
    xdo('key', 'Escape')
    print('Forward and reverse tab wrapping and Settings search/change passed')
 
 
def assert_x11_navigation(browser, root, url, events):
    def xdo(*args):
        return subprocess.check_output(["xdotool", *args], text=True, timeout=8).strip()

    def navigate(address):
        xdo("key", "ctrl+l", "sleep", "0.2", "key", "ctrl+a", "type", address)
        xdo("key", "Return")

    window = browser_window(browser)
    xdo("windowfocus", "--sync", window)
    def web_processes():
        return {proc for proc, name in linux_processes(browser) if name.startswith("WebKitWebProces")}

    # The page must stay separate from the toolbar. Opening Downloads should
    # resize the page without allocating another privileged WebKit process.
    initial = web_processes()
    assert len(initial) >= 2, f"missing separate content renderer: {initial}"
    xdo("key", "ctrl+j")
    assert_paint(events, "first")
    assert web_processes() == initial, "Downloads started a separate renderer"
    xdo("key", "Escape")
    assert_paint(events, "first")
    # Escape from a different panel used to swallow the first letter in Settings.
    xdo('key', 'ctrl+comma', 'sleep', '0.5', 'type', '--delay', '70', 'bahasa')
    xdo('key', 'ctrl+a', 'ctrl+c', 'sleep', '0.2')
    query = subprocess.check_output(['xclip', '-selection', 'clipboard', '-o'], text=True, timeout=5)
    assert query == 'bahasa', f'Settings lost input after Escape: {query!r}'
    xdo('key', 'Escape')
    print('Settings kept first keystroke after closing Downloads')
    def download(filename):
        navigate(url + "/attachment")
        target = root / "downloads" / filename
        # A cold WebKit network process may take longer than five seconds
        # before deciding the destination. Still require identical final bytes.
        started = time.monotonic()
        while time.monotonic() - started < 20:
            assert browser.poll() is None, f"browser exited while downloading {filename}"
            if target.is_file() and target.read_bytes() == Fixture.download:
                print(f"{filename}: complete after {time.monotonic() - started:.2f}s")
                break
            time.sleep(0.1)
        else:
            raise AssertionError(f"download did not save correct bytes: {filename}")

    download("check.txt")
    download("check (1).txt")
    # The same page must still reload; an attachment is not a navigation.
    while not events.empty():
        events.get_nowait()
    xdo("key", "ctrl+r")
    assert_paint(events, "first")
    assert_saved_address(root, url + "/first")
    print("Both attachments saved without replacing the page")

    # Bind without listening, then recover the same URL via Ctrl+R.
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture, bind_and_activate=False) as recovery:
        recovery.server_bind()
        recovery.events = events
        address = f"http://127.0.0.1:{recovery.server_port}/recovered"
        navigate(address)
        assert_saved_address(root, address, failed=True)
        recovery.server_activate()
        thread = threading.Thread(target=recovery.serve_forever, daemon=True)
        thread.start()
        try:
            xdo("key", "ctrl+r")
            assert_paint(events, "recovered")
            assert_saved_address(root, address)
        finally:
            recovery.shutdown()
            thread.join()
    print("Reload recovered the failed URL")

    # New Tab must be a real history entry. SPA URL changes must not need a new title.
    new_tab = "ruzt://newtab"
    navigate("about:blank")
    assert_saved_address(root, new_tab, title="New Tab")
    spa = url + "/spa"
    navigate(spa)
    assert_saved_address(root, spa, title="History fixture")

    def click(x, y):
        xdo("mousemove", "--window", window, str(x), str(y), "click", "1")

    click(278, 82)
    assert_saved_address(root, spa + "/detail#section", title="History fixture")
    click(116, 27)
    assert_saved_address(root, spa, title="History fixture")
    click(116, 27)
    assert_saved_address(root, new_tab, title="New Tab")
    click(144, 27)
    assert_saved_address(root, spa, title="History fixture")
    click(144, 27)
    assert_saved_address(root, spa + "/detail#section", title="History fixture")
    print("New Tab history and same-document Back/Forward verified")
    navigate(url + "/extensions")
    reports = set()
    deadline = time.monotonic() + 15
    while len(reports) < 3 and time.monotonic() < deadline:
        try:
            event = events.get(timeout=1)
        except queue.Empty:
            continue
        if event.startswith(("page/", "addon/")):
            reports.add(event)
    assert reports == {"page/isolated", "addon/alpha/alpha", "addon/beta/beta"}, reports
    print("Two content scripts have independent storage; page has no extension storage API")

    navigate(url.replace('127.0.0.1', 'localhost') + '/third-party-check')
    while True:
        event = events.get(timeout=15)
        assert event != 'request/normal.js/127.0.0.1', event
        if event.startswith('third-party/'):
            assert event == 'third-party/localhost', event
            break
    print('Cached third-party host blocked; same-site control loaded')
    navigate(url + '/filters')
    requests = []
    deadline = time.monotonic() + 15
    while (remaining := deadline - time.monotonic()) > 0:
        event = events.get(timeout=remaining)
        if event.startswith('request/'):
            requests.append(event)
        if event.startswith('filter/'):
            assert event == 'filter/127.0.0.1-localhost/true/true', (event, requests)
            break
    else:
        raise AssertionError('no filter result')
    # WebKit can fetch an allowed script twice during speculative parsing.
    # Check exact origins above and reject even a single blocked network hit.
    assert set(requests) == {'request/normal.js/localhost', 'request/pagead/js/adsbygoogle.js/127.0.0.1'}, requests
    print('Third-party ad blocked before network; first-party and normal scripts loaded; late ad hidden')

    existing = web_processes()
    def networks():
        return {proc for proc, name in linux_processes(browser) if name.startswith('WebKitNetwork')}
    initial_networks = networks()
    # Ctrl+L when the new tab already owns keyboard focus must not reselect
    # a prefix in the middle of subsequent keystrokes.
    xdo("key", "ctrl+t")
    for _ in range(80):
        data = json.loads(next(root.glob("**/session.json")).read_text(encoding="utf-8"))
        if len(data["tabs"]) == 2 and data["tabs"][-1]["url"] == new_tab:
            break
        time.sleep(0.1)
    else:
        raise AssertionError("new tab not saved")
    xdo("key", "ctrl+l", "type", "--delay", "20", url + "/second")
    xdo("key", "Return")
    assert_paint(events, "second")
    opened = web_processes() - existing
    assert opened, "new tab renderer not found"
    assert networks() == initial_networks and initial_networks, 'unexpected network process per tab'
    download('check (2).txt')
    assert_saved_address(root, url + '/second', tab_count=2)
    assert len(list((root / 'downloads').iterdir())) == 3, 'duplicate download callbacks'
    xdo("key", "ctrl+w")
    assert_saved_address(root, url + "/filters")
    deadline = time.monotonic() + 10
    while opened & web_processes():
        assert time.monotonic() < deadline, f"closed tab kept WebKit renderer alive: {opened}"
        time.sleep(0.2)
    print("New tab kept the complete address during immediate typing")

    xdo('key', 'ctrl+shift+t')
    assert_paint(events, 'second')
    assert_saved_address(root, url + '/second', tab_count=2)
    xdo('key', 'ctrl+d')
    bookmarks = root / 'config' / 'ruzt' / 'bookmarks.json'
    deadline = time.monotonic() + 8
    while not bookmarks.exists():
        assert time.monotonic() < deadline, 'Bookmark was not saved'
        time.sleep(0.1)
    assert url not in bookmarks.read_text(), 'Bookmark stored in plaintext'
    xdo('key', 'Escape', 'sleep', '0.3', 'key', 'ctrl+w')
    assert_saved_address(root, url + '/filters')
    print('Reopened the last closed URL and saved an encrypted bookmark')

    # Empty background New Tabs should not each retain a WebKit process.
    # A draft and a New Tab with Forward history must survive the same switch.
    def wait_for_views(count):
        deadline = time.monotonic() + 12
        while len(web_processes()) != count:
            assert browser.poll() is None and time.monotonic() < deadline, (count, web_processes())
            time.sleep(0.1)

    for _ in range(3):
        xdo('key', 'ctrl+t', 'sleep', '0.7')
    xdo('key', 'ctrl+1')
    wait_for_views(len(existing))
    xdo('key', 'ctrl+4')
    xdo('sleep', '0.6')
    assert web_processes() == existing, 'local New Tab started a site process'
    navigate(url + '/second')
    assert_paint(events, 'second')
    click(116, 27)
    for _ in range(80):
        saved = json.loads(next(root.glob('**/session.json')).read_text(encoding='utf-8'))
        if saved['tabs'][-1]['url'] == new_tab:
            break
        time.sleep(0.1)
    else:
        raise AssertionError('New Tab missing from history after restore')
    xdo('key', 'ctrl+1', 'sleep', '0.6', 'key', 'ctrl+4', 'sleep', '0.4')
    click(144, 27)
    assert_paint(events, 'second')
    xdo('key', 'ctrl+w', 'sleep', '1')
    click(633, 380)
    xdo('type', url + '/draft')
    xdo('key', 'ctrl+1', 'sleep', '0.7', 'key', 'ctrl+3', 'sleep', '0.5')
    click(633, 380)
    xdo('key', 'Return')
    assert_paint(events, 'draft')
    xdo('key', 'ctrl+w', 'sleep', '0.6', 'key', 'ctrl+w')
    assert_saved_address(root, url + '/filters')
    wait_for_views(len(existing))
    print('Empty New Tabs released; draft, Forward history and lazy restoration intact')

    def isolation(page, expected):
        if page != 'popup':
            navigate(url + '/isolation-' + page)
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            try:
                event = events.get(timeout=1)
            except queue.Empty:
                continue
            if event.startswith('scope/'):
                assert event == f'scope/{page}/{expected}', event
                return
        raise AssertionError(f'No storage report from {page}')

    isolation('regular', 'empty/false/active')
    xdo('key', 'ctrl+shift+n', 'sleep', '0.8')
    isolation('private', 'empty/false/none')
    click(278, 82)
    isolation('popup', 'empty/false/none')
    assert_saved_address(root, url + '/isolation-regular')
    xdo('key', 'ctrl+w', 'sleep', '0.4', 'key', 'ctrl+w', 'sleep', '0.4')
    wait_for_views(len(existing))
    isolation('return', 'regular/true/none')
    print('Private tab and popup isolated from normal storage, extensions and restore; CSS exclusions verified')

    navigate(url + '/long-page')
    assert_paint(events, 'long-page')
    xdo('key', 'ctrl+m')
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        images = list((root / 'downloads').glob('Ruzt-*.png'))
        if images:
            png = images[0].read_bytes()
            if png.endswith(b'IEND\xaeB`\x82'):
                assert png.startswith(b'\x89PNG\r\n\x1a\n')
                assert int.from_bytes(png[20:24], 'big') == 2400
                assert images[0].stat().st_mode & 0o077 == 0
                print('Full-page PNG includes the bottom of a 2400px document')
                break
        time.sleep(0.1)
    else:
        raise AssertionError('No complete full-page PNG')


@contextlib.contextmanager
def smoke_profile():
    profile = tempfile.TemporaryDirectory(prefix="ruzt-desktop-smoke-")
    try:
        yield profile.name
    finally:
        # WebView2 can hold its LevelDB files briefly after taskkill returns.
        deadline = time.monotonic() + 10
        while True:
            try:
                profile.cleanup()
                break
            except PermissionError as error:
                if getattr(error, "winerror", None) != 32 or time.monotonic() >= deadline:
                    raise
                time.sleep(0.2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("browser", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--x11-navigation", action="store_true")
    mode.add_argument("--history-memory", action="store_true")
    mode.add_argument("--tab-memory", action="store_true")
    mode.add_argument('--idle-tabs', choices=['baseline', 'e549583', 'verify'])
    mode.add_argument('--daily-startup', action='store_true')
    mode.add_argument('--daily-features', action='store_true', help='Linux/X11 daily keyboard workflows')
    mode.add_argument("--workspace-memory", action="store_true")
    mode.add_argument("--endurance", nargs="?", type=int, const=1, choices=(1, 24, 72),
                      help="Linux/X11 soak hours including initial idle, followed by five minutes recovery")
    mode.add_argument("--media", action="store_true")
    mode.add_argument("--restore", action="store_true")
    mode.add_argument("--private", action="store_true")
    mode.add_argument("--youtube", action="store_true")
    args = parser.parse_args()
    exe = args.browser.resolve(strict=True)
    if args.workspace_memory:
        return measure_workspace(exe)
    if args.daily_startup:
        return daily_startup(exe)
    if args.tab_memory or args.idle_tabs:
        return measure_tabs(exe, args.idle_tabs is not None, args.idle_tabs == 'verify', previous=args.idle_tabs == 'e549583')
    if args.history_memory:
        return compare_history_cache(exe)
    with smoke_profile() as folder, web_fixture() as (url, events):
        root = Path(folder)
        start = url + ("/media" if args.media else "/redirect")
        if args.youtube:
            start = url + "/youtube-probe" if os.name == "nt" else YOUTUBE_URL
            install_youtube_probe(root, start)
        env = profile_env(root, start)
        if args.x11_navigation or args.daily_features:
            config = root / 'config' / 'ruzt'
            config.mkdir()
            (config / 'adblock-cache.json').write_text(json.dumps({
                'version': 4, 'fetched_at': int(time.time()), 'hosts': ['127.0.0.1'],
                'cosmetic_global': ['.ad-banner', '[', '.sponsor', 'body > .paid'], 'cosmetic_by_host': {},
            }))
        if args.x11_navigation:
            css = root / 'extensions' / 'styles'
            css.mkdir(parents=True)
            (css / 'manifest.json').write_text(json.dumps({
                'name': 'Styles', 'version': '1.0', 'manifest_version': 3,
                'content_scripts': [{'matches': [url + '/isolation-*'], 'exclude_matches': [url + '/isolation-return'], 'css': ['style.css']}],
            }))
            (css / 'style.css').write_text('body { --probe: active; }')
            for name in ("alpha", "beta"):
                directory = root / "extensions" / name
                directory.mkdir(parents=True)
                (directory / "manifest.json").write_text(json.dumps({
                    "manifest_version": 3, "name": name, "version": "1.0",
                    "content_scripts": [{"matches": [url + "/extensions"], "js": ["probe.js"]}],
                }))
                (directory / "probe.js").write_text('''(async () => {
                    const id = chrome.runtime.id;
                    await chrome.storage.local.set({owner: id});
                    const {owner} = await chrome.storage.local.get("owner");
                    await chrome.storage.session.set({owner: id});
                    const session = await new Promise(resolve => chrome.storage.session.get('owner', resolve));
                    const [active] = await chrome.tabs.query({active: true});
                    const tab = await chrome.tabs.get(active.id);
                    await chrome.storage.session.remove('owner');
                    const cleared = await chrome.storage.session.get({owner: 'empty'});
                    if (session.owner === owner && cleared.owner === 'empty' && tab.active && tab.id === active.id)
                        fetch(`/probe/addon/${id}/${owner}`);
                })();''')
        launch = exe
        if os.name == "nt":
            # An upgrade must discard the old global block of the fixture host.
            config = root / "config" / "Ruzt"
            config.mkdir()
            (config / "adblock-cache.json").write_text(json.dumps({
                "fetched_at": int(time.time()), "hosts": ["127.0.0.1"],
                "cosmetic_global": [], "cosmetic_by_host": {},
            }), encoding="utf-8")
            # WebView2's default tab profile is stored beside the executable.
            launch = shutil.copyfile(exe, root / exe.name)
        if args.restore:
            env.pop("RUZT_START_URL")
            fixture = restore_fixture(root, url)
        with (root / "browser.log").open("w+") as log:
            command = [launch, '--private'] if args.private else [launch]
            browser = subprocess.Popen(command, cwd=root, env=env, stdout=log, stderr=log)
            try:
                if args.private:
                    assert_paint(events, 'first')
                    for path in root.rglob('session.json'):
                        assert not json.loads(path.read_text(encoding='utf-8'))['tabs'], 'private startup leaked to session'
                    print('Private launch rendered redirect without restoring a private address')
                elif args.restore:
                    assert_navigation_cycle(events)
                    assert_workspace_restored(fixture, url)
                elif args.media:
                    assert_media(events)
                elif args.youtube:
                    assert_youtube_session(browser, root)
                else:
                    assert_paint(events, "first")
                    assert_saved_address(root, url + "/first")
                    if args.x11_navigation:
                        assert_x11_navigation(browser, root, url, events)
                    elif args.daily_features:
                        assert_daily_features(browser, root, url, events)
                    elif args.endurance:
                        assert_endurance(browser, root, url, events, args.endurance)
                if not args.youtube:
                    report_native_memory(browser)
                assert browser.poll() is None, f"browser exited: {browser.returncode}"
            except (AssertionError, subprocess.SubprocessError):
                print(f"Browser exit status: {browser.poll()}")
                log.seek(0)
                print(log.read())
                for name in ("ruzt.log", "session.json"):
                    for path in root.glob(f"**/{name}"):
                        print(f"{path.relative_to(root)}:\n{path.read_text(encoding='utf-8')}")
                raise
            finally:
                if browser.poll() is None:
                    if os.name == "nt":
                        subprocess.run(["taskkill", "/PID", str(browser.pid), "/T", "/F"], check=False, capture_output=True)
                    else:
                        browser.terminate()
                    try:
                        browser.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        browser.kill()
                        browser.wait()


if __name__ == "__main__":
    main()
