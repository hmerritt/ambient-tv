"""Compare cold launches of the original and Rust video fixtures on Android.

Use an explicit ADB serial, tools/fixtures.py in video mode and adb reverse.
Only the two fixture packages are stopped. Device logs are never cleared.
"""

import argparse
from io import BytesIO
import json
import math
from pathlib import Path
import re
import statistics
import subprocess
import time
import uuid

from PIL import Image

BASE = "com.hmerritt.ambient.tv"
APPS = {"old": BASE + ".reference", "new": BASE + ".benchmark"}
CATEGORIES = ("Java Heap", "Native Heap", "Code", "Stack", "Graphics", "Private Other", "System")


def memory_sample(dump):
    # The detailed table also has a Native Heap row. Only App Summary partitions PSS.
    summary = dump.partition("App Summary")[2]
    total = re.search(r"TOTAL PSS:\s*(\d+)", dump)
    if not total:
        raise ValueError("No TOTAL PSS in dumpsys meminfo")
    categories = {}
    for label in CATEGORIES:
        match = re.search(rf"^\s*{label}:\s*(\d+)", summary, re.MULTILINE)
        categories[label.lower().replace(" ", "_")] = int(match[1]) if match else None
    return {"pss_kib": int(total[1]), "memory_kib": categories}


def decoder_sample(logs, marker, pid):
    # The device writes a unique marker in the same shell as am start. Restrict
    # output events to this launch and PID, even if Android has reused the PID.
    start = decoded = released = None
    for line in logs.splitlines():
        match = re.match(r"^\s*(\d+\.\d+)\s+(\d+)\s+\d+\s+\w\s+(\w+)\s*:\s*(.*)", line)
        if not match:
            continue
        timestamp, process, tag, message = match.groups()
        if tag == "AmbientBench" and message.strip() == marker:
            start = float(timestamp)
            continue
        if start is None or process != pid:
            continue
        elapsed = round((float(timestamp) - start) * 1000)
        if (
            tag in ("RustFrame", "AmbientBench")
            and message == "First decoded video frame"
            and decoded is None
        ):
            decoded = elapsed
        if (
            tag == "MediaCodec"
            and released is None
            and "video-debug-dec" in message
            and "onReleaseOutputBuffer" in message
            and re.search(r"\brender:\s*1\b", message)
        ):
            released = elapsed
    if start is None:
        raise ValueError("Missing launch marker in device log")
    # Some vendors also log the later handoff to the surface. Never substitute
    # it for decoder output or infer decoder timing from the screenshot.
    return {"first_decoded_ms": decoded, "first_release_ms": released}


def summarize(samples):
    def stats(values):
        values = sorted(v for v in values if v is not None)
        if not values:
            return {"n": 0, "median": None, "p95": None}
        return {
            "n": len(values),
            "median": round(statistics.median(values), 3),
            "p95": round(values[math.ceil(0.95 * len(values)) - 1], 3),
        }

    result = {}
    for key in ("launch_ms", "first_decoded_ms", "first_release_ms", "visible_upper_ms"):
        result[key] = stats(s[key] for s in samples)
    result["present_ms"] = stats(t for s in samples for t in s["present_ms"])
    result["pss_mib"] = stats(s["pss_kib"] / 1024 for s in samples)
    for category in samples[0]["memory_kib"]:
        result[category + "_mib"] = stats(
            s["memory_kib"][category] / 1024
            for s in samples
            if s["memory_kib"][category] is not None
        )
    return result


def adb(*cmd):
    return subprocess.check_output(["adb", "-s", args.serial, *cmd], timeout=30)


def shell(cmd):
    return adb("shell", cmd).decode(errors="replace").strip()


def grab(package):
    if package not in shell("dumpsys window | grep 'mCurrentFocus=' || true"):
        raise RuntimeError("Fixture lost focus. Stopped without taking a screenshot.")
    return Image.open(BytesIO(adb("exec-out", "screencap", "-p"))).convert("RGB")


def has_color(image):
    rgb = image.resize((16, 9))
    return sum(max(pixel) - min(pixel) > 50 for pixel in rgb.getdata()) > 65


