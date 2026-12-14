#!/usr/bin/env python3
"""Compile and run the Ruzt iOS shell on a disposable iPhone simulator."""

import argparse
import json
import os
from pathlib import Path
import platform
import plistlib
import subprocess
import tempfile

from desktop_runtime import assert_media, assert_paint, assert_youtube, web_fixture


def simctl(*args, **kwargs):
    return subprocess.check_output(["xcrun", "simctl", *args], text=True, **kwargs).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--youtube", action="store_true")
    args = parser.parse_args()
    source = Path(__file__).resolve().parents[1] / "apps" / "ios"
    runtime = max(
        (item for item in json.loads(simctl("list", "runtimes", "-j", timeout=30))["runtimes"]
         if item["isAvailable"] and item["identifier"].startswith("com.apple.CoreSimulator.SimRuntime.iOS-")),
        key=lambda item: tuple(map(int, item["version"].split("."))),
    )
    device = next(item for item in runtime["supportedDeviceTypes"] if item["productFamily"] == "iPhone")
    arch = platform.machine()
    print(f"macOS {platform.mac_ver()[0]} {arch}, {runtime['name']}, {device['name']}")

    with tempfile.TemporaryDirectory(prefix="ruzt-ios-smoke-") as folder, web_fixture() as (url, events):
        app = Path(folder) / "RuztBrowser.app"
        app.mkdir()
        info = plistlib.loads((source / "Info.plist").read_bytes())
        info.update({
            "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
            "MinimumOSVersion": "17.0",
            # Permit only local networking for the plain HTTP test fixture.
            "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
        })
        (app / "Info.plist").write_bytes(plistlib.dumps(info))
        sdk = subprocess.check_output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"], text=True).strip()
        subprocess.run([
            "xcrun", "--sdk", "iphonesimulator", "swiftc", "-sdk", sdk,
            "-target", f"{arch}-apple-ios17.0-simulator", "-parse-as-library",
            str(source / "RuztBrowserApp.swift"), "-o", str(app / info["CFBundleExecutable"]),
        ], check=True, timeout=120)
        subprocess.run(["codesign", "--sign", "-", str(app)], check=True, timeout=30)
        udid = simctl("create", "Ruzt smoke", device["identifier"], runtime["identifier"], timeout=30)
        bundle = info["CFBundleIdentifier"]
        try:
            simctl("bootstatus", udid, "-b", timeout=240)
            simctl("install", udid, str(app), timeout=60)
            pages = [("first", lambda events: assert_paint(events, "first")), ("media", assert_media)]
            if args.youtube:
                pages.append(("youtube", assert_youtube))
            for page, check in pages:
                env = os.environ | {"SIMCTL_CHILD_RUZT_START_URL": f"{url}/{page}"}
                print(simctl("launch", udid, bundle, env=env, timeout=30))
                check(events)
                simctl("terminate", udid, bundle, timeout=20)
        finally:
            subprocess.run(["xcrun", "simctl", "shutdown", udid], check=False, timeout=30)
            simctl("delete", udid, timeout=30)


if __name__ == "__main__":
    main()
