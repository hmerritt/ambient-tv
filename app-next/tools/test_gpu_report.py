"""Run with python -m unittest discover -s tools -p test_gpu_report.py."""

import gzip
import json
from pathlib import Path
import unittest

from gpu_report import compare, metrics, p95


def trial(pair, renderer, draw_us):
    return dict(
        pair=pair,
        renderer=renderer,
        workload="photo",
        launch_ms=100,
        ready=[["photo", 80]],
        samples=[[0, 8000, draw_us, 1000], [8, 8200, draw_us, 2000]],
        frames=2,
        total_cpu_ms=3,
        pss_kib=65536,
        present_ms=[8.33, 8.34],
    )


class ReportTest(unittest.TestCase):
    def test_nearest_rank(self):
        self.assertEqual(p95(list(reversed(range(1, 21)))), 19)
        self.assertEqual(p95([41.7]), 41.7)

    def test_order_independent_pairing(self):
        runs = [
            trial(0, "gles", 200),
            trial(0, "vulkan", 100),
            trial(1, "vulkan", 900),
            trial(1, "gles", 1000),
        ]
        result = compare(runs)["photo"]
        self.assertEqual(result["pairs"], 2)
        self.assertEqual(result["pss_mib"]["vulkan"], 64)
        self.assertEqual(result["draw_cpu_us"]["paired_change_pct"], -30)
        self.assertEqual(result["draw_cpu_us"]["range_pct"], [-50, -10])

    def test_invalid_runs(self):
        gles = trial(0, "gles", 100)
        with self.assertRaisesRegex(ValueError, "Missing renderer"):
            compare([gles])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            compare([gles, gles])
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            metrics(dict(gles, frames=3))
        with self.assertRaisesRegex(ValueError, "steady"):
            metrics(dict(gles, workload="video"))

    def test_settled_cpu_uses_device_deltas(self):
        run = trial(0, "gles", 100)
        run.update(
            workload="video",
            samples=[
                [0, 8000, 100, 1000],
                [4700, 8000, 100, 2000000],
                [6900, 8000, 100, 2220000],
                [7000, 8000, 100, 2400000],
            ],
            frames=4,
        )
        self.assertEqual(metrics(run)["settled_cpu_ms_per_s"], 100)

    def test_saved_comparison(self):
        root = Path(__file__).resolve().parents[1] / "benchmarks" / "poco-x7-pro"
        for raw, summary, scenarios in [
            ("samples", "summary", {"photo", "video", "fade", "skip"}),
            ("steady", "steady", {"steady"}),
        ]:
            with self.subTest(dataset=raw):
                with gzip.open(root / f"{raw}.jsonl.gz", "rt") as stream:
                    result = compare(map(json.loads, stream))
                self.assertEqual(result, json.loads((root / f"{summary}.json").read_text()))
                self.assertEqual(set(result), scenarios)
                self.assertTrue(all(w["pairs"] == 5 for w in result.values()))