def frames(pkg):
    layers = shell("dumpsys SurfaceFlinger --list").splitlines()
    candidates = [s for s in layers if pkg in s and "MainActivity" in s and "'" not in s]
    for layer in candidates:
        clean = re.sub(r"^RequestedLayerState\{(.*?#\d+).*", r"\1", layer)
        rows = shell("dumpsys SurfaceFlinger --latency '" + clean + "'").splitlines()
        present = [int(t.split()[1]) for t in rows[1:] if re.fullmatch(r"\d+\s+\d+\s+\d+", t)]
        present = [t for t in present if 0 < t < 2**63 - 1]
        intervals = [(b - a) / 1e6 for a, b in zip(present, present[1:]) if 0 < b - a < 1e9]
        if len(intervals) > 5:
            return intervals
    return []


def run(which, index, out):
    pkg = APPS[which]
    activity = (pkg if which == "old" else BASE) + ".MainActivity"
    shell("am force-stop " + pkg)
    marker = uuid.uuid4().hex
    try:
        start = time.monotonic()
        launch = shell(f"log -t AmbientBench {marker} && am start -W -n {pkg}/{activity}")
        launched = time.monotonic()
        match = re.search(r"TotalTime:\s*(\d+)", launch)
        if (
            not match
            or not int(match[1])
            or "Status: ok" not in launch
            or ("LaunchState:" in launch and "LaunchState: COLD" not in launch)
        ):
            raise RuntimeError("Expected a cold launch with TotalTime\n" + launch)
        observed = None
        if args.poll_visible:
            while time.monotonic() - start < 10:
                if has_color(grab(pkg)):
                    observed = round(1000 * (time.monotonic() - start))
                    break
            if observed is None:
                raise RuntimeError("No color bars")

        # Leave the launch and initial decode undisturbed in the default run.
        time.sleep(max(0, launched + 7 - time.monotonic()))
        pid = shell("pidof " + pkg)
        if not pid.isdigit():
            raise RuntimeError("Expected one fixture process for " + pkg)
        memory = memory_sample(shell("dumpsys meminfo " + pid))
        timings = frames(pkg)
        logs = adb(
            "logcat",
            "-b",
            "main",
            "-d",
            "-v",
            "epoch",
            "-s",
            "AmbientBench:I",
            "RustFrame:I",
            "MediaCodec:I",
        ).decode(errors="replace")
        decoder = decoder_sample(logs, marker, pid)
        if decoder["first_decoded_ms"] is None:
            if which == "new":
                raise RuntimeError("Missing native decode marker. Rebuild the benchmark APK.")
            print(
                "Missing reference decode marker. Rebuild with tools/reference-decode.patch.",
                flush=True,
            )
        image = grab(pkg)
        if not has_color(image):
            raise RuntimeError("No settled color bars")
        if index == 0:
            image.save(out / (which + ".png"))
        return dict(
            app=which,
            iteration=index,
            launch_ms=int(match[1]),
            **decoder,
            visible_upper_ms=observed,
            **memory,
            present_ms=timings,
        )
    finally:
        shell("am force-stop " + pkg)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial")
    parser.add_argument("--pairs", type=int, default=5)
    parser.add_argument("--tag", default="video")
    parser.add_argument(
        "--poll-visible",
        action="store_true",
        help="Also time screenshot color detection, which may perturb startup",
    )
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error("Use a positive pair count")
    for pkg in APPS.values():
        if not shell("pm path " + pkg).startswith("package:"):
            parser.error("Missing fixture build " + pkg)
    out = Path(".work") / args.tag
    out.mkdir(exist_ok=True, parents=True)
    results = []
    for index in range(args.pairs):
        for which in ["old", "new"] if index % 2 == 0 else ["new", "old"]:
            time.sleep(0.85)  # Let the previous foreground transition finish.
            result = run(which, index, out)
            results.append(result)
            print({k: v for k, v in result.items() if k != "present_ms"}, flush=True)
            (out / "samples.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    summary = {key: summarize([r for r in results if r["app"] == key]) for key in APPS}
    (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    for app, metrics in summary.items():
        for key, values in metrics.items():
            if key != "visible_upper_ms" or args.poll_visible:
                print(app, key, "n", values["n"], "median", values["median"], "p95", values["p95"])
