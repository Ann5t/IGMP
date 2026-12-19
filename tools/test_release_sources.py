"""Check name, integrity and scope of the distributed registry sources."""
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from release_sources import locked_archives


class ReleaseSources(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.key = "test-component-1.2.3"
        self.archive = self.root / (self.key + ".crate")
        self.archive.write_bytes(b"upstream")
        self.lock = self.root / "Cargo.lock"
        self.lock.write_text(
            '[[package]]\nname = "test-component"\nversion = "1.2.3"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            f'checksum = "{sha256(b"upstream").hexdigest()}"\n', encoding="utf8")

    def collect(self, *names):
        return list(locked_archives(self.root, set(names), self.root))

    def test_selects_only_reviewed_sources(self):
        (self.root / "private.key").write_bytes(b"excluded")
        (self.root / "other-2.0.crate").write_bytes(b"unrelated")
        self.assertEqual(self.collect(self.key), [(self.archive.name, b"upstream")])

    def test_unknown_missing_and_modified_sources_fail(self):
        with self.assertRaisesRegex(ValueError, "Unknown"):
            self.collect("missing")
        self.archive.write_bytes(b"altered")
        with self.assertRaisesRegex(ValueError, "differs"):
            self.collect(self.key)
        self.archive.unlink()
        with self.assertRaisesRegex(ValueError, "Missing"):
            self.collect(self.key)

    def test_non_registry_source_needs_review(self):
        text = self.lock.read_text(encoding="utf8")
        self.lock.write_text(text.replace("github.com", "example.org"), encoding="utf8")
        with self.assertRaisesRegex(ValueError, "upstream"):
            self.collect(self.key)
