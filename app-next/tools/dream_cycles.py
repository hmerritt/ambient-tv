"""Exercise the real system DreamService on a disposable API 36 emulator."""
import argparse
from io import BytesIO
import re
import subprocess
import time
from PIL import Image, ImageChops

p = argparse.ArgumentParser()
p.add_argument("serial")
p.add_argument("--cycles", type=int, default=30)
args = p.parse_args()
if not re.fullmatch("emulator-[0-9]+", args.serial):
    p.error("Use a disposable emulator")
pkg = "com.hmerritt.ambient.tv.next"
base = "com.hmerritt.ambient.tv"
component = pkg + "/" + base + ".AmbientDreamService"

def adb(*args):
    return subprocess.check_output(["adb", "-s", globals()["args"].serial, *args], timeout=20)
def shell(cmd):
    return adb("shell", cmd).decode(errors="replace").strip()
def home():
    shell("input keyevent KEYCODE_HOME")
def status():
    pid = shell("pidof " + pkg + " || true")
    if not pid:
        return None, -1
    log = adb("logcat", "-d", "--pid=" + pid, "-s", "RustFrame:I", "AndroidRuntime:E").decode(errors="replace")
    assert "FATAL EXCEPTION" not in log
    values = re.findall(r"Decoders live=(\d+)", log)
    return pid, int(values[-1]) if values else -1
def wait(live):
    for _ in range(30):
        pid, count = status()
        if count == live:
            return pid
        time.sleep(.2)
    raise AssertionError(f"expected {live} live decoder(s), got {count}")
def frame():
    assert base + ".AmbientDreamService" in shell("dumpsys dreams")
    image = Image.open(BytesIO(adb("exec-out", "screencap", "-p"))).convert("RGB")
    w,h = image.size
    return image.crop((w//8, h//4, 7*w//8, 3*h//4))

assert shell("getprop ro.kernel.qemu") == "1"
assert shell("getprop ro.build.version.sdk") == "36"
settings = {k: shell("settings get secure " + k) for k in ("screensaver_components", "screensaver_enabled")}
try:
    shell("settings put secure screensaver_enabled 1")
    shell("settings put secure screensaver_components " + component)
    home()
    for i in range(args.cycles):
        mode = ["cold", "warm", "handoff"][i % 3]
        if mode == "cold":
            shell("am force-stop " + pkg)
        if mode == "handoff":
            shell(f"am start -W -n {pkg}/{base}.MainActivity")
            wait(1)
            home()
            wait(0)
        shell("service call dreams 1")
        pid = wait(1)
        time.sleep(3.6)
        first = frame()
        time.sleep(.55)
        diff = ImageChops.difference(first, frame())
        assert diff.getbbox() and max(hi for _,hi in diff.getextrema()) > 20, "frozen video"
        home()
        assert wait(0) == pid
        print(i+1, mode, pid, "motion OK, released", flush=True)
finally:
    home()
    for key,value in settings.items():
        shell("settings " + ("delete secure " + key if value == "null" else f"put secure {key} {value}"))
