"""Launch the configured Mac or iPhone app or run a synthetic playback scenario."""
import argparse
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
from socketserver import TCPServer
import subprocess
import tempfile
from threading import Thread


class LocalServer(ThreadingHTTPServer):
    def server_bind(self):
        # Avoid a reverse DNS lookup for loopback when working offline.
        TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address


def choose_phone(devices):
    phones = []
    for runtime, entries in devices.items():
        if ".SimRuntime.iOS-" not in runtime:
            continue
        version = tuple(map(int, runtime.split("iOS-")[-1].split("-")))
        for device in entries:
            if (version >= (16,) and device.get("isAvailable", True)
                    and ".iPhone-" in device.get("deviceTypeIdentifier", "")):
                phones.append((device["state"] == "Booted", version, device))
    if not phones:
        raise SystemExit("No iPhone simulator available. Install an iOS runtime in Xcode Settings > Components.")
    return max(phones, key=lambda entry: entry[:2])[2]


def run_mac(profile):
    demo = profile == "fixture"
    build = Path("build/Demo" if demo else "build/Debug")
    print(f"Running on Mac with config/{profile}.json", flush=True)
    subprocess.run(["apple/mac.sh"], check=True, env=dict(
        os.environ, CONFIGURATION="Debug", AMBIENT_CONFIG=profile,
        AMBIENT_DEMO="1" if demo else "0", AMBIENT_BUILD_DIR=str(build),
    ))
    app = build / "Ambient TV.app"
    if not demo:
        return subprocess.call(["open", app])
    with tempfile.TemporaryDirectory(prefix="ambient-demo-") as home:
        return subprocess.call([app / "Contents/MacOS/Ambient TV"], env=dict(os.environ, HOME=home))


def run_phone(profile):
    devices = subprocess.check_output(["xcrun", "simctl", "list", "devices", "available", "-j"])
    phone = choose_phone(json.loads(devices)["devices"])
    udid = phone["udid"]
    print(f"Running on {phone['name']} with config/{profile}.json", flush=True)
    build = Path("build/Simulator")
    scheme = "Ambient TV iPhone"
    bundle = "com.hmerritt.ambient.tv.next"
    if profile == "fixture":
        bundle += ".demo"
    subprocess.run([
        "xcodebuild", "-project", "apple/AmbientTV.xcodeproj", "-scheme", scheme,
        "-configuration", "Debug", "-destination", f"platform=iOS Simulator,id={udid}",
        "-derivedDataPath", build, f"AMBIENT_CONFIG={profile}",
        f"PRODUCT_BUNDLE_IDENTIFIER={bundle}", "build",
    ], check=True)
    app = build / "Build/Products/Debug-iphonesimulator" / f"{scheme}.app"
    subprocess.run(["xcrun", "simctl", "bootstatus", udid, "-b"], check=True)
    subprocess.run(["xcrun", "simctl", "install", udid, app], check=True)
    developer = Path(os.environ.get("DEVELOPER_DIR") or
                     subprocess.check_output(["xcode-select", "-p"], text=True).strip())
    # Xcode 27 presents the booted device in Device Hub. Earlier Xcodes
    # ship a standalone Simulator inside Contents/Developer.
    hub = developer.parent / "Applications/DeviceHub.app"
    if hub.is_dir():
        subprocess.run(["open", "-a", hub, f"devices://manage/select?id={udid}"], check=True)
    else:
        subprocess.run(["open", developer / "Applications/Simulator.app",
                        "--args", "-CurrentDeviceUDID", udid], check=True)
    launch = ["xcrun", "simctl", "launch", "--terminate-running-process"]
    if profile == "fixture":
        # Keep the local server alive while the simulator app is running.
        launch.append("--console")
    return subprocess.call([*launch, udid, bundle])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--iphone", action="store_true")
    parser.add_argument("scenario", nargs="?", help="Explicit synthetic feed, e.g. mixed or clips")
    args = parser.parse_args()
    launch = run_phone if args.iphone else run_mac
    config = Path("config/local.json")
    if args.scenario is None and config.is_file():
        settings = json.loads(config.read_text(encoding="utf-8"))
        if settings.get("server") or settings.get("rss"):
            return launch("local")

    # Importing fixtures generates test media. A configured app needs neither
    # ffmpeg nor a server on the Mac.
    if not shutil.which("ffmpeg"):
        parser.error("Install ffmpeg with libx264 support to generate the demo media.")
    import fixtures
    if args.scenario and args.scenario not in fixtures.feeds:
        parser.error("Unknown scenario. Choose from " + ", ".join(fixtures.feeds))
    with LocalServer(("127.0.0.1", fixtures.port), fixtures.Handler) as server:
        server.scenario = args.scenario or "mixed"
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            return launch("fixture")
        finally:
            server.shutdown()


if __name__ == "__main__":
    raise SystemExit(main())
