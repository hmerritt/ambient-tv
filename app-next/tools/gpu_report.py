"""Reduce gpu_compare.py captures to per-workload medians and paired changes."""

import argparse
import gzip
import json
import math
from pathlib import Path
from statistics import mean, median


def p95(values):
    return sorted(values)[math.ceil(0.95 * len(values)) - 1]


def metrics(run):
    frames = run["samples"]
    if not frames or len(frames) != run["frames"] or not run["present_ms"]:
        raise ValueError("Incomplete benchmark capture")
    result = dict(
        launch_ms=run["launch_ms"],
        first_ready_ms=run["ready"][0][1],
        frames=len(frames),
        draw_cpu_us=mean(s[2] for s in frames),
        draw_cpu_p95_us=p95([s[2] for s in frames]),
        draw_wall_p95_us=p95([s[1] for s in frames]),
        process_cpu_ms=run["total_cpu_ms"],
        pss_mib=run["pss_kib"] / 1024,
        present_p95_ms=p95(run["present_ms"]),
        present_max_ms=max(run["present_ms"]),
    )
    if run["workload"] in ("video", "steady"):
        # Past the opening animation and credit fade. Use elapsed device time
        # and CPU deltas between samples, independent of ADB return timing.
        end_ms = 11950 if run["workload"] == "steady" else 6950
        settled = [s for s in frames if 4700 <= s[0] <= end_ms]
        if len(settled) < 2:
            raise ValueError("No steady playback data")
        start, end = settled[0], settled[-1]
        elapsed = end[0] - start[0]
        if elapsed < end_ms - 4950:
            raise ValueError("Short steady playback interval")
        result.update(
            settled_draws_per_s=(len(settled) - 1) * 1000 / elapsed,
            settled_cpu_ms_per_s=(end[3] - start[3]) / elapsed,
        )
        if run["workload"] == "steady":
            # Each source frame at 24 fps ideally stays visible for 41.67 ms.
            tolerance = run["refresh_ns"] / 2e6
            result.update(
                settled_draw_cpu_us=mean(s[2] for s in settled),
                on_cadence_pct=100
                * mean(abs(interval - 1000 / 24) <= tolerance for interval in run["present_ms"]),
            )
    return result


def compare(runs):
    groups = {}
    for r in runs:
        pair = groups.setdefault(r["workload"], {}).setdefault(r["pair"], {})
        if r["renderer"] in pair:
            raise ValueError("Duplicate run in pair")
        pair[r["renderer"]] = metrics(r)
    report = {}
    for workload, pairs in groups.items():
        if any(set(p) != {"gles", "vulkan"} for p in pairs.values()):
            raise ValueError("Missing renderer in " + workload)
        result = report[workload] = {"pairs": len(pairs)}
        for name in next(iter(pairs.values()))["gles"]:
            gl = [p["gles"][name] for p in pairs.values()]
            vk = [p["vulkan"][name] for p in pairs.values()]
            changes = [100 * (v / g - 1) for g, v in zip(gl, vk)]
            result[name] = dict(
                gles=round(median(gl), 3),
                vulkan=round(median(vk), 3),
                paired_change_pct=round(median(changes), 2),
                range_pct=[round(min(changes), 2), round(max(changes), 2)],
            )
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("samples", type=Path, help="JSONL or gzipped JSONL")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    reader = gzip.open if args.samples.suffix == ".gz" else open
    with reader(args.samples, "rt", encoding="utf-8") as stream:
        summary = compare(json.loads(line) for line in stream)
    text = json.dumps(summary, indent=2)
    if args.out:
        args.out.write_bytes((text + "\n").encode("utf-8"))
    else:
        print(text)
