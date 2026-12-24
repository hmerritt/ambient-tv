"""Run with the regression benchmark build on a disposable API 24 or 36 TV.

Resets only the .benchmark test package. Each emulator has its own local server.
"""
import argparse
from http.server import ThreadingHTTPServer
from io import BytesIO
import os
import re
import subprocess
import threading
import time
import xml.etree.ElementTree as ET

from PIL import Image, ImageChops

os.environ["AMBIENT_FIXTURE_PORT"] = "8766"
from fixtures import Handler, feeds

BASE = "com.hmerritt.ambient.tv"
PKG = BASE + ".benchmark"
ACTIVITY = PKG + "/" + BASE + ".MainActivity"


class RegressionHandler(Handler):
    offline = True

    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/photo/assets" and self.offline:
            return self.send_error(503)
        super().do_GET()


def run(serial):
    pid = None

    def adb(*args):
        return subprocess.check_output(["adb", "-s", serial, *args], timeout=25)

    def shell(*args):
        return adb("shell", *args).decode(errors="replace").strip()

    def wait_for(check, message, timeout=8):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if check():
                return
            time.sleep(0.5)
        raise AssertionError(message + "\n" + logs())

    def logs():
        if not pid:
            return ""
        return shell("logcat", "-d", "--pid=" + pid, "-s", "RustFrame:I", "AndroidRuntime:E")

    def start(workload=None):
        nonlocal pid
        shell("am", "force-stop", PKG)
        pid = None
        extras = ["--es", "workload", workload] if workload else []
        shell("am", "start", "-n", ACTIVITY, *extras)

        def started():
            nonlocal pid
            pid = shell(f"pidof {PKG} || true")
            return pid.isdigit()

        wait_for(started, "Benchmark process failed to start")

    def screen():
        image = Image.open(BytesIO(adb("exec-out", "screencap", "-p"))).convert("RGB")
        w, h = image.size
        return image.crop((w // 8, h // 4, 7 * w // 8, 3 * h // 4))

    def assert_motion():
        first = screen()
        time.sleep(.45)
        assert ImageChops.difference(first, screen()).getbbox(), "Video froze"

    def hierarchy():
        shell("uiautomator", "dump", "/sdcard/ambient-test.xml")
        return ET.fromstring(shell("cat", "/sdcard/ambient-test.xml"))

    def holds_screen():
        # API 24 logs WorkSource with the numeric UID alone.
        return any("SCREEN_BRIGHT_WAKE_LOCK" in line and
                   (PKG in line or re.search(rf"\b{uid}\b", line))
                   for line in shell("dumpsys", "power").splitlines())

    assert re.fullmatch(r"emulator-\d+", serial)
    assert shell("getprop", "ro.kernel.qemu") == "1"
    sdk = int(shell("getprop", "ro.build.version.sdk"))
    assert sdk in (24, 36)
    assert "android.hardware.type.television" in shell("pm", "list", "features")
    uid = re.search(r"\b(?:userId|appId)=(\d+)", shell("dumpsys", "package", PKG))[1]
    assert "tcp:8766 " not in adb("reverse", "--list").decode()
    feeds.update(dual=["clip.mp4", "bad.mp4"], freeze=["clip.mp4", "bad.mp4"],
                 mixed=["clip.mp4", "still.jpg?a", "still.jpg?b", "bad.mp4"])
    server = ThreadingHTTPServer(("127.0.0.1", 0), RegressionHandler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    adb("reverse", "--no-rebind", "tcp:8766", f"tcp:{server.server_port}")
    try:
        assert shell("pm", "clear", PKG) == "Success"
        start()
        wait_for(lambda: "GrantPermissionsActivity" in shell("dumpsys", "window"),
                 "Use -PambientConfig=regression on a fresh emulator")
        time.sleep(16)
        # Explicitly deny. The test needs a real focus change, never a location.
        dialog = hierarchy()
        deny = next(n for n in dialog.iter("node")
                    if n.get("resource-id", "").endswith("permission_deny_button")
                    or n.get("text") in ("Deny", "Don’t allow", "Don't allow"))
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", deny.get("bounds")))
        shell("input", "tap", str((x1+x2)//2), str((y1+y2)//2))
        wait_for(lambda: "Ready " in logs(), "Prompt consumed the media timeout", 3)
        assert "Load failed" not in logs()
        print("Long permission prompt OK", flush=True)

        def mixed_recovered():
            after_failure = logs().partition("Video unavailable")[2]
            return (after_failure.count("Ready video") >= 2
                    and after_failure.count("Ready photo") >= 2)

        wait_for(mixed_recovered, "Working video starved", 55)
        assert logs().count("Video unavailable") == 1, logs()
        assert "Retrying with one decoder" not in logs()
        assert any("Select once" in n.get("content-desc", "") for n in hierarchy().iter())
        print("Mixed feed, cooldown and accessible description OK", flush=True)

        for workload in ("dual", "freeze"):
            start(workload)
            wait_for(lambda: "Ready video" in logs(), "First video did not start")
            wait_for(lambda: "Video unavailable" in logs(), "Missing simulated failure")
            if workload == "freeze":
                wait_for(lambda: "Restored video playback" in logs(), "No decoder restart")
            else:
                assert "Held last video frame" not in logs()
            time.sleep(5.3)  # Cross the next automatic rotation.
            assert logs().count("Video unavailable") == 1, logs()
            assert "Retrying with one decoder" not in logs()
            assert_motion()
            assert not holds_screen(), "Autoplay blocked TV idle"
            shell("input", "keyevent", "3")
            wait_for(lambda: re.findall(r"Decoders live=(\d+)", logs())[-1:] == ["0"],
                     "Decoder leaked after Home")
            print(workload, "failure, continued motion and Home OK", flush=True)

        start("fade")
        wait_for(lambda: "Ready photo" in logs(), "First photo did not appear")
        time.sleep(1.3)
        assert not holds_screen()
        shell("input", "keyevent", "23", "23")
        wait_for(holds_screen, "Manually selected video did not keep TV awake", 3)
        assert "Ready video" in logs()
        wait_for(lambda: not holds_screen(), "Automatic rotation did not release the screen")
        assert "Ready photo" in logs().rsplit("Ready video", 1)[1]
        print("Remote skip and TV idle behavior OK", flush=True)

        start("photo")
        wait_for(lambda: "Load failed" in logs(), "Expected an offline launch")
        # The TV launcher may still be animating away, or Android may have
        # replaced the starting window. Wait for an actual app frame.
        wait_for(lambda: screen().getpixel((50, 50)) == (255, 255, 255),
                 "Fallback changed", 4)
        assert not holds_screen(), "Offline launcher blocked TV idle"
        RegressionHandler.offline = False
        wait_for(lambda: "Ready photo" in logs(), "Did not recover after 503")
        print("White offline fallback, wake lock and retry OK", flush=True)
    finally:
        shell("am", "force-stop", PKG)
        adb("reverse", "--remove", "tcp:8766")
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial")
    run(parser.parse_args().serial)
