"""Developer journal checks for both desktop generations and live sessions."""
import io
import json
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import inspect_logs as logs


class Diagnostics(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.log = self.root / "2000-42-0.jsonl"

    def journal(self, rows, path=None):
        file = path or self.log
        items = [dict(seq=i, session=file.stem, elapsed_ms=i, event=event, value=data)
                 for i, (event, data) in enumerate(rows, 1)]
        file.write_text("".join(json.dumps(row) + "\n" for row in items), encoding="utf8")

    def run_command(self, *args):
        out = io.StringIO()
        with patch("sys.argv", ["inspect_logs.py", *map(str, args)]), redirect_stdout(out):
            with self.assertRaises(SystemExit) as result:
                logs.main()
        return result.exception.code, out.getvalue()

    def test_desktop_defaults_track_the_player_with_legacy_fallback(self):
        old = self.root / "IGMP/dev/diagnostics"
        old.mkdir(parents=True)
        env = {"LOCALAPPDATA": str(self.root)}
        self.assertEqual(logs.default_logs("nt", env), old)
        new = self.root / "IGMP/player-v1/diagnostics"
        new.mkdir(parents=True)
        self.assertEqual(logs.default_logs("nt", env), new)
        self.assertEqual(logs.default_logs("posix", {"XDG_DATA_HOME": str(self.root)}), new)
        self.assertEqual(logs.default_logs("posix", {"XDG_DATA_HOME": "relative",
                         "HOME": str(self.root)}), self.root / ".local/share/IGMP/player-v1/diagnostics")

    def test_cached_catalog_notice_does_not_mask_playback_failures(self):
        events = [("start", 0), ("library_fallback", {"kind": "Network"})]
        self.journal(events + [("exit", 0)])
        code, output = self.run_command(self.log)
        self.assertEqual(code, 0)
        self.assertIn("saved catalog after refresh x1 (last: Network)", output)
        self.journal(events + [("failure", {"kind": "Device"}), ("exit", 0)])
        code, output = self.run_command(self.log)
        self.assertEqual(code, 1)
        self.assertIn("recorded playback failure", output)

    def test_new_failures_and_audio_faults_are_not_silent_successes(self):
        for key in ("missing_frames", "device_underruns", "rejected", "clipped"):
            with self.subTest(key=key):
                self.journal([("start", 0), ("health", {"pack": "demo", key: 2}), ("exit", 0)])
                code, output = self.run_command(self.log)
                self.assertEqual(code, 1)
                self.assertIn(key, output)
        self.journal([("start", 0), ("failure", "Device"), ("exit", 0)])
        self.assertIn("recorded playback failure", logs.inspect(self.log)[1])

    def test_shortfall_is_visible_before_next_sample_and_does_not_replace_totals(self):
        rows = [("start", 0), ("output_confirmed", {}), ("next", 0),
                ("output_shortfall", {"missing_frames": 2400, "device_opens": 2})]
        self.journal(rows)
        self.assertIn("missing_frames", logs.inspect(self.log)[1])
        self.journal(rows + [("stopped", {"pack": "demo", "revision": 4,
                                          "missing_frames": 7200}), ("exit", 0)])
        code, text = self.run_command(self.log)
        self.assertEqual(code, 1)
        self.assertIn("first shortfall at 4 ms", text)
        self.assertIn("after next at 3 ms", text)
        self.assertIn("demo r4 missing_frames=7200", text)
        self.assertNotIn("? r?", text)

    def test_report_uses_each_playbacks_latest_counter_even_after_a_failed_switch(self):
        data = {"pack": "demo", "revision": 4, "active_ms": 10, "consumed": 480}
        self.journal([("start", 0), ("output_confirmed", {}), ("health", data),
                      ("suspended", data), ("health", {**data, "consumed": 960}),
                      ("stopped", {**data, "consumed": 1440}), ("output_confirmed", {}),
                      ("stopped", data), ("exit", 0)])
        code, output = self.run_command(self.log)
        self.assertEqual(code, 0)
        self.assertEqual(output.count("demo r4"), 2)
        self.assertIn("consumed=1440", output)
        self.assertIn("consumed=480", output)
        self.assertNotIn("consumed=960", output)
        self.assertNotEqual(self.run_command(self.log, "--strict-assets")[0], 0)

    def test_shortfall_reports_callback_size_even_before_first_health_sample(self):
        rows = [("start", 0), ("output_confirmed", {}), ("output_shortfall", {
            "consumed": 12000, "missing_frames": 1374, "max_callback_frames": 4458,
        })]
        self.journal(rows)
        code, report = self.run_command(self.log, "--live")
        self.assertEqual(code, 1)
        self.assertIn("missing_frames=1374 consumed=12000 max_callback_frames=4458", report)
        self.journal([("start", 0), ("health", {"max_callback_frames": 2400}), ("exit", 0)])
        code, report = self.run_command(self.log)
        self.assertEqual(code, 0)
        self.assertIn("max_callback_frames=2400", report)

    def test_live_option_never_masks_damage_or_an_older_unclosed_session(self):
        self.journal([("start", 0), ("phase", "Gap")])
        self.assertEqual(self.run_command(self.log)[0], 1)
        self.assertEqual(self.run_command(self.log, "--live")[0], 0)
        self.journal([("start", 0)], self.root / "1000-1-0.jsonl")
        self.assertEqual(self.run_command(self.root, "--live")[0], 1)
        with self.log.open("ab") as file:
            file.write(b'{"seq":3')
        self.assertIn("damaged", self.run_command(self.log, "--live")[1])
        self.assertEqual(self.run_command(self.log, "--live")[0], 1)

    def test_detect_slow_playback_even_if_the_device_reports_no_underruns(self):
        def sample(seq, t, active, event="health"):
            return {"seq": seq, "elapsed_ms": t, "event": event,
                    "value": {"pack": "demo", "revision": 4, "active_ms": active,
                              "device_underruns": 0, "missing_frames": 0}}

        first = sample(10, 720542, 721400)
        slow = sample(11, 780632, 747150)
        crawl = sample(12, 840719, 756550)
        self.assertEqual(logs.slow_intervals([first, slow, crawl]), (2, 60087, 9400))
        good = sample(11, 780630, 781100)
        self.assertIsNone(logs.slow_intervals([first, good]))
        rows = [first, {"event": "phase", "value": "Gap"}, sample(12, 1320542, 1321350)]
        self.assertIsNone(logs.slow_intervals(rows))
        for event in ("pause", "resume", "interrupt", "suspended", "output_confirmed",
                      "stopped", "failure"):
            self.assertIsNone(logs.slow_intervals([first, {"event": event}, slow]))
        # A stop during an intentional gap can precede the next clock sample.
        self.assertIsNone(logs.slow_intervals([first, sample(11, 840542, 721400, "stopped")]))

        rows = [{"event": "start", "elapsed_ms": 0}, first, slow, crawl,
                {"event": "exit", "elapsed_ms": 841000}]
        self.log.write_text("".join(json.dumps({**r, "seq": i, "session": self.log.stem})
                                    + "\n" for i, r in enumerate(rows, 1)), encoding="utf8")
        code, output = self.run_command(self.log, "--live")
        self.assertEqual(code, 1)
        self.assertIn("slow playback", output)
        self.assertIn("9400/60087", output)

    def test_legacy_journal_and_failed_playback_still_work(self):
        self.journal([("start", 0), ("ambient_local", 14), ("exit", 0)])
        code, report = self.run_command(self.log, "--sounds")
        self.assertEqual(code, 0)
        self.assertIn("water", report)
        self.journal([("start", 0), ("asset_failed", 1), ("exit", 0)])
        self.assertEqual(self.run_command(self.log)[0], 1)
