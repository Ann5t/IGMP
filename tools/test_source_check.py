"""Guard the source-only archive against accidental local additions."""
import unittest

from source_check import check


class SourceFiles(unittest.TestCase):
    def test_private_artifacts(self):
        for name in (
            "riot.txt", "docs/Riot.txt", "igmp-site/docs/index.md", "lab/log.md",
            "logs/diagnostics/data.json", "assets/objects/list.txt", "tests/private/input.txt",
            "tools/audio.ogg", "out/site.zip", "release/igmp-debug.apk",
            "platforms/harmony/project/build-profile.json5", "platforms/harmony/project/.sign/key.json",
            "platforms/harmony/project/entry/src/main/resources/rawfile/library/catalog.json",
            "platforms/harmony/player.hap", "unrelated/extra.c",
        ):
            with self.subTest(name=name), self.assertRaises(ValueError):
                check(name, b"local data", {name})

    def test_no_embedded_keys(self):
        with self.assertRaises(ValueError):
            check("docs/example.md", b"RGAPI-" + b"0" * 36, set())
        with self.assertRaises(ValueError):
            check("platforms/harmony/project/build-profile.template.json5", b'{"storePassword":"x"}', set())

if __name__ == "__main__":
    unittest.main()
