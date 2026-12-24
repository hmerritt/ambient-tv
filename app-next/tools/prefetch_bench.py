"""Compare two disposable benchmark packages across process death on an emulator.

Both builds must use config/benchmark.json. Each pair uses a fresh two-item
playlist. The second URL is never requested by the baseline during priming.
"""
import argparse
from io import BytesIO
import json
from math import ceil
from pathlib import Path
import re
from statistics import median
import subprocess
import threading
import time
from uuid import uuid4

from PIL import Image
import fixtures
from compare import has_color

BASE = "com.hmerritt.ambient.tv"
PACKAGES = {"before": BASE + ".benchmark", "after": BASE + ".gpucompare"}


def adb(*cmd):
    return subprocess.check_output(["adb", "-s", args.serial, *cmd], timeout=30)


def shell(command):
    return adb("shell", command).decode(errors="replace").strip()


def logs():
    return adb("logcat", "-d", "-v", "epoch", "-s", "RustFrame:I", "AmbientBench:I").decode(
        errors="replace"
    )


def launch(pkg):
    marker = uuid4().hex
    start = time.monotonic()
    result = shell(f"log -t AmbientBench {marker} && am start -W -n {pkg}/{BASE}.MainActivity")
    if "Status: ok" not in result or "TotalTime:" not in result:
        raise RuntimeError(result)
    return marker, start


def readiness(log, marker, kind):
    stamp = re.search(r"(?m)^\s*([\d.]+).*" + marker, log)
    ready = re.search(r"(?m)^\s*([\d.]+).*Ready " + kind, log.partition(marker)[2])
    if not stamp or not ready:
        raise RuntimeError("Missing launch or media marker")
    return round(1000 * (float(ready[1]) - float(stamp[1])))


def measure(server, variant, scenario):
    pkg = PACKAGES[variant]
    kind = scenario[:-1]
    server.scenario = scenario
    server.delay = 0
    if shell("pm clear " + pkg) != "Success":
        raise RuntimeError("Cannot reset fixture " + pkg)
    server.requests = []
    marker, start = launch(pkg)
    while time.monotonic() - start < 15:
        capture = logs()
        log = capture.partition(marker)[2]
        if f"Ready {kind}" in log and (variant == "before" or f"Prefetched {kind}" in log):
            break
        time.sleep(.15)
    else:
        raise RuntimeError("Prime failed: " + log[-1000:])
    initial_ms = readiness(capture, marker, kind)
    time.sleep(.6)
    shell("am force-stop " + pkg)
    time.sleep(.5)
    media = [(path, end - offset) for _, path, offset, end in server.requests if path != "/assets"]
    first = media[0][0]
    prepared = sum(size for path, size in media if path != first)
    if (variant == "after") != (0 < prepared <= 5 * 1024**2):
        raise RuntimeError(f"Unexpected prefetch: {media}")

    server.delay = args.delay_ms / 1000
    server.requests = []
    marker, start = launch(pkg)
    if pkg not in shell("dumpsys window | grep mCurrentFocus"):
        raise RuntimeError("Fixture lost focus")
    while time.monotonic() - start < 12:
        image = Image.open(BytesIO(adb("exec-out", "screencap", "-p"))).convert("RGB")
        if has_color(image):
            visible = round(1000 * (time.monotonic() - start))
            break
    else:
        raise RuntimeError("No visible media")
    time.sleep(.8)
    ready_ms = readiness(logs(), marker, kind)
    pss = re.search(r"TOTAL PSS:\s*(\d+)|TOTAL\s+(\d+)", shell("dumpsys meminfo " + pkg))
    if not pss:
        raise RuntimeError("Missing process memory reading")
    shell("am force-stop " + pkg)
    return dict(variant=variant, scenario=scenario, prefetched_bytes=prepared,
                empty_cache_ready_ms=initial_ms, ready_ms=ready_ms,
                visible_upper_ms=visible, pss_kib=int(pss[1] or pss[2]),
                requests=[(round((t - start) * 1000), path, off, end) for t, path, off, end in server.requests])


def summary(samples):
    result = {}
    for name in ("photos", "videos"):
        for variant in PACKAGES:
            group = [s for s in samples if s["scenario"] == name and s["variant"] == variant]
            if not group:
                continue
            row = {"n": len(group)}
            for metric in ("empty_cache_ready_ms", "ready_ms", "visible_upper_ms", "pss_kib", "prefetched_bytes"):
                values = sorted(s[metric] for s in group)
                row[metric] = dict(median=median(values), p95=values[ceil(len(values) * .95) - 1])
            result[name + "_" + variant] = row
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial")
    parser.add_argument("--pairs", type=int, default=5)
    parser.add_argument("--delay-ms", type=int, default=600)
    parser.add_argument("--out", type=Path, default=Path(".work/prefetch.json"))
    args = parser.parse_args()
    if not re.fullmatch(r"emulator-\d+", args.serial) or shell("getprop ro.kernel.qemu") != "1":
        parser.error("Use a disposable emulator. Test package data is cleared between pairs.")
    if args.pairs < 1 or args.delay_ms < 0 or fixtures.port != 8765:
        parser.error("Expected positive pairs, nonnegative delay and fixture port 8765")
    for package in PACKAGES.values():
        if not shell("pm path " + package).startswith("package:"):
            parser.error("Missing " + package)
    fixtures.startup_clip()
    samples = []
    with fixtures.ThreadingHTTPServer(("127.0.0.1", 0), fixtures.Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        adb("reverse", "--no-rebind", "tcp:8765", "tcp:" + str(server.server_port))
        try:
            for scenario in ("photos", "videos"):
                for i in range(args.pairs):
                    for variant in (PACKAGES if i % 2 == 0 else reversed(PACKAGES)):
                        sample = measure(server, variant, scenario)
                        samples.append(sample)
                        print(scenario, variant, sample["ready_ms"], sample["visible_upper_ms"], flush=True)
                        args.out.write_text(json.dumps(dict(delay_ms=args.delay_ms, samples=samples,
                                                           summary=summary(samples)), indent=2))
        finally:
            adb("reverse", "--remove", "tcp:8765")
            server.shutdown()
