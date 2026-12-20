"""Verify notices against both Android targets and a real temporary soundscape lock."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import runtime_notices as notices


class RuntimeNotices(unittest.TestCase):
    def test_check_uses_both_abis_and_the_selected_soundscape_checkout(self):
        def tree(command, **kwargs):
            if "aarch64-linux-android" in command:
                return "igmp-mobile v1.0\narm v1.0\n"
            return "igmp-mobile v1.0\nx86 v1.0\n"

        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            lock = root / "Cargo.lock"
            lock.write_text('[[package]]\nname="pack"\nversion="1.0"\nsource="registry"\n', encoding="utf8")
            path = root / "notices.zip"
            with ZipFile(path, "w") as docs:
                docs.writestr("INDEX.txt", "IGMP · Cargo dependency notices\nTarget: android\n"
                              "arm-1.0    MIT\nx86-1.0    MIT\npack-1.0    MIT\n")
                for name in ("arm", "x86", "pack"):
                    docs.writestr(f"{name}-1.0/LICENSE", "notice")
            args = ["runtime_notices.py", "android", "--check", str(path), "--soundscapes", str(root)]
            with patch("sys.argv", args), patch("subprocess.check_output", tree):
                notices.main()
                lock.write_text('[[package]]\nname="pack"\nversion="2.0"\nsource="registry"\n', encoding="utf8")
                with self.assertRaisesRegex(ValueError, "pack-2.0"):
                    notices.main()
                lock.unlink()
                with self.assertRaises(FileNotFoundError):
                    notices.main()
