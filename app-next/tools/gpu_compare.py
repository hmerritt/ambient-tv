"""Compare the two native window renderers in the same release-optimized APK.
Use an explicit ADB serial, the gpuBenchmark variant, and fixtures on port 8766.
No screenshot capture, global settings changes, app data clears or logcat resets.
"""

import argparse
import json
import re
import subprocess
import time
from pathlib import Path

from gpu_report import compare

PKG = "com.hmerritt.ambient.tv.gpucompare"
ACTIVITY = PKG + "/com.hmerritt.ambient.tv.MainActivity"
DURATION = {
    "photo": 5.7,
    "video": 7.0,
    "steady": 12.5,
    "fade": 8.8,
    "skip": 7.5,
    "dual": 8.8,
    "freeze": 8.8,
}


def adb(*cmd):
    return subprocess.check_output(
        ["adb", "-s", options.serial, *cmd], timeout=25, text=True, errors="replace"
    ).strip()


def shell(command):
    return adb("shell", command)


def focus():
    if ACTIVITY not in shell("dumpsys window | grep mCurrentFocus= || true"):
        raise RuntimeError("GPU test lost focus, stopping before sending any more input")


def thermals():
    result = shell("dumpsys thermalservice | grep 'Thermal Status:' || true")
    status = re.search(r"Thermal Status: (\d+)", result)
    return int(status[1]) if status else None


def compositor(layer):
    # This is a rolling SurfaceFlinger window, normally the last 127 presentations.
    rows = shell("dumpsys SurfaceFlinger --latency '" + layer + "'").splitlines()
    if not rows:
        return None, []
    ts = [int(r.split()[1]) for r in rows[1:] if re.fullmatch(r"-?\d+\s+\d+\s+-?\d+", r)]
    valid = [t for t in ts if 0 < t < 2**63 - 1]
    return int(rows[0]), [(b - a) / 1e6 for a, b in zip(valid, valid[1:]) if 0 < b - a < 10**9]


