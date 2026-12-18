#!/usr/bin/env python3
"""Compare Ruzt and Brave Origin under a private Xvfb and D-Bus session (Linux)."""

import argparse
import contextlib
import json
import os
from pathlib import Path
import queue
import re
import signal
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from desktop_runtime import linux_processes, profile_env


PAGE = b'''<!doctype html><title>Local fixture</title>
<h1>Local fixture</h1><canvas width="1920" height="1080" style="width:640px"></canvas>
<script>
const canvas = document.querySelector('canvas');
const ctx = canvas.getContext('2d');
ctx.fillStyle = '#369'; ctx.fillRect(0, 0, canvas.width, canvas.height);
for (let i = 0; i < 1000; i++) {
    const p = document.createElement('p'); p.textContent = `Line ${i}`; document.body.append(p);
}
onload = () => {
    let event = 'load', reported = false;
    function visible() {
        if (document.hidden) { reported = false; return; }
        requestAnimationFrame(() => requestAnimationFrame(() => {
            if (!reported && document.visibilityState === 'visible' && canvas.offsetWidth && canvas.offsetHeight) {
                fetch(`/probe${location.pathname}/${event}`);
                reported = true;
                event = 'resume';
            }
        }));
    }
    document.addEventListener('visibilitychange', visible);
    visible();
};
</script>'''


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        match = re.fullmatch(r'/probe/([123])/(load|resume)', self.path)
        if match:
            self.server.events.put((time.monotonic(), *match.groups()))
            self.send_response(204)
            self.end_headers()
        elif self.path in ('/1', '/2', '/3'):
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(PAGE)
        else:
            self.send_error(404)

    def log_message(self, *args):
        pass


def require_xvfb():
    display = re.fullmatch(r':(\d+)(?:\.\d+)?', os.getenv('DISPLAY', ''))
    if not display or not os.getenv('DBUS_SESSION_BUS_ADDRESS'):
        raise SystemExit('Run inside xvfb-run -a dbus-run-session -- ...')
    pid = int(Path(f'/tmp/.X{display[1]}-lock').read_text())
    if Path(f'/proc/{pid}/comm').read_text().strip() != 'Xvfb':
        raise SystemExit('Refusing keyboard input outside Xvfb')


def available_kib():
    with open('/proc/meminfo') as f:
        return next(int(line.split()[1]) for line in f if line.startswith('MemAvailable:'))


@contextlib.contextmanager
def launch(cmd, env, root):
    if available_kib() <= 3 * 1024**2:
        raise SystemExit('Need MemAvailable > 3 GiB before each launch')
    start = time.monotonic()
    browser = subprocess.Popen(cmd, cwd=root, env=env, start_new_session=True)

    def guard(*_):
        if available_kib() < 1536 * 1024:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(browser.pid, signal.SIGKILL)
            raise SystemExit('Stopped browser: MemAvailable < 1.5 GiB')

    try:
        signal.signal(signal.SIGALRM, guard)
        signal.setitimer(signal.ITIMER_REAL, 0.25, 0.25)
        yield browser, start
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        with contextlib.suppress(ProcessLookupError):
            os.killpg(browser.pid, signal.SIGTERM)
        with contextlib.suppress(subprocess.TimeoutExpired):
            browser.wait(timeout=3)
        with contextlib.suppress(ProcessLookupError):
            os.killpg(browser.pid, signal.SIGKILL)
        browser.wait(timeout=3)


def cpu(browser):
    # utime, stime and waited-for children: don't lose CPU when a helper exits.
    ticks = 0
    for proc, _ in linux_processes(browser):
        try:
            fields = (proc / 'stat').read_text().rsplit(')', 1)[1].split()
            ticks += sum(map(int, fields[11:15]))
        except (FileNotFoundError, ProcessLookupError):
            continue
    return ticks / os.sysconf('SC_CLK_TCK')


def memory(browser, label):
    time.sleep(2)
    processes = renderers = covered = pss = swap = 0
    for proc, name in linux_processes(browser):
        processes += 1
        try:
            args = (proc / 'cmdline').read_bytes()
            if not args:  # zombie
                processes -= 1
                continue
            renderers += name.startswith('WebKitWebProces') or b'--type=renderer' in args
            lines = (proc / 'smaps_rollup').read_text().splitlines()
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
        covered += 1
        for line in lines:
            if line.startswith('Pss:'):
                pss += int(line.split()[1])
            elif line.startswith('SwapPss:'):
                swap += int(line.split()[1])
    if browser.poll() is not None or not processes:
        raise RuntimeError('Browser exited before sampling')
    print(f'{label} settled_s=2 processes={processes} renderers={renderers} coverage={covered}/{processes}'
          f' PSS={pss/1024:.1f}MiB SwapPss={swap/1024:.1f}MiB'
          + (' PARTIAL' if covered != processes else ''), flush=True)


def xdo(*args):
    return subprocess.check_output(['xdotool', *args], text=True, timeout=10).strip()


def frame(events, browser, page, start, prior_cpu, opening=True):
    deadline = time.monotonic() + 20
    while browser.poll() is None and time.monotonic() < deadline:
        try:
            stamp, actual, event = events.get(timeout=0.25)
            break
        except queue.Empty:
            continue
    else:
        raise RuntimeError(f'No visible frame for /{page}; exit={browser.returncode}')
    if actual != str(page) or stamp < start or (opening and event != 'load'):
        raise RuntimeError(f'Expected visible /{page}, got /{actual} {event} at {stamp-start:.3f}s')
    action = ('startup' if page == 1 else 'enter') if opening else 'close'
    if not opening and event == 'load':
        event = 'reloaded'
    # Process exit and parent wait are not atomic across /proc reads.
    timing = f'{action} /{page} {event} visible_ms={(stamp-start)*1000:.1f}'
    if opening:
        total = cpu(browser)
        timing += f' cpu_s={total-prior_cpu:.2f} tree_cpu_s={total:.2f}'
    print(timing, flush=True)


