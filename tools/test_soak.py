import unittest
from soak import metrics, partition


class SoakTest(unittest.TestCase):
    def test_phase_boundaries(self):
        rows = [{"time": f"1970-01-01T00:00:{i:02}+00:00"} for i in range(1, 10)]
        events = [{"utc_ms": t, "event": event, "value": 1} for t, event in [
            (500, "first_pull"), (2500, "drained"), (3500, "ambient_local"),
            (4200, "pause"), (6500, "play"), (8100, "request"), (8900, "first_pull"),
        ]]
        groups = partition(rows, events)
        self.assertEqual(groups["music"], [rows[1]])
        self.assertEqual(groups["gap"], [rows[3], rows[7]])
        self.assertEqual(groups["paused"], [rows[5]])
        self.assertEqual(len(groups["transition"]), 5)

    def test_missing_counter_is_not_zero(self):
        self.assertNotIn("resident_private_mb", metrics([{"ws_mb": "3"}]))

    def test_clock_regression(self):
        with self.assertRaises(ValueError):
            partition([{"time": "2026-01-01T00:00:00Z"}]*2, [])


if __name__ == "__main__":
    unittest.main()
