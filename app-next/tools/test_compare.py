"""Run with python -m unittest discover -s tools -p test_compare.py."""

import unittest

from compare import decoder_sample, memory_sample, summarize


START = " 1798066000.900  410 410 I AmbientBench: run42\n"
OUTPUT = "I MediaCodec: [mId: 0] [video-debug-dec] onReleaseOutputBuffer index 0 pts: 0 render: 1\n"


class ComparisonTest(unittest.TestCase):
    def test_decode_uses_first_picture_in_this_process_and_launch(self):
        logs = (
            "1798065999.900 123 200 I RustFrame: First decoded video frame\n"
            + START
            + "1798066000.920 999 201 I RustFrame: First decoded video frame\n"
            + "1798066001.190 123 200 I RustFrame: First decoded video frame\n"
            + "1798066001.191 123 204 "
            + OUTPUT
            + "1798066001.193 123 200 I RustFrame: Ready video id=11 t=177ms\n"
            + "1798066006.200 123 200 I RustFrame: First decoded video frame\n"
        )
        sample = decoder_sample(logs, "run42", "123")
        self.assertEqual(sample["first_decoded_ms"], 290)
        self.assertEqual(sample["first_release_ms"], 291)

    def test_reference_reports_dequeue_and_release_separately(self):
        logs = (
            START
            + "1798066001.000 123 200 "
            + OUTPUT.replace("video", "audio")
            + "1798066001.200 123 200 "
            + OUTPUT.replace("render: 1", "render: 0")
            + "1798066001.525 123 201 I AmbientBench: First decoded video frame\n"
            + "1798066001.533 123 200 "
            + OUTPUT
            + "1798066001.575 123 200 "
            + OUTPUT
        )
        sample = decoder_sample(logs, "run42", "123")
        self.assertEqual(sample["first_decoded_ms"], 625)
        self.assertEqual(sample["first_release_ms"], 633)

    def test_missing_logs_do_not_become_timing_samples(self):
        with self.assertRaisesRegex(ValueError, "marker"):
            decoder_sample(START, "other", "123")
        logs = START + "1798066001.200 123 200 " + OUTPUT
        sample = decoder_sample(logs, "run42", "123")
        self.assertIsNone(sample["first_decoded_ms"])
        self.assertEqual(sample["first_release_ms"], 300)

    def test_memory_uses_app_summary_pss_only(self):
        sample = memory_sample(
            """
            Native Heap 19669 19508 128 33 21156
            App Summary
                            Pss(KB) Rss(KB)
                Java Heap:     2244 17984
              Native Heap:    19508 21156
                     Code:     5780 122268
                    Stack:      932 940
                 Graphics:    58415 58415
            Private Other:     2160
                   System:     8341
                  Unknown:          6872
                TOTAL PSS:    97380 TOTAL RSS: 227635 TOTAL SWAP PSS: 315
        """
        )
        self.assertEqual(sample["pss_kib"], 97380)
        self.assertEqual(sample["memory_kib"]["native_heap"], 19508)
        self.assertEqual(sum(sample["memory_kib"].values()), sample["pss_kib"])
        with self.assertRaisesRegex(ValueError, "TOTAL PSS"):
            memory_sample("No process found")

    def test_summary_ignores_missing_fields_but_preserves_zero(self):
        a = dict(
            launch_ms=123,
            first_decoded_ms=None,
            first_release_ms=None,
            visible_upper_ms=None,
            present_ms=[41.5, 42],
            **memory_sample("App Summary\n Graphics: 0\n TOTAL PSS: 2048")
        )
        b = dict(
            a,
            first_decoded_ms=290,
            **memory_sample("App Summary\n Graphics: 1024\n TOTAL PSS: 3072")
        )
        report = summarize([a, b])
        self.assertEqual(report["first_decoded_ms"]["n"], 1)
        self.assertEqual(report["first_decoded_ms"]["median"], 290)
        self.assertEqual(report["graphics_mib"], {"n": 2, "median": 0.5, "p95": 1})
        self.assertEqual(report["native_heap_mib"]["n"], 0)
        self.assertEqual(report["pss_mib"]["median"], 2.5)
        self.assertEqual(report["present_ms"]["n"], 4)