def compare(exe, brave, url, events, tabs):
    print('Brave Origin' if brave else 'Ruzt', exe, url, flush=True)
    # Chromium singleton sockets must fit in sockaddr_un even with a long TMPDIR.
    with tempfile.TemporaryDirectory(prefix='ruzt-compare-', dir='/tmp') as folder:
        root = Path(folder)
        env = profile_env(root, url + '/1')
        for key in ('WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS'):
            env.pop(key, None)
        (root / 'runtime').mkdir(mode=0o700)
        env.update(GDK_BACKEND='x11', XDG_STATE_HOME=str(root / 'state'), TMPDIR=folder,
                   XDG_RUNTIME_DIR=str(root / 'runtime'), XDG_SESSION_TYPE='x11')
        # The local HTTP server does not forward requests or handle CONNECT.
        for key, value in [('http_proxy', url), ('https_proxy', url), ('all_proxy', url), ('no_proxy', '127.0.0.1')]:
            env[key] = env[key.upper()] = value
        cmd = [exe]
        if brave:
            cmd += [f'--user-data-dir={root}/profile', '--ozone-platform=x11', '--window-size=1100,700',
                    # Disposable, login-free profile: do not prompt for a desktop keyring.
                    '--password-store=basic', '--no-first-run', '--no-default-browser-check',
                    '--disable-background-networking',
                    '--disable-component-update', '--disable-sync', f'--proxy-server={url}',
                    url + '/1']
        else:
            # Fresh local cache keeps the weekly EasyList refresh out of the measurement.
            config = root / 'config/ruzt'
            config.mkdir()
            (config / 'adblock-cache.json').write_text(json.dumps({
                'version': 4, 'fetched_at': int(time.time()), 'hosts': [],
                'cosmetic_global': [], 'cosmetic_by_host': {},
            }))
        # Initialize both disposable profiles before timing a restart. Origin
        # 1.101.63 presents a Linux free-use choice even with --no-first-run.
        with launch(cmd, env, root) as (browser, start):
            if brave:
                dialog = xdo('search', '--sync', '--onlyvisible', '--all', '--pid', str(browser.pid),
                             '--name', '^Brave Origin$').splitlines()[0]
                geometry = xdo('getwindowgeometry', '--shell', dialog).splitlines()
                if 'WIDTH=540' not in geometry or 'HEIGHT=600' not in geometry:
                    raise RuntimeError('Unrecognized Brave Origin welcome dialog')
                xdo('sleep', '2', 'mousemove', '--window', dialog, '270', '506', 'click', '1')
            print('Profile setup (excluded)', flush=True)
            frame(events, browser, 1, start, 0)
            if brave:
                window = xdo('search', '--sync', '--onlyvisible', '--all', '--pid', str(browser.pid),
                             '--name', 'Local fixture').splitlines()[0]
                xdo('windowfocus', '--sync', window, 'key', 'ctrl+w')
                browser.wait(timeout=10)
        print('Measured restart', flush=True)
        with launch(cmd, env, root) as (browser, start):
            frame(events, browser, 1, start, 0)
            window = xdo('search', '--sync', '--onlyvisible', '--all', '--pid', str(browser.pid),
                         '--name', 'Ruzt Browser|Local fixture').splitlines()[0]
            xdo('windowfocus', '--sync', window)
            memory(browser, 'tabs=1')
            for page in range(2, tabs + 1):
                tab_cpu = cpu(browser)
                tab_start = time.monotonic()
                xdo('key', 'ctrl+t', 'sleep', '0.7', 'key', 'ctrl+l', 'sleep', '0.2',
                    'key', 'ctrl+a', 'type', '--delay', '4', f'{url}/{page}')
                prior = cpu(browser)
                start = time.monotonic()
                xdo('key', 'Return')
                frame(events, browser, page, start, prior)
                print(f'ctrl_t_to_enter_s={start-tab_start:.3f} cpu_s={prior-tab_cpu:.2f}', flush=True)
            memory(browser, f'tabs={tabs}')
            # Allow startup work to settle before measuring idle CPU.
            time.sleep(8)
            prior = cpu(browser)
            start = time.monotonic()
            time.sleep(5)
            used = cpu(browser) - prior
            elapsed = time.monotonic() - start
            print(f'idle_s={elapsed:.2f} cpu_s={used:.2f} cpu_pct_one_core={100*used/elapsed:.1f}', flush=True)
            for page in reversed(range(1, tabs)):
                start = time.monotonic()
                xdo('key', 'ctrl+w')
                frame(events, browser, page, start, None, opening=False)
            memory(browser, 'after_close tabs=1')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ruzt', type=Path)
    parser.add_argument('brave', type=Path, help='direct binary, e.g. /opt/brave.com/brave-origin/brave')
    parser.add_argument('--tabs', type=int, choices=(2, 3), default=2)
    args = parser.parse_args()
    require_xvfb()
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    with ThreadingHTTPServer(('127.0.0.1', 0), Fixture) as server:
        url = f'http://127.0.0.1:{server.server_port}'
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            for brave, path in enumerate((args.ruzt, args.brave)):
                server.events = queue.Queue()
                compare(path.resolve(strict=True), brave, url, server.events, args.tabs)
        finally:
            server.shutdown()
            thread.join()


if __name__ == '__main__':
    main()
