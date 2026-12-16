#!/usr/bin/env python3
"""Drive Ruzt on an isolated Android emulator using the platform UI."""

import argparse
import re
import subprocess
import time
import xml.etree.ElementTree as ET

from desktop_runtime import NAVIGATIONS, YOUTUBE_URL, assert_media, assert_navigation_cycle, assert_paint, assert_youtube_cdp, web_fixture

PACKAGE = "com.ruzt.browser"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk")
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--youtube", action="store_true")
    args = parser.parse_args()

    def adb(*parts, stderr=None):
        return subprocess.check_output([args.adb, "-s", args.serial, *parts], text=True, timeout=25, stderr=stderr).strip()

    assert adb("shell", "getprop", "ro.kernel.qemu") == "1", "use a disposable emulator, not a phone"
    assert f"package:{PACKAGE}" not in adb("shell", "pm", "list", "packages", PACKAGE).splitlines(), "Ruzt already installed on this emulator"

    def nodes():
        path = "/data/local/tmp/ruzt-smoke.xml"
        # During cold start uiautomator can exit 0 without producing a tree.
        # Never read a stale dump while find() is waiting for the first frame.
        status = adb("shell", "uiautomator", "dump", path, stderr=subprocess.STDOUT)
        if "null root node" in status:
            return []
        if path not in status:
            raise AssertionError(f"UI dump failed: {status}")
        return list(ET.fromstring(adb("shell", "cat", path)).iter("node"))

    def find(text=None, klass=None):
        deadline = time.monotonic() + 22
        while time.monotonic() < deadline:
            for node in nodes():
                if klass and node.get("class") != klass:
                    continue
                if text is None or node.get("text", "").strip() == text or node.get("content-desc") == text:
                    return node
        raise AssertionError(f"UI item not visible: {text or klass}; visible: {[n.get('text') for n in nodes() if n.get('text')]}")

    def tap(node):
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", node.get("bounds")))
        adb("shell", "input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))

    def check_theme(mode, address):
        adb('shell', 'cmd', 'uimode', 'night', mode)
        node = find(address, 'android.widget.EditText')
        # Sample a blank strip of the Back control rather than site content.
        back = find('Back')
        left, top, right, bottom = map(int, re.findall(r'\d+', back.get('bounds')))
        x, y = left + (right-left)//6, top + (bottom-top)//4
        pixels = subprocess.check_output([args.adb, '-s', args.serial, 'exec-out', 'screencap'], timeout=15)
        width, height, fmt = (int.from_bytes(pixels[i:i+4], 'little') for i in (0, 4, 8))
        assert fmt in (1, 2) and len(pixels) == 16 + width * height * 4, (width, height, fmt, len(pixels))
        offset = 16 + (y*width+x)*4
        rgb = tuple(pixels[offset:offset+3])
        assert (max(rgb) < 80 if mode == 'yes' else min(rgb) > 190), (mode, rgb, node.get('bounds'))
        print('Android night mode', mode, 'toolbar RGB', rgb)

    def navigate(address):
        tap(find(klass="android.widget.EditText"))
        adb("shell", "input", "keycombination", "113", "29")  # Ctrl+A
        adb("shell", "input", "text", address)
        tap(find("→"))

    with web_fixture() as (url, events):
        port = url.rsplit(":", 1)[-1]
        adb("reverse", f"tcp:{port}", f"tcp:{port}")
        try:
            print(adb("install", args.apk))
            print(adb("shell", "am", "start", "-W", "-n", PACKAGE + "/.MainActivity"))
            first = url + "/first"
            navigate(url + "/redirect")
            assert_paint(events, "first")
            find(first, "android.widget.EditText")
            tap(find("Same-tab link"))
            assert_paint(events, "second")
            find(url + "/second", "android.widget.EditText")
            check_theme('yes', url + '/second')
            check_theme('no', url + '/second')
            tap(find("‹"))
            assert_paint(events, "first")
            find(first, "android.widget.EditText")
            tap(find("Settings"))
            tap(find("Text size · 100%"))
            tap(find("125%"))
            tap(find("Settings"))
            find("Text size · 125%")
            tap(find("Default search engine"))
            tap(find("DuckDuckGo"))
            tap(find("New tab"))
            find("https://duckduckgo.com/", "android.widget.EditText")
            navigate(url + "/second")
            assert_paint(events, "second")
            strip = find(klass="android.widget.HorizontalScrollView")
            x1, y1, x2, y2 = map(int, re.findall(r"\d+", strip.get("bounds")))
            y = str((y1 + y2) // 2)
            adb("shell", "input", "swipe", str(x1 + 10), y, str(x2 - 10), y, "300")
            tap(find("First — Ruzt runtime", "android.widget.TextView"))
            find(first, "android.widget.EditText")
            tap(find("›"))
            assert_paint(events, "second")
            find(url + "/second", "android.widget.EditText")
            pid = adb("shell", "pidof", PACKAGE)
            assert pid, "browser exited"
            lines = adb("logcat", "-d", "--pid", pid, "-s", "Ruzt:I")
            assert "nativeLoaded=true" in lines, lines
            print("Android redirect, page link, Back/Forward, add/switch tab, renderer and JNI verified")
            navigate(url + "/cycle-1")
            assert_navigation_cycle(events)
            find(url + f"/cycle-{NAVIGATIONS}", "android.widget.EditText")
            navigate(url + "/media")
            assert_media(events)
            if args.youtube:
                navigate(YOUTUBE_URL)
                find("Me at the zoo - YouTube", "android.webkit.WebView")
                debug_port = adb("forward", "tcp:0", f"localabstract:webview_devtools_remote_{pid}")
                try:
                    assert_youtube_cdp(int(debug_port))
                finally:
                    adb("forward", "--remove", f"tcp:{debug_port}")
            assert adb("shell", "pidof", PACKAGE) == pid, "browser restarted during playback"
            budget = int(re.search(r'maxBackground=(\d+)', lines).group(1))
            # Tab 2 is least recently used after switching back to tab 1.
            for _ in range(budget):
                tap(find("New tab"))
            logs = adb("logcat", "-d", "--pid", pid, "-s", "Ruzt:I")
            assert 'reclaimed tab 2 ' in logs, logs
            for _ in range(budget + 1):
                adb("shell", "input", "swipe", str(x1 + 10), y, str(x2 - 10), y, "300")
            tap(find("Second — Ruzt runtime", "android.widget.TextView"))
            assert_paint(events, 'second')
            find(url + '/second', 'android.widget.EditText')
            print('Android reclaimed and restored the least recently used tab')
            # Recreate the Activity through a real system configuration change.
            scale = adb('shell', 'settings', 'get', 'system', 'font_scale')
            try:
                adb('shell', 'settings', 'put', 'system', 'font_scale', '1.15' if scale != '1.15' else '1.0')
                assert_paint(events, 'second')
                find(url + '/second', 'android.widget.EditText')
                tap(find('Settings'))
                find('Text size · 125%')
                adb('shell', 'input', 'keyevent', '4')
                print('Android restored active page and text size after Activity recreation')
            finally:
                if scale == 'null':
                    adb('shell', 'settings', 'delete', 'system', 'font_scale')
                else:
                    adb('shell', 'settings', 'put', 'system', 'font_scale', scale)
        except Exception:
            print([(n.get("class"), n.get("text")) for n in nodes() if n.get("text")])
            print(adb("logcat", "-d", "-s", "Ruzt:I"))
            raise
        finally:
            adb("reverse", "--remove", f"tcp:{port}")
            adb("shell", "am", "force-stop", PACKAGE)
            adb("uninstall", PACKAGE)


if __name__ == "__main__":
    main()
