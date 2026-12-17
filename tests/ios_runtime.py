#!/usr/bin/env python3
"""Compile and run the Ruzt iOS shell on a disposable iPhone simulator."""

import argparse
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import tempfile

from desktop_runtime import YOUTUBE_PROBE, YOUTUBE_URL, assert_media, assert_navigation_cycle, assert_paint, assert_youtube_report, web_fixture


def simctl(*args, **kwargs):
    return subprocess.check_output(["xcrun", "simctl", *args], text=True, **kwargs).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--youtube", action="store_true")
    args = parser.parse_args()
    source = Path(__file__).resolve().parents[1] / "apps" / "ios"
    sdk = ["xcrun", "--sdk", "iphonesimulator"]
    sdk_version = subprocess.check_output([*sdk, "--show-sdk-version"], text=True).strip()
    # CoreSimulator can start cold on a freshly provisioned macOS runner.
    runtime = next(
        item for item in json.loads(simctl("list", "runtimes", "-j", timeout=90))["runtimes"]
        if item["isAvailable"] and item["identifier"].startswith("com.apple.CoreSimulator.SimRuntime.iOS-")
        and item["version"].split(".")[:2] == sdk_version.split(".")[:2]
    )
    device = next(item for item in runtime["supportedDeviceTypes"] if item["productFamily"] == "iPhone")
    arch = platform.machine()
    print(f"macOS {platform.mac_ver()[0]} {arch}, {runtime['name']}, {device['name']}")

    with tempfile.TemporaryDirectory(prefix="ruzt-ios-smoke-") as folder, web_fixture(report_start=True) as (url, events):
        app = Path(folder) / "RuztBrowser.app"
        app.mkdir()
        info = plistlib.loads((source / "Info.plist").read_bytes())
        info.update({
            "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
            "DTPlatformName": "iphonesimulator",
            "MinimumOSVersion": "17.0",
            "UIDeviceFamily": [1, 2],
            "UILaunchScreen": {},
            # Permit only local networking for the plain HTTP test fixture.
            "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
        })
        (app / "Info.plist").write_bytes(plistlib.dumps(info))
        sdk_path = subprocess.check_output([*sdk, "--show-sdk-path"], text=True).strip()
        inputs = [str(source / "RuztBrowserApp.swift")]
        if args.youtube:
            shutil.copyfile(YOUTUBE_PROBE, app / YOUTUBE_PROBE.name)
            inputs += ["-D", "RUZT_YOUTUBE_SMOKE", str(Path(__file__).with_name("ios_youtube_probe.swift"))]
        subprocess.run([
            *sdk, "swiftc", "-sdk", sdk_path,
            "-target", f"{arch}-apple-ios17.0-simulator", "-parse-as-library",
            *inputs, "-o", str(app / info["CFBundleExecutable"]),
        ], check=True, timeout=120)
        subprocess.run(["codesign", "--sign", "-", str(app)], check=True, timeout=30)
        udid = simctl("create", "Ruzt smoke", device["identifier"], runtime["identifier"], timeout=30)
        bundle = info["CFBundleIdentifier"]
        try:
            subprocess.run(["xcrun", "simctl", "bootstatus", udid, "-b"], check=True, timeout=240)
            print("Installing on booted simulator")
            simctl("install", udid, str(app), timeout=240)
            pages = [(url + "/first", lambda events: assert_paint(events, "first")),
                     (url + "/cycle-1", assert_navigation_cycle), (url + "/media", assert_media)]
            def check_storage(expected):
                event = events.get(timeout=30)
                assert event == 'scope/' + expected, event
                print('WKWebView storage:', event)

            pages.extend([
                (url + '/isolation-regular', lambda _: check_storage('regular/empty/false/none')),
                (url + '/isolation-private', lambda _: check_storage('private/empty/false/none')),
                (url + '/isolation-private', lambda _: check_storage('private/empty/false/none')),
            ])
            if args.youtube:
                pages.append((YOUTUBE_URL, assert_youtube_report))
            for address, check in pages:
                env = os.environ | {
                    "SIMCTL_CHILD_RUZT_START_URL": address,
                    "SIMCTL_CHILD_RUZT_SMOKE_REPORT_URL": url + "/probe/youtube",
                }
                print(f"Launching Ruzt at {address}")
                # LaunchServices can still be slow after first boot. Keep
                # the actual page and playback deadlines separate.
                launch_args = ['--private'] if address.endswith('/isolation-private') else []
                print(simctl("launch", "--terminate-running-process", udid, bundle, *launch_args, env=env, timeout=180))
                # A new process launches for each case. Charge cold WebContent
                # startup separately, keeping the 20s render and frame deadlines.
                if address in (url + '/first', url + '/media'):
                    assert events.get(timeout=60) == address.rsplit('/', 1)[1] + '-request'
                check(events)
        finally:
            try:
                subprocess.run(["xcrun", "simctl", "shutdown", udid], check=False, timeout=60)
            finally:
                simctl("delete", udid, timeout=60)


if __name__ == "__main__":
    main()