def run(renderer, workload, pair):
    thermal = thermals()
    fixture = "video" if workload == "steady" else workload
    # Allow the previous Home transition to finish before Android records the
    # next cold launch. Discard launches with no measured TotalTime.
    for _ in range(3):
        time.sleep(0.85)
        start = shell(
            f"am start -S -W -n {ACTIVITY} --es renderer {renderer} --es workload {fixture}"
        )
        launched = time.monotonic()
        if "Status: ok" in start and "COLD" in start and "TotalTime:" in start:
            break
        if "LaunchState: UNKNOWN" not in start:
            raise RuntimeError(start)
        shell("am force-stop " + PKG)
    else:
        raise RuntimeError(start)
    pid = shell("pidof " + PKG)

    def wait(seconds):
        time.sleep(max(0, launched + seconds - time.monotonic()))

    def logs():
        return adb("logcat", "-d", "--pid=" + pid, "-s", "RustFrame:I", "AndroidRuntime:E").split(
            "Session launcher"
        )[-1]

    wait(1.3)
    focus()
    if "Renderer=" + renderer not in logs():
        raise RuntimeError("Unexpected renderer or no surface")
    if workload == "skip":
        # Reveal and skip, include a burst within the debounce interval, then
        # interrupt each successive crossfade. No input sent outside this app.
        for t, keys in [(1.6, "23 23 23 23"), (3.1, "23"), (4.5, "23")]:
            wait(t)
            focus()
            shell("input keyevent " + keys)
    if workload in ("fade", "dual", "freeze"):
        wait(7.8)
    else:
        wait(DURATION[workload] - 0.55)
    # The launcher transition can leave the previous Activity layer briefly alive.
    listing = shell("dumpsys SurfaceFlinger --list")
    layers = re.findall(r"VRI-" + re.escape(ACTIVITY) + r"#\d+", listing)
    if not layers:
        raise RuntimeError("No benchmark SurfaceFlinger layer")
    layer = max(layers, key=lambda s: int(s.split("#")[-1]))
    refresh, intervals = compositor(layer)
    if len(intervals) < 8:
        raise RuntimeError("No useful presentation timestamps for " + layer)
    memory = shell("dumpsys meminfo " + PKG)
    pss = int(re.search(r"TOTAL PSS:\s+(\d+)", memory)[1])
    wait(DURATION[workload])
    focus()
    shell("input keyevent KEYCODE_HOME")
    for _ in range(12):
        time.sleep(0.12)
        report = logs()
        live = [int(v) for v in re.findall(r"Decoders live=(\d+)", report)]
        if "FrameTotal" in report and (not live or live[-1] == 0):
            break
    shell("am force-stop " + PKG)
    ready = [
        (kind, int(t)) for kind, t in re.findall(r"Ready (photo|video) id=\d+ t=(\d+)ms", report)
    ]
    expected = {
        "photo": ["photo"],
        "video": ["video"],
        "steady": ["video"],
        "fade": ["photo", "video"],
        "skip": ["video", "photo", "video", "photo"],
        "dual": ["video", "video"],
        "freeze": ["video", "video"],
    }
    if (
        [k for k, _ in ready] != expected[workload]
        or (live and live[-1] != 0)
        or ("video" in expected[workload] and 1 not in live)
        or "Surface lost" in report
        or report.count("Renderer=") != 1
        or "FATAL EXCEPTION" in report
        or "failed" in report.lower()
        or "Video unavailable" in report
        or "FrameTotal" not in report
        or (workload == "dual" and 2 not in live)
        or (workload == "freeze" and ("Held last video frame" not in report or 2 in live))
        or ("video" in expected[workload] and renderer == "vulkan" and "Vulkan AHB" not in report)
    ):
        raise RuntimeError(
            "Workload did not complete: "
            + "\n".join(row for row in report.splitlines() if "FrameSamples" not in row)[-1500:]
        )
    samples = [
        [int(v) for v in row.split(",")]
        for chunk in re.findall(r"FrameSamples ([\d, ]+)", report)
        for row in chunk.split()
    ]
    count, cpu = map(int, re.search(r"FrameTotal (\d+) cpu_us=(\d+)", report).groups())
    if count != len(samples) or count >= 1536:
        raise RuntimeError("Incomplete native timing capture")
    return dict(
        renderer=renderer,
        workload=workload,
        pair=pair,
        thermal=thermal,
        launch_ms=int(re.search(r"TotalTime: (\d+)", start)[1]),
        ready=ready,
        pss_kib=pss,
        total_cpu_ms=cpu / 1000,
        frames=count,
        decoders=live,
        refresh_ns=refresh,
        present_ms=intervals,
        samples=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("serial")
    parser.add_argument("--pairs", type=int, default=5)
    parser.add_argument(
        "--workloads", nargs="+", choices=DURATION, default=["photo", "video", "fade", "skip"]
    )
    parser.add_argument("--out", type=Path, default=Path(".work/gpu.jsonl"))
    parser.add_argument(
        "--resume",
        action="store_true",
        help="Continue an interrupted series on the same device and APK",
    )
    options = parser.parse_args()
    if options.pairs < 1 or len(set(options.workloads)) != len(options.workloads):
        parser.error("Use a positive pair count and distinct workloads")
    if not shell("pm path " + PKG).startswith("package:"):
        parser.error("Install the gpuBenchmark APK first")
    if "tcp:8766 tcp:8766" not in adb("reverse", "--list"):
        parser.error("Start the loopback GPU fixture server and adb reverse first")
    runs = (
        [json.loads(line) for line in options.out.read_text().splitlines()]
        if options.resume
        else []
    )
    completed = {(s["pair"], s["workload"], s["renderer"]) for s in runs}
    if any(i >= options.pairs or w not in options.workloads for i, w, _ in completed):
        parser.error("Saved series does not match the requested workloads or pair count")
    options.out.parent.mkdir(exist_ok=True, parents=True)
    with options.out.open("a" if options.resume else "x", encoding="utf-8") as dest:
        for index in range(options.pairs):
            for j, workload in enumerate(options.workloads):
                order = ["gles", "vulkan"] if (index + j) % 2 == 0 else ["vulkan", "gles"]
                for renderer in order:
                    if (index, workload, renderer) in completed:
                        continue
                    sample = run(renderer, workload, index)
                    print(json.dumps(sample, separators=(",", ":")), file=dest, flush=True)
                    runs.append(sample)
                    print(
                        index,
                        workload,
                        renderer,
                        sample["ready"],
                        sample["frames"],
                        sample["pss_kib"],
                        sample["refresh_ns"],
                        len(sample["present_ms"]),
                        flush=True,
                    )
    for scenario, metrics in compare(runs).items():
        print(scenario, metrics["pairs"], "pairs", metrics["draw_cpu_us"], "draw CPU microseconds")
