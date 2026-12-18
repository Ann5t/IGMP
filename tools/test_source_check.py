"""Guard the source-only archive against accidental local additions."""
import unittest

from s10_data import scenarios
from source_check import check


class SourceFiles(unittest.TestCase):
    def test_private_artifacts(self):
        for name in (
            "riot.txt", "docs/Riot.txt", "igmp-site/docs/index.md", "lab/log.md",
            "logs/diagnostics/data.json", "assets/objects/list.txt", "tests/private/input.txt",
            "tools/audio.ogg", "out/site.zip", "release/igmp-debug.apk",
        ):
            with self.subTest(name=name), self.assertRaises(ValueError):
                check(name, b"local data", {name})

    def test_no_embedded_keys(self):
        with self.assertRaises(ValueError):
            check("docs/example.md", b"RGAPI-" + b"0" * 36, set())

    def test_synthetic_inputs(self):
        data = scenarios()
        routes = data["routes.txt"].splitlines()
        shops = data["shops.txt"].splitlines()
        self.assertGreaterEqual(len(routes), 2)
        self.assertEqual(len(shops), 2 * len(routes))
        for line in routes:
            events = [token.split(":") for token in line.split()]
            times = [int(t) for t, _ in events]
            self.assertEqual(times, sorted(set(times)))
            self.assertEqual(events[0], ["0", "1-1"])
            self.assertEqual(events[-1][1], "!")
            self.assertTrue({"2-2", "3-5", "4-1", "4-7", "5-5"} <= {code for _, code in events})
        for shop in shops:
            self.assertEqual(len(shop.split()), 6)


if __name__ == "__main__":
    unittest.main()
