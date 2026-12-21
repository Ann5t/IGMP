"""Small fake staging trees for both platforms. No real game files or installer needed."""
from contextlib import redirect_stdout
from hashlib import sha256
import io
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import desktop_packages as desktop
import preview
import runtime_notices as notices


class Packaging(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.dependencies = self.enterContext(patch.object(notices, "dependencies", return_value={"sound-1.0"}))
        self.stage = self.root / "stage"
        self.zip = self.stage / "THIRD-PARTY.zip"
        (self.stage / "library/blobs").mkdir(parents=True)
        for name in ("LICENSE", "README.md", "library/catalog.json"):
            (self.stage / name).write_text("fixture", encoding="utf8")
        self.data = self.stage / "library/blobs" / sha256(b"soundscape").hexdigest()
        self.data.write_bytes(b"soundscape")
        (self.root / "dependency-review.csv").write_text(
            "crate,version,declaration,repository,upstream source\n"
            "sound,1.0,MIT,https://example.org,\n", encoding="utf8")
        with ZipFile(self.root / "license-review.zip", "w") as review:
            review.writestr("sound-1.0/LICENSES/MIT.txt", "notice")
            review.writestr("unselected-2.0/LICENSE", "other")

    def generate(self, target):
        with redirect_stdout(io.StringIO()):
            notices.collect({"sound-1.0"}, self.root, self.zip, target)
        notices.check(self.zip, target)

    def test_only_target_documents_and_expected_player_can_ship(self):
        self.generate("windows")
        with ZipFile(self.zip) as docs:
            self.assertEqual(set(docs.namelist()), {"INDEX.txt", "sound-1.0/LICENSES/MIT.txt"})
        with self.assertRaisesRegex(ValueError, "linux"):
            notices.check(self.zip, "linux")
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            desktop.payload(self.stage, True)
        (self.stage / "IGMP.exe").write_bytes(b"fake")
        self.assertEqual(len(desktop.payload(self.stage, True)), 6)
        for extra in ("development.pk8", "diagnostics.log", "library/blobs/extra", "personal.ogg"):
            file = self.stage / extra
            file.write_bytes(b"unexpected")
            with self.subTest(extra=extra), self.assertRaisesRegex(ValueError, "Unexpected"):
                desktop.payload(self.stage, True)
            file.unlink()
        self.data.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "changed"):
            desktop.payload(self.stage, True)

    def test_upgrade_never_retires_a_blob_reused_by_the_next_version(self):
        retired = desktop.retired_blobs(self.stage)
        self.assertEqual(len(retired), 147)
        self.assertNotIn(self.data.name, retired)
        (self.data.parent / retired[0]).touch()
        self.assertEqual(desktop.retired_blobs(self.stage), retired[1:])

    def test_linux_requires_icon_and_refuses_embedded_private_files(self):
        self.generate("linux")
        (self.stage / "igmp").write_bytes(b"test")
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            desktop.payload(self.stage, False)
        (self.stage / "igmp.png").write_bytes(b"test")
        self.assertEqual(len(desktop.payload(self.stage, False)), 7)
        for entry in ("../../LICENSE", "sound-1.0/LICENSES/../../private", "local/private.key"):
            self.generate("linux")
            with ZipFile(self.zip, "a") as docs:
                docs.writestr(entry, "unexpected")
            with self.subTest(entry=entry), self.assertRaisesRegex(ValueError, "Unexpected"):
                desktop.payload(self.stage, False)

    def test_staging_rejects_outdated_missing_and_extra_versions_even_with_a_matching_index(self):
        (self.stage / "IGMP.exe").write_bytes(b"fake")
        with ZipFile(self.zip, "w") as docs:
            docs.writestr("INDEX.txt", "IGMP · Cargo dependency notices\nTarget: windows\n"
                          "sound-1.0    MIT\ncommon-1.0    MIT\n")
            docs.writestr("sound-1.0/LICENSE", "notice")
            docs.writestr("common-1.0/LICENSE", "notice")
        for required, mismatch in [
            ({"common-1.0", "sound-2.0"}, "sound-2.0"),
            ({"common-1.0", "sound-1.0", "new-1.0"}, "new-1.0"),
            ({"common-1.0"}, "sound-1.0"),
        ]:
            self.dependencies.return_value = required
            with self.subTest(required=required), self.assertRaisesRegex(ValueError, mismatch):
                desktop.payload(self.stage, True)

    def test_review_rejects_missing_pins_and_tampered_fetched_documents(self):
        with self.assertRaisesRegex(ValueError, "Refresh"):
            notices.collect({"missing-1"}, self.root, self.zip, "android")
        pins = json.loads((notices.ROOT / "tools/license_sources.json").read_bytes())
        url, pin = next((u, p) for u, p in pins.items() if p.get("kind") != "declaration")
        key = pin["packages"][0]
        name, version = key.rsplit("-", 1)
        (self.root / "dependency-review.csv").write_text(
            f"crate,version,declaration,repository,upstream source\n{name},{version},MIT,,{url}\n",
            encoding="utf8")
        with ZipFile(self.root / "license-review.zip", "w") as docs:
            docs.writestr(f"{key}/UPSTREAM-NOTICE.txt", "altered")
        with self.assertRaisesRegex(ValueError, "verification failed"):
            notices.collect({key}, self.root, self.zip, "android")

    def test_channel_must_be_an_unambiguous_https_base(self):
        self.assertTrue(preview.valid_updates_url("https://example.org:443/library-v1"))
        for url in ("http://example.org", "https://bad host", "https://host:99999",
                    "https://[invalid", "https://user@host", "https://host/",
                    "https://host/./path", "https://host/../path", "https://host/%2e%2e",
                    "https://host?key=value", "https://host#fragment", "https://host\\path"):
            with self.subTest(url=url):
                self.assertFalse(preview.valid_updates_url(url))
