import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import run


class RampTest(unittest.TestCase):
    def test_stops_after_first_rate_with_any_failed_repeat(self):
        with patch.object(run, "measure", side_effect=lambda *args: {
            "offeredRps": args[3], "successfulRps": args[3],
            "passedSlo": args[3] != 200 or args[5] != 2,
        }):
            args = type("Args", (), {"rates": [100, 200, 400], "repetitions": 3})
            rows = run.ramp("nestjx", (1, 256), "json", args, {}, None, None)
        self.assertEqual([r["offeredRps"] for r in rows[:-1]], [100] * 3 + [200] * 3)
        self.assertEqual(rows[-1]["maximumSustainableOfferedRps"], 100)
        self.assertFalse(rows[-1]["capacitySearchCensored"])

    def test_marks_search_censored_when_all_rates_pass(self):
        with patch.object(run, "measure", side_effect=lambda *args: {
            "offeredRps": args[3], "successfulRps": args[3], "passedSlo": True,
        }):
            args = type("Args", (), {"rates": [100, 200], "repetitions": 3})
            rows = run.ramp("nestjx", (1, 256), "json", args, {}, None, None)
        self.assertEqual(rows[-1]["maximumSustainableOfferedRps"], 200)
        self.assertTrue(rows[-1]["capacitySearchCensored"])


class EdgeLoadTest(unittest.TestCase):
    def test_splits_rate_20_80_and_caps_total_concurrency(self):
        calls = []

        def fake_oha(url, method, body, headers, duration, rate, args, max_concurrency=None):
            calls.append((url, rate, max_concurrency))
            return {
                "statusCodeDistribution": {"200": rate * duration},
                "errorDistribution": {},
                "latencyPercentiles": {"p50": 0.001, "p95": 0.005, "p99": 0.01},
            }

        args = type("Args", (), {"loadgen_max_concurrency": 512, "timeout": 2})
        with patch.object(run, "oha", side_effect=fake_oha):
            result = run.edge_load(
                "http://127.0.0.1:18080/catalog",
                {"authorization": "Bearer tok", "accept-encoding": "gzip"},
                30,
                1000,
                args,
            )
        by_url = {url: (rate, cap) for url, rate, cap in calls}
        self.assertEqual(by_url["http://127.0.0.1:18080/public"][0], 200)
        self.assertEqual(by_url["http://127.0.0.1:18080/catalog"][0], 800)
        self.assertLessEqual(
            by_url["http://127.0.0.1:18080/public"][1] + by_url["http://127.0.0.1:18080/catalog"][1],
            512,
        )
        self.assertEqual(result["statusCodeDistribution"]["200"], 30000)


class SloTest(unittest.TestCase):
    def test_requires_zero_errors_and_timeouts(self):
        args = type("Args", (), {"slo_p95": 50, "slo_p99": 100, "max_error_rate": 0.0})
        self.assertTrue(run.slo_passed(True, True, False, 10, 20, 0, 0, 0.0, args))
        self.assertFalse(run.slo_passed(True, True, False, 10, 20, 1, 0, 0.0001, args))
        self.assertFalse(run.slo_passed(True, True, False, 10, 20, 0, 1, 0.0001, args))
        relaxed = type("Args", (), {"slo_p95": 50, "slo_p99": 100, "max_error_rate": 0.001})
        self.assertFalse(run.slo_passed(True, True, False, 10, 20, 1, 0, 0.0001, relaxed))
        self.assertFalse(run.slo_passed(True, True, False, 10, 20, 0, 1, 0.0001, relaxed))


class CostModelTest(unittest.TestCase):
    def test_preserves_edge_offload_compression_variants(self):
        payload = {
            "schemaVersion": 1,
            "records": [
                {
                    "adapter": "nestjx", "profile": {"vCPU": 1, "memoryMiB": 256},
                    "scenario": "edge-offload", "compression": "gzip", "compressionLevel": 5,
                    "offeredRps": 400, "passedSlo": True, "cpuSecondsPerMillion": 1000.0,
                    "networkBytesPerResponse": 2652,
                },
                {
                    "adapter": "nestjx", "profile": {"vCPU": 1, "memoryMiB": 256},
                    "scenario": "edge-offload", "compression": "gzip", "compressionLevel": 5,
                    "maximumSustainableOfferedRps": 400, "maximumSustainableSuccessfulRps": 400.0,
                },
                {
                    "adapter": "nestjx", "profile": {"vCPU": 1, "memoryMiB": 256},
                    "scenario": "edge-offload", "compression": "br", "compressionLevel": 5,
                    "offeredRps": 200, "passedSlo": True, "cpuSecondsPerMillion": 2000.0,
                    "networkBytesPerResponse": 1704,
                },
                {
                    "adapter": "nestjx", "profile": {"vCPU": 1, "memoryMiB": 256},
                    "scenario": "edge-offload", "compression": "br", "compressionLevel": 5,
                    "maximumSustainableOfferedRps": 200, "maximumSustainableSuccessfulRps": 200.0,
                },
            ],
        }
        with tempfile.TemporaryDirectory() as tmp:
            result_path = Path(tmp) / "results.json"
            result_path.write_text(json.dumps(payload))
            output = subprocess.run(
                [
                    "python3", str(Path(run.__file__).with_name("cost-model.py")), str(result_path),
                    "--monthly-requests", "100000000",
                    "--cpu-usd-per-vcpu-hour", "0.04",
                    "--memory-usd-per-gib-hour", "0.005",
                    "--egress-usd-per-gb", "0.09",
                ],
                check=True, capture_output=True, text=True,
            ).stdout
        parsed = json.loads(output)
        compressions = {row["compression"] for row in parsed["results"]}
        self.assertEqual(compressions, {"gzip", "br"})
        winner_compressions = {row["compression"] for row in parsed["lowestCostAdapterByScenario"]}
        self.assertEqual(winner_compressions, {"gzip", "br"})
