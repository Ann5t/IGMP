"""Export only journals from the selected IGMP debug installation."""
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import android_logs


class AndroidJournals(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dest = Path(directory.name)
        self.payload = b'{"event":"start"}\n{"seq":2,"event":"trunc'
        self.name = "1777-2-0.jsonl"

    def test_select_device_and_export_only_session_files_byte_for_byte(self):
        adb = ["adb", "-P", "5068", "-s", "emulator-5586"]

        def checked(args, **kw):
            self.assertEqual(args[:len(adb)], adb)
            command = args[len(adb):]
            self.assertEqual(command[:4], ["shell", "-T", "run-as", "dev.igmp.preview"])
            self.assertTrue(kw["check"])
            if command[4] == "ls":
                self.assertEqual(command[5], "no_backup/lab/diagnostics")
                files = f"{self.name}\ninstallation.id\n../9-3.jsonl\nstate\n"
                return subprocess.CompletedProcess(args, 0, stdout=files.encode())
            self.assertEqual(command[4:], ["cat", f"no_backup/lab/diagnostics/{self.name}"])
            kw["stdout"].write(self.payload)
            return subprocess.CompletedProcess(args, 0)

        with patch.object(subprocess, "run", checked):
            android_logs.export(adb, self.dest, lab=True)
        self.assertEqual(list(self.dest.iterdir()), [self.dest / self.name])
        self.assertEqual((self.dest / self.name).read_bytes(), self.payload)

    def test_default_prefers_preview_but_keeps_the_old_single_install_workflow(self):
        for apps, expected in [
            (b"package:dev.igmp\r\n", "dev.igmp"),
            (b"package:dev.igmp\npackage:dev.igmp.preview\n", "dev.igmp.preview"),
        ]:
            with self.subTest(package=expected), patch.object(subprocess, "run") as runner:
                runner.side_effect = [subprocess.CompletedProcess([], 0, stdout=value)
                                      for value in [apps, b""]]
                self.assertEqual(android_logs.export(["adb", "-s", "one"], self.dest), [])
                self.assertEqual(runner.call_args_list[0].args[0],
                                 ["adb", "-s", "one", "shell", "pm", "list", "packages", "dev.igmp"])
                self.assertEqual(runner.call_args.args[0],
                                 ["adb", "-s", "one", "shell", "-T", "run-as", expected,
                                  "ls", "no_backup/diagnostics"])

    def test_failed_transfer_does_not_replace_the_last_good_copy(self):
        target = self.dest / self.name
        target.write_bytes(self.payload)

        def interrupted(args, **kw):
            if args[-2] == "ls":
                self.assertEqual(args[-3], "dev.igmp")
                return subprocess.CompletedProcess(args, 0, stdout=self.name.encode())
            kw["stdout"].write(b"truncated")
            raise subprocess.CalledProcessError(1, args)

        with patch.object(subprocess, "run", interrupted):
            with self.assertRaises(subprocess.CalledProcessError):
                android_logs.export(["adb"], self.dest, legacy=True)
        self.assertEqual(target.read_bytes(), self.payload)
        self.assertEqual(list(self.dest.iterdir()), [target])
