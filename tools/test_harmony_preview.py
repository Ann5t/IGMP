"""HAP assembly boundaries. Synthetic fixtures only, no device or SDK needed."""
from contextlib import redirect_stdout
from hashlib import sha256
import io
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import harmony_preview as preview


class HarmonyPreview(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.dependencies = self.enterContext(patch("runtime_notices.dependencies", return_value={"dep-1"}))
        self.lib = self.root / "library"
        (self.lib / "blobs").mkdir(parents=True)
        (self.lib / "catalog.json").write_bytes(b"catalog")
        self.blob = self.lib / "blobs" / sha256(b"audio").hexdigest()
        self.blob.write_bytes(b"audio")
        self.notices = self.root / "THIRD-PARTY.zip"
        with ZipFile(self.notices, "w") as z:
            z.writestr("INDEX.txt", "IGMP · Cargo dependency notices\nTarget: harmony\ndep-1    MIT\n")
            z.writestr("dep-1/LICENSE", "notice")
        self.so = self.root / "lib.so"
        self.so.write_bytes(b"\x7fELF\x02\x01" + bytes(12) + b"\xb7\x00libohaudio.so\x00napi_module_register\0")
        self.app = json.loads((preview.SOURCE / "AppScope/app.json5").read_bytes())["app"]
        self.app.update(debug=True, minAPIVersion=60000020, compileSdkType="HarmonyOS")
        self.module = json.loads((preview.SOURCE / "entry/src/main/module.json5").read_bytes())["module"]

    def verify(self, extra=None):
        hap = self.root / "preview.hap"
        files = {"module.json": json.dumps({"app": self.app, "module": self.module}),
                 "resources.index": "index", "ets/modules.abc": "abc", "pack.info": "pack",
                 "resources/base/media/app_icon.svg": "icon", "resources/base/profile/main_pages.json": "pages",
                 preview.LIB: self.so.read_bytes(),
                 preview.RAW + "LICENSE": (preview.ROOT / "LICENSE").read_bytes(),
                 preview.RAW + "THIRD-PARTY.zip": self.notices.read_bytes(),
                 preview.RAW + "library/catalog.json": b"catalog",
                 preview.RAW + "library/blobs/" + self.blob.name: b"audio"}
        with ZipFile(hap, "w") as z:
            for key, data in (files | (extra or {})).items():
                z.writestr(key, data)
        with redirect_stdout(io.StringIO()):
            preview.verify(hap, self.lib, self.notices, self.so)

    def test_project_uses_reviewed_files_and_never_overwrites_identity(self):
        self.assertTrue(all((preview.SOURCE / name).is_file() for name in preview.TEMPLATE))
        self.assertNotIn("build-profile.json5", preview.TEMPLATE)
        with self.assertRaises(FileExistsError):
            preview.build(self.root, self.root, self.notices, self.root, None)
        self.verify()

    def test_rejects_extra_data_wrong_source_or_permission(self):
        for path in [preview.RAW + "imports/song.pcm", "development.pk8",
                     preview.RAW + "library/catalog.json", preview.LIB]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                self.verify({path: "other"})
        self.module["requestPermissions"].append({"name": "ohos.permission.MICROPHONE"})
        with self.assertRaises(ValueError):
            self.verify()

    def test_rejects_outdated_notices_before_assembly_and_during_verification(self):
        self.dependencies.return_value = {"dep-2"}
        with self.assertRaisesRegex(ValueError, "dep-2"):
            self.verify()
        with self.assertRaisesRegex(ValueError, "dep-2"):
            preview.build(self.root / "new", self.root, self.notices, self.root, None)

    def test_rejects_android_output_and_changed_blob(self):
        self.so.write_bytes(self.so.read_bytes() + b"libaaudio.so\0")
        with self.assertRaises(ValueError):
            self.verify()
        self.blob.write_bytes(b"changed")
        with self.assertRaises(ValueError):
            preview.inventory(self.lib)
